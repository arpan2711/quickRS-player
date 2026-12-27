//! Decode a song's audio to PCM, and bring it to the engine's format (stereo at the engine rate). Replaces
//! rsplay/audio.py's vgmstream step and feedpak's pedalboard decode.
//!
//! Ogg Vorbis (every psarc song after the lossless .wem rewrap, and most feedpak stems) is decoded with lewton;
//! WAV, MP3 and FLAC with symphonia (built without its own Vorbis and Ogg: one decoder, D204). Opus has no pure-Rust decoder yet and is reported as unsupported.

use std::io::Cursor;
use std::sync::Arc;

use qrs_formats::song_audio::{Codec, EncodedAudio};

#[derive(Debug)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeError {}

fn derr(m: impl std::fmt::Display) -> DecodeError {
    DecodeError(m.to_string())
}

/// Decoded audio: interleaved f32 in [-1, 1].
#[derive(Clone, Debug, Default)]
pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn frames(&self) -> usize {
        if self.channels == 0 {
            0
        } else {
            self.samples.len() / self.channels as usize
        }
    }
    pub fn duration(&self) -> f64 {
        if self.rate == 0 {
            0.0
        } else {
            self.frames() as f64 / self.rate as f64
        }
    }
}

pub fn decode(audio: &EncodedAudio) -> Result<Pcm, DecodeError> {
    match audio.codec {
        Codec::Ogg => decode_vorbis(&audio.data),
        Codec::Opus => Err(derr(format!("{}: Opus audio isn't supported yet", audio.origin))),
        c => decode_symphonia(&audio.data, c.ext()),
    }
}

/// Ogg Vorbis with lewton (it trims the last packet to the stream's final granule position, as libvorbis does).
pub fn decode_vorbis(data: &[u8]) -> Result<Pcm, DecodeError> {
    use lewton::inside_ogg::OggStreamReader;
    use lewton::samples::InterleavedSamples;
    let mut r = OggStreamReader::new(Cursor::new(data)).map_err(|e| derr(format!("Ogg Vorbis: {e}")))?;
    let rate = r.ident_hdr.audio_sample_rate;
    let channels = r.ident_hdr.audio_channels as u16;
    let mut samples = Vec::new();
    loop {
        match r.read_dec_packet_generic::<InterleavedSamples<f32>>() {
            Ok(Some(p)) => samples.extend_from_slice(&p.samples),
            Ok(None) => break,
            Err(e) => {
                if samples.is_empty() {
                    return Err(derr(format!("Ogg Vorbis: {e}")));
                }
                break; // a damaged tail: keep what decoded
            }
        }
    }
    Ok(Pcm {
        rate,
        channels,
        samples,
    })
}

pub fn decode_symphonia(data: &[u8], ext: &str) -> Result<Pcm, DecodeError> {
    use symphonia::core::codecs::CodecParameters;
    use symphonia::core::codecs::audio::AudioDecoderOptions;
    use symphonia::core::formats::probe::Hint;
    use symphonia::core::formats::{FormatOptions, TrackType};
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;

    let mss = MediaSourceStream::new(Box::new(Cursor::new(data.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| derr(format!("{ext}: {e}")))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| derr(format!("{ext}: no audio track")))?
        .clone();
    let Some(CodecParameters::Audio(params)) = &track.codec_params else {
        return Err(derr(format!("{ext}: no audio codec parameters")));
    };
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| derr(format!("{ext}: {e}")))?;
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map(|c| c.count() as u16).unwrap_or(0);
    let mut samples: Vec<f32> = Vec::new();
    let mut chunk: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(symphonia::core::errors::Error::ResetRequired) => break,
            Err(e) => {
                if samples.is_empty() {
                    return Err(derr(format!("{ext}: {e}")));
                }
                break;
            }
        };
        if packet.track_id != track.id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                rate = buf.spec().rate();
                channels = buf.spec().channels().count() as u16;
                chunk.clear();
                buf.copy_to_vec_interleaved(&mut chunk);
                samples.extend_from_slice(&chunk);
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue, // skip a damaged packet
            Err(e) => return Err(derr(format!("{ext}: {e}"))),
        }
    }
    if rate == 0 || channels == 0 {
        return Err(derr(format!("{ext}: unknown sample rate or channel count")));
    }
    Ok(Pcm {
        rate,
        channels,
        samples,
    })
}

/// The song as the engine plays it: interleaved stereo i16 at the engine rate, `SONG_HEADROOM` under its decoded
/// level (the output gives it back). Shared between threads.
#[derive(Clone, Debug)]
pub struct SongBuffer {
    pub rate: u32,
    pub samples: Arc<Vec<i16>>,
}

impl SongBuffer {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate as f64
    }
    pub fn silent(rate: u32, seconds: f64) -> SongBuffer {
        SongBuffer {
            rate,
            samples: Arc::new(vec![0; 2 * (rate as f64 * seconds) as usize]),
        }
    }
}

/// Stereo f32: mono is duplicated, more channels are folded down (odd ones left, even ones right).
pub fn to_stereo(pcm: &Pcm) -> Vec<f32> {
    let ch = pcm.channels as usize;
    match ch {
        2 => pcm.samples.clone(),
        1 => pcm.samples.iter().flat_map(|&s| [s, s]).collect(),
        0 => Vec::new(),
        _ => {
            let mut out = Vec::with_capacity(pcm.frames() * 2);
            let scale = 2.0 / ch as f32;
            for f in pcm.samples.chunks_exact(ch) {
                let (mut l, mut r) = (0.0, 0.0);
                for (k, s) in f.iter().enumerate() {
                    if k % 2 == 0 { l += s } else { r += s }
                }
                out.push(l * scale);
                out.push(r * scale);
            }
            out
        }
    }
}

/// Resample interleaved audio between fixed rates (offline, high quality FFT resampler).
pub fn resample(samples: Vec<f32>, channels: usize, from: u32, to: u32) -> Result<Vec<f32>, DecodeError> {
    use rubato::audioadapter_buffers::owned::InterleavedOwned;
    use rubato::{Fft, FixedSync, Resampler};
    if from == to || samples.is_empty() {
        return Ok(samples);
    }
    let frames = samples.len() / channels;
    let input = InterleavedOwned::new_from(samples, channels, frames).map_err(derr)?;
    let mut r = Fft::<f32>::new(from as usize, to as usize, 1024, channels, FixedSync::Both).map_err(derr)?;
    let out = r.process_all(&input, frames, None).map_err(derr)?;
    Ok(out.take_data())
}

/// f32 to i16 the way vgmstream does it: scale by 32767 and truncate toward zero (`as` saturates). Measured on
/// real songs against vgmstream's own WAVs: 99.8% of samples identical, all within 1 LSB.
pub fn f32_to_i16(s: f32) -> i16 {
    (s * 32767.0) as i16
}

/// Songs are stored this far under their decoded level (-3 dB, P58.1, D800): lossy masters and the 44.1 kHz
/// resampler's ringing decode up to about +2 dBFS, and an i16 buffer at the decoded level hard-clipped those overs
/// before anything else could touch them. The output gives it back (`SONG_MAKEUP`), so what's heard is as loud as
/// before; it costs half a bit of the 16-bit buffer.
pub const SONG_HEADROOM: f32 = 0.707_945_8;
/// What the output multiplies a song buffer's samples by to undo `SONG_HEADROOM`.
pub const SONG_MAKEUP: f32 = 1.0 / SONG_HEADROOM;

/// A decoded song sample into the song buffer: `SONG_HEADROOM` under its level, rounded (`f32_to_i16` stays as
/// vgmstream does it, for the parity tools).
#[inline]
pub fn song_i16(s: f32) -> i16 {
    (s * (SONG_HEADROOM * 32767.0)).round() as i16
}

/// Decoded audio in the engine's format (`SONG_HEADROOM` under its decoded level).
pub fn to_song_buffer(pcm: Pcm, rate: u32) -> Result<SongBuffer, DecodeError> {
    let from = pcm.rate;
    // (stereo already: its samples taken as they are, not copied)
    let stereo = if pcm.channels == 2 {
        pcm.samples
    } else {
        to_stereo(&pcm)
    };
    let stereo = resample(stereo, 2, from, rate)?;
    let samples: Vec<i16> = stereo.iter().map(|&s| song_i16(s)).collect();
    Ok(SongBuffer {
        rate,
        samples: Arc::new(samples),
    })
}

/// The song in the engine's format straight from its encoded audio. An Ogg Vorbis at the engine's rate (every RS
/// song: 48 kHz, as the engine) is turned into i16 packet by packet, never held whole as f32: half the memory and
/// about half the time of `decode` then `to_song_buffer`, with the same samples (P54.39f, D636).
pub fn decode_song(audio: &EncodedAudio, rate: u32) -> Result<SongBuffer, DecodeError> {
    decode_song_while(audio, rate, &|| true)
}

/// The same for as long as `wanted` says so: a song nobody is waiting for any more stops part way (an error; the
/// Ogg Vorbis at the engine's rate that nearly every song is, any other between its steps).
pub fn decode_song_while(
    audio: &EncodedAudio,
    rate: u32,
    wanted: &dyn Fn() -> bool,
) -> Result<SongBuffer, DecodeError> {
    if audio.codec == Codec::Ogg
        && let Some(b) = vorbis_i16(&audio.data, rate, wanted)?
    {
        return Ok(b);
    }
    let pcm = decode(audio)?;
    if !wanted() {
        return Err(not_wanted());
    }
    to_song_buffer(pcm, rate)
}

fn not_wanted() -> DecodeError {
    derr("not wanted any more".to_string())
}

/// `decode_vorbis` + `to_song_buffer` for a mono or stereo stream at `rate`; None for anything else.
fn vorbis_i16(data: &[u8], rate: u32, wanted: &dyn Fn() -> bool) -> Result<Option<SongBuffer>, DecodeError> {
    use lewton::inside_ogg::OggStreamReader;
    use lewton::samples::InterleavedSamples;
    let mut r = OggStreamReader::new(Cursor::new(data)).map_err(|e| derr(format!("Ogg Vorbis: {e}")))?;
    let channels = r.ident_hdr.audio_channels;
    if r.ident_hdr.audio_sample_rate != rate || !(1..=2).contains(&channels) {
        return Ok(None);
    }
    let mut out: Vec<i16> = Vec::with_capacity(samples_to_reserve(data));
    loop {
        if !wanted() {
            return Err(not_wanted());
        }
        match r.read_dec_packet_generic::<InterleavedSamples<f32>>() {
            Ok(Some(p)) if channels == 2 => out.extend(p.samples.iter().map(|&s| song_i16(s))),
            Ok(Some(p)) => out.extend(p.samples.iter().flat_map(|&s| [song_i16(s); 2])),
            Ok(None) => break,
            Err(e) => {
                if out.is_empty() {
                    return Err(derr(format!("Ogg Vorbis: {e}")));
                }
                break; // a damaged tail: keep what decoded
            }
        }
    }
    out.shrink_to_fit();
    Ok(Some(SongBuffer {
        rate,
        samples: Arc::new(out),
    }))
}

/// How many stereo samples to reserve for a stream: its last page's length, but never far past what a file of its
/// size can hold (a damaged 4 KB file asked for 32 GB, P61). A longer one still decodes; the buffer just grows.
fn samples_to_reserve(data: &[u8]) -> usize {
    last_granule(data).map_or(0, |g| (2 * g as usize + 8192).min(data.len().saturating_mul(64)))
}

/// The stream's length in frames, from its last Ogg page's granule position (a size to reserve; None when the tail
/// doesn't look like a page).
fn last_granule(data: &[u8]) -> Option<u64> {
    let tail = data.len().saturating_sub(1 << 16);
    let at = data[tail..].windows(4).rposition(|w| w == b"OggS")? + tail;
    let g = u64::from_le_bytes(data.get(at + 6..at + 14)?.try_into().ok()?);
    (g < 1 << 33).then_some(g)
}

// --- WAV (16-bit PCM) ---------------------------------------------------------------------------------------
pub fn write_wav_i16(
    path: &std::path::Path,
    rate: u32,
    channels: u16,
    samples: &[i16],
) -> std::io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out)
}

/// A 16-bit PCM WAV: (rate, channels, samples).
pub fn read_wav_i16(data: &[u8]) -> Result<(u32, u16, Vec<i16>), DecodeError> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(derr("not a WAV file"));
    }
    let mut pos = 12;
    let (mut rate, mut channels, mut bits) = (0u32, 0u16, 0u16);
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &data[pos + 8..(pos + 8 + size).min(data.len())];
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            if bits != 16 {
                return Err(derr(format!("{bits}-bit WAV (only 16-bit here)")));
            }
            let s = body
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            return Ok((rate, channels, s));
        }
        pos += 8 + size + (size & 1);
    }
    Err(derr("WAV without data"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P61: a damaged file's length doesn't decide how much memory is asked for.
    #[test]
    fn a_damaged_length_does_not_reserve_gigabytes() {
        let mut data = vec![0u8; 4096];
        data[4000..4004].copy_from_slice(b"OggS");
        data[4006..4014].copy_from_slice(&(1u64 << 32).to_le_bytes());
        assert_eq!(last_granule(&data), Some(1 << 32));
        assert_eq!(samples_to_reserve(&data), 64 * 4096);
    }

    #[test]
    fn stereo_folding() {
        let mono = Pcm {
            rate: 8000,
            channels: 1,
            samples: vec![0.5, -0.5],
        };
        assert_eq!(to_stereo(&mono), vec![0.5, 0.5, -0.5, -0.5]);
        let quad = Pcm {
            rate: 8000,
            channels: 4,
            samples: vec![0.1, 0.2, 0.3, 0.4],
        };
        let s = to_stereo(&quad);
        assert!((s[0] - 0.2).abs() < 1e-6 && (s[1] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn resample_length_and_tone() {
        // one second of a 1 kHz tone at 44.1 kHz -> 48 kHz
        let n = 44100;
        let mono: Vec<f32> = (0..n)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / 44100.0).sin() * 0.5)
            .collect();
        let out = resample(mono, 1, 44100, 48000).unwrap();
        assert!((out.len() as i64 - 48000).abs() <= 2, "{}", out.len());
        let peak = out[1000..47000].iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.01, "{peak}");
    }

    /// P54.39f (D636): the Ogg Vorbis fast path gives the same samples as decoding to f32 and converting.
    #[test]
    fn vorbis_straight_to_i16_is_the_same() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../qrs-formats/tests/fixtures/feedpak/extended.feedpak/stems/full.ogg");
        let enc = EncodedAudio {
            codec: Codec::Ogg,
            data: std::fs::read(dir).unwrap(),
            origin: "full.ogg".into(),
        };
        let pcm = decode(&enc).unwrap();
        let slow = to_song_buffer(pcm.clone(), pcm.rate).unwrap();
        let fast = vorbis_i16(&enc.data, pcm.rate, &|| true)
            .unwrap()
            .expect("the fast path");
        assert!(!slow.samples.is_empty());
        assert_eq!(slow.samples, fast.samples);
        assert_eq!(decode_song(&enc, pcm.rate).unwrap().samples, slow.samples);
        // another rate: the resampling path
        assert!(vorbis_i16(&enc.data, pcm.rate + 1, &|| true).unwrap().is_none());
        // (R3 L9) nobody waiting any more: it stops within a packet or two of being told
        let asked = std::cell::Cell::new(0);
        let few = || asked.replace(asked.get() + 1) < 3;
        assert!(decode_song_while(&enc, pcm.rate, &few).is_err());
        assert_eq!(asked.get(), 4);
        assert!(last_granule(&enc.data).is_some_and(|g| g as usize >= pcm.frames()));
    }

    #[test]
    fn wav_roundtrip() {
        let dir = std::env::temp_dir().join(format!("qrs-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.wav");
        write_wav_i16(&p, 48000, 2, &[1, -2, 3, -4]).unwrap();
        let (r, c, s) = read_wav_i16(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!((r, c, s), (48000, 2, vec![1, -2, 3, -4]));
        std::fs::remove_dir_all(dir).ok();
    }

    /// P58.1 (D800): a song that decodes over full scale (a lossy master's overs, up to +2 dBFS measured) keeps its
    /// peaks in the song buffer instead of being hard-clipped, and the output plays it as loud as before.
    #[test]
    fn a_song_over_full_scale_is_not_clipped_by_the_decoder() {
        // 1 s of 440 Hz peaking at +2.5 dBFS (1.33), stereo at 48 kHz
        let rate = 48000;
        let peak = 10f32.powf(2.5 / 20.0);
        let samples: Vec<f32> = (0..rate as usize)
            .flat_map(|i| {
                let v = peak * (i as f32 * 2.0 * std::f32::consts::PI * 440.0 / rate as f32).sin();
                [v, v]
            })
            .collect();
        let pcm = Pcm {
            rate,
            channels: 2,
            samples: samples.clone(),
        };
        // runs of samples stuck at full scale
        let runs = |b: &[i16]| {
            b.windows(2)
                .filter(|w| (w[0] as i32).abs() >= 32767 && (w[1] as i32).abs() < 32767)
                .count()
        };
        let before: Vec<i16> = samples.iter().map(|&s| f32_to_i16(s)).collect();
        let after = to_song_buffer(pcm, rate).unwrap();
        let (rb, ra) = (runs(&before), runs(&after.samples));
        println!("clipped runs: before {rb}, after {ra}");
        assert!(rb > 800, "the old conversion clipped every crest ({rb})");
        assert_eq!(ra, 0, "clipped runs in the song buffer");
        // given back at the output: the peak heard (at unity) is the decoded peak
        let got = after
            .samples
            .iter()
            .map(|&s| (s as f32 / 32768.0 * SONG_MAKEUP).abs())
            .fold(0f32, f32::max);
        assert!((got - peak).abs() < 0.002, "peak {got} vs {peak}");
    }

    #[test]
    fn conversion_clips() {
        assert_eq!(f32_to_i16(1.5), 32767);
        assert_eq!(f32_to_i16(-1.5), -32768);
        assert_eq!(f32_to_i16(0.5), 16383);
        assert_eq!(f32_to_i16(-0.5), -16383);
    }
}
