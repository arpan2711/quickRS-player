//! The hints' rules, checked over the sources (P57.3, P57.12, D739): a tip's key slot holds keys only, and every hint
//! is on the one plate (`qrs_ui::tip`), none on egui's own tooltip.

use std::path::{Path, PathBuf};

fn sources() -> Vec<(PathBuf, String)> {
    fn walk(d: &Path, out: &mut Vec<(PathBuf, String)>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("tipcheck.rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                // (a module's own tests may show words in the slot on purpose: tip.rs's does)
                let s = match s.find("#[cfg(test)]\nmod tests") {
                    Some(i) => s[..i].to_string(),
                    None => s,
                };
                out.push((p.clone(), s));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    walk(&root.join("src"), &mut out);
    walk(&root.join("../qrs-ui/src"), &mut out);
    out
}

/// The text of a call's argument list from `from` (just after its open paren) to its close paren.
fn args(s: &str, from: usize) -> &str {
    let b = s.as_bytes();
    let (mut depth, mut i) = (0i32, from);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    return &s[from..i];
                }
                depth -= 1;
            }
            _ => {}
        }
        i += 1;
    }
    &s[from..]
}

/// The string literals in `code` (escapes kept as written).
fn literals(code: &str) -> Vec<String> {
    code.split('"').skip(1).step_by(2).map(str::to_string).collect()
}

/// Every literal handed to a tip's key slot (`Tip::keys`) names keys only: no words, no usage hint (the owner's
/// "indented" hints were words drawn one key cap each).
#[test]
fn a_tips_key_slot_holds_only_keys() {
    let mut bad = Vec::new();
    let mut seen = 0;
    for (p, s) in sources() {
        let mut at = 0;
        while let Some(i) = s[at..].find(".keys(") {
            let start = at + i + ".keys(".len();
            at = start;
            let a = args(&s, start);
            if a.trim().is_empty() {
                continue;
            }
            for lit in literals(a) {
                // a format string's holes are filled with numbers ("{}" for a scene's 1-4)
                let mut k = String::new();
                let mut hole = false;
                for c in lit.chars() {
                    match c {
                        '{' => hole = true,
                        '}' if hole => {
                            hole = false;
                            k.push('1');
                        }
                        _ if hole => {}
                        _ => k.push(c),
                    }
                }
                let k = k
                    .replace("\\u{2191}", "\u{2191}")
                    .replace("\\u{2193}", "\u{2193}");
                seen += 1;
                if !qrs_ui::tip::is_keys(&k) {
                    let line = s[..start].lines().count();
                    bad.push(format!("{}:{line}: {lit:?}", p.display()));
                }
            }
        }
    }
    assert!(seen > 20, "the scan found the tips ({seen})");
    assert!(
        bad.is_empty(),
        "words in a tip's key slot (use .note() or .how()): {bad:#?}"
    );
}

/// Every hint goes on the one plate: no egui stock tooltip (it is unstyled, the same in every theme).
#[test]
fn no_stock_tooltips_left() {
    let needles = [
        concat!("on_hover_", "text("),
        concat!("on_hover_", "ui("),
        concat!("on_disabled_hover_", "text("),
    ];
    let mut bad = Vec::new();
    for (p, s) in sources() {
        for (i, l) in s.lines().enumerate() {
            if l.trim_start().starts_with("//") {
                continue;
            }
            if needles.iter().any(|n| l.contains(n)) {
                bad.push(format!("{}:{}", p.display(), i + 1));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "egui tooltips (use qrs_ui::tip::TipExt::tip): {bad:#?}"
    );
}
