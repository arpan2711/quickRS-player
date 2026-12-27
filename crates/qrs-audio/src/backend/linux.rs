//! What Linux needs beside cpal's ALSA host: a card's name that stays put, a cheap look for cards coming and going,
//! and whether the desktop's default input is a microphone. Only Linux calls the parts that touch the system.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

/// "plughw:CARD=2,DEV=0" split into its card and device.
fn parts(pcm: &str) -> Option<(&str, &str)> {
    pcm.strip_prefix("plughw:CARD=")?.split_once(",DEV=")
}

/// The device under its card's own name ("plughw:CARD=Adapter,DEV=0"): ALSA numbers the cards in the order they
/// turn up, so a number can mean another card after a restart or a replug. Unchanged when the name isn't known.
pub fn named_card(pcm: &str) -> String {
    with_card(pcm, |card| {
        let n: u32 = card.parse().ok()?;
        let id = std::fs::read_to_string(format!("/proc/asound/card{n}/id")).ok()?;
        Some(id.trim().to_string())
    })
    .unwrap_or_else(|| pcm.to_string())
}

/// The id quickRS 0.6.0 saved for this device: its card's number as it is now. None when the card isn't there.
pub fn numbered_card(pcm: &str) -> Option<String> {
    with_card(pcm, |card| {
        // (/proc/asound/<name> is a link to card<n>)
        let link = std::fs::read_link(format!("/proc/asound/{card}")).ok()?;
        Some(link.to_str()?.strip_prefix("card")?.to_string())
    })
}

fn with_card(pcm: &str, other: impl Fn(&str) -> Option<String>) -> Option<String> {
    let (card, dev) = parts(pcm)?;
    let card = other(card).filter(|c| !c.is_empty())?;
    Some(format!("plughw:CARD={card},DEV={dev}"))
}

/// What the device manager compares to see that something changed: the sound cards, and the default input.
/// Reading them opens no device.
pub fn snapshot() -> (String, Option<String>) {
    (
        std::fs::read_to_string("/proc/asound/cards").unwrap_or_default(),
        default_source(),
    )
}

fn default_source() -> Option<String> {
    let name = pactl(&["get-default-source"])?.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// Whether the desktop's default input is a microphone. False when it can't be told (no `pactl`).
pub fn default_input_is_microphone() -> bool {
    let Some(name) = default_source() else {
        return false;
    };
    pactl(&["list", "sources"]).is_some_and(|list| is_microphone(&list, &name))
}

/// `pactl`'s answer in English, or None when it isn't there, fails or takes too long.
fn pactl(args: &[&str]) -> Option<String> {
    let mut child = Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = out.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(Duration::from_secs(2));
    if text.is_err() {
        let _ = child.kill();
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    text.ok().filter(|_| ok)
}

/// Whether the source called `name` in `pactl list sources` is a microphone: a webcam, headset or Bluetooth one, or
/// a built-in card listening on a mic port. A USB box that doesn't say it's one of those is taken for a guitar's
/// (an interface may call its inputs "Mic" with a guitar plugged in).
fn is_microphone(list: &str, name: &str) -> bool {
    let wanted = format!("Name: {name}");
    let Some(block) = list
        .split("Source #")
        .find(|b| b.lines().any(|l| l.trim() == wanted))
    else {
        return false;
    };
    if name.ends_with(".monitor") || name.to_lowercase().contains("rocksmith") {
        return false;
    }
    let lines = || block.lines().map(str::trim);
    let prop = |key: &str| {
        lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(" = "))
            .map(|v| v.trim_matches('"'))
    };
    if matches!(
        prop("device.form_factor"),
        Some("webcam" | "microphone" | "headset" | "hands-free")
    ) {
        return true;
    }
    match prop("device.bus") {
        Some("bluetooth") => true,
        Some("pci") => {
            let Some(port) = lines().find_map(|l| l.strip_prefix("Active Port: ")) else {
                return false;
            };
            let lead = format!("{port}: ");
            match lines().find(|l| l.starts_with(&lead)) {
                // (an older pactl gives no type: the port's name says it)
                Some(l) if l.contains("type: ") => l.contains("type: Mic"),
                _ => port.ends_with("mic"),
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str, bus: &str, form: &str, port: &str, kind: &str) -> String {
        format!(
            "Source #59\n\tState: SUSPENDED\n\tName: {name}\n\tProperties:\n\t\tdevice.bus = \"{bus}\"\n\
             \t\tdevice.form_factor = \"{form}\"\n\tPorts:\n\t\t{port}: Input (type: {kind}, priority: 1)\n\
             \tActive Port: {port}\n"
        )
    }

    #[test]
    fn a_laptop_mic_is_a_microphone_a_line_input_is_not() {
        let mic = source("a", "pci", "internal", "analog-input-internal-mic", "Mic");
        assert!(is_microphone(&mic, "a"));
        let line = source("a", "pci", "internal", "analog-input-linein", "Line");
        assert!(!is_microphone(&line, "a"));
    }

    #[test]
    fn a_usb_interface_is_not_taken_for_one_a_webcam_is() {
        let interface = source("a", "usb", "", "[In] Mic1", "Mic");
        assert!(!is_microphone(&interface, "a"));
        let webcam = source("a", "usb", "webcam", "analog-input-mic", "Mic");
        assert!(is_microphone(&webcam, "a"));
        let cable = "alsa_input.usb-Hercules_Rocksmith_USB_Guitar_Adapter-00";
        let cable_text = source(cable, "usb", "microphone", "analog-input-mic", "Mic");
        assert!(!is_microphone(&cable_text, cable));
    }

    #[test]
    fn only_the_source_asked_about_is_read() {
        let list = source("a", "usb", "", "x", "Line") + &source("b", "bluetooth", "", "y", "Mic");
        assert!(!is_microphone(&list, "a"));
        assert!(is_microphone(&list, "b"));
        assert!(!is_microphone(&list, "gone"));
    }

    #[test]
    fn a_device_id_swaps_its_card_and_keeps_its_device() {
        let named = with_card("plughw:CARD=2,DEV=1", |c| (c == "2").then(|| "Adapter".into()));
        assert_eq!(named.as_deref(), Some("plughw:CARD=Adapter,DEV=1"));
        assert_eq!(with_card("default-in", |_| Some("x".into())), None);
    }
}
