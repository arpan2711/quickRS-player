//! How big a song file's text may be before it's parsed (P61). A crafted file of a few KB overflowed the stack or
//! asked for gigabytes, which ends the process past any `catch_unwind`. Each limit is far above the largest in the
//! owner's 2,917 songs (2026-12: chart JSON 4.2 MB and 385k values, XML 23 MB and 103k tags, manifest YAML 2.5 KB
//! with 5 `[` / `{` and 6 leading indent; 99 phrase iterations, levels to 29, 31k notes over a whole ladder).

use crate::error::{Error, Result};

/// JSON text and the values in it (each costs some 100 bytes once parsed).
pub const MAX_JSON: usize = 48 << 20;
pub const MAX_JSON_VALUES: usize = 4_000_000;
/// One pack's JSON files together (a manifest can name the same big chart over and over), and its parts.
pub const MAX_PACK_JSON: usize = 96 << 20;
pub const MAX_PACK_VALUES: usize = 8_000_000;
pub const MAX_PARTS: usize = 64;
/// XML text, its tags, and how deep they nest (the parser recurses once per level).
pub const MAX_XML: usize = 96 << 20;
pub const MAX_XML_TAGS: usize = 2_000_000;
pub const MAX_XML_DEPTH: usize = 64;
/// A manifest.yaml, its `[` and `{` (the parser is slow on deep nesting), and one line's indent.
pub const MAX_YAML: usize = 1 << 20;
pub const MAX_YAML_FLOWS: usize = 5_000;
pub const MAX_YAML_INDENT: usize = 128;
/// A chart's phrases and phrase iterations, its difficulty levels, the phrase ids in its linked lists, and the
/// notes and chords a ladder holds over all phrases and levels (past that the chart has no ladder).
pub const MAX_PHRASES: usize = 10_000;
pub const MAX_LEVELS: usize = 256;
pub const MAX_LINKED: usize = 20_000;
pub const MAX_LADDER_EVENTS: usize = 2_000_000;

fn too_big(what: &str) -> Error {
    Error::Other(format!("too large to read safely: {what}"))
}

/// A count inside its limit.
pub fn count(n: usize, max: usize, what: &str) -> Result<()> {
    if n > max {
        return Err(too_big(&format!("{n} {what} (at most {max})")));
    }
    Ok(())
}

/// The values in `text`, when it and they are inside their limits.
pub fn check_json(text: &[u8]) -> Result<usize> {
    count(text.len(), MAX_JSON, "bytes of JSON")?;
    let (mut values, mut in_str, mut escaped) = (0usize, false, false);
    for &c in text {
        if in_str {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b',' | b'[' | b'{' => values += 1,
            _ => {}
        }
    }
    count(values, MAX_JSON_VALUES, "values in the JSON")?;
    Ok(values)
}

pub fn check_yaml(text: &str) -> Result<()> {
    count(text.len(), MAX_YAML, "bytes of YAML")?;
    let flows = text.bytes().filter(|&c| c == b'[' || c == b'{').count();
    count(flows, MAX_YAML_FLOWS, "lists and maps in the YAML")?;
    for line in text.lines() {
        let lead = line.len() - line.trim_start_matches([' ', '\t', '-', '?', ':']).len();
        count(lead, MAX_YAML_INDENT, "columns of YAML indent")?;
    }
    Ok(())
}

/// Tag count and nesting, read without recursion. Comments, CDATA and quoted attribute values are passed over; text
/// that isn't well-formed is left for the parser to refuse.
pub fn check_xml(text: &str) -> Result<()> {
    count(text.len(), MAX_XML, "bytes of XML")?;
    let b = text.as_bytes();
    let (mut i, mut depth, mut tags) = (0usize, 0usize, 0usize);
    let past = |from: usize, end: &str| text[from..].find(end).map_or(b.len(), |k| from + k + end.len());
    while let Some(k) = text[i..].find('<') {
        i += k;
        tags += 1;
        count(tags, MAX_XML_TAGS, "XML tags")?;
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = past(i + 4, "-->");
        } else if rest.starts_with(b"<![CDATA[") {
            i = past(i + 9, "]]>");
        } else if rest.starts_with(b"<?") {
            i = past(i + 2, "?>");
        } else if rest.starts_with(b"<!") {
            i += 2;
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i += 2;
        } else {
            let (mut j, mut quote) = (i + 1, 0u8);
            while j < b.len() {
                let c = b[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' || c == b'<' {
                    break;
                }
                j += 1;
            }
            if j < b.len() && b[j] == b'>' && b[j - 1] != b'/' {
                depth += 1;
                count(depth, MAX_XML_DEPTH, "levels of nested XML")?;
            }
            i = j.max(i + 1);
        }
    }
    Ok(())
}
