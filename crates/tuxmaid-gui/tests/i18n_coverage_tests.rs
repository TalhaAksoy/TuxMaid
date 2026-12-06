//! Every literal key the desktop UI renders through `translate()` or the views' `t()` helper must
//! have a Turkish catalogue entry.

use std::fs;
use std::path::{Path, PathBuf};
use tuxmaid_core::i18n::has_turkish_entry;

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Literal string arguments of `t("…")`, `t(\n "…")` and `translate("…"` calls.
fn literal_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for marker in ["t(", "translate("] {
        let mut rest = source;
        while let Some(index) = rest.find(marker) {
            let before = rest[..index].chars().last();
            rest = &rest[index + marker.len()..];
            // `t(` must be a call, not the tail of another identifier such as `format!(`/`get(`.
            if marker == "t(" && before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let trimmed = rest.trim_start();
            let Some(literal) = trimmed.strip_prefix('"') else {
                continue;
            };
            let mut key = String::new();
            let mut chars = literal.chars();
            let mut closed = false;
            while let Some(c) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some('n') => key.push('\n'),
                        Some('"') => key.push('"'),
                        Some('\\') => key.push('\\'),
                        Some(other) => {
                            key.push('\\');
                            key.push(other);
                        }
                        None => break,
                    },
                    '"' => {
                        closed = true;
                        break;
                    }
                    other => key.push(other),
                }
            }
            if closed && !key.is_empty() {
                keys.push(key);
            }
        }
    }
    keys
}

#[test]
fn every_rendered_key_has_a_turkish_entry() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut missing = Vec::new();
    for file in files {
        let source = fs::read_to_string(&file).expect("read source");
        for key in literal_keys(&source) {
            if !has_turkish_entry(&key) {
                missing.push(format!(
                    "{}: {key:?}",
                    file.strip_prefix(&src).unwrap_or(&file).display()
                ));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} key(s) lack a Turkish entry:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn the_key_extractor_finds_calls_and_skips_other_identifiers() {
    let source = r#"let a = t("Alpha"); let b = translate("Beta", lang); let c = get("Gamma"); let d = t(
        "Delta",
    );"#;
    assert_eq!(literal_keys(source), vec!["Alpha", "Delta", "Beta"]);
}
