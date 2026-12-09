//! Plain-language explanations for messages the core, the root helper and native tools return.
//!
//! Those messages carry names, paths and numbers, so they are not catalogue keys and reach the
//! interface in English (U6). For the messages TuxMaid itself writes, the first matching fragment
//! below selects a translated explanation of what happened and what to do. The original message is
//! never dropped: it follows as a technical detail, because it names the file, the package or the
//! system's own diagnostic. A message no fragment matches is shown unchanged.

use tuxmaid_core::i18n::{has_turkish_entry, translate, Language};

/// A fragment of an application-owned message, and the catalogue key that explains it. More
/// specific fragments come first.
pub const EXPLANATIONS: &[(&str, &str)] = &[
    (
        "partially completed: everything the review listed was removed",
        "Partly done: everything in the review was removed. Files added or changed after the review were kept, with the folders that hold them.",
    ),
    (
        "it was kept as .tuxmaid-removing-",
        "The item changed while it was being removed and was kept, unchanged, under a temporary name next to it. Rename it back if you need it.",
    ),
    (
        "already gone before this operation",
        "The item was already gone; nothing was done.",
    ),
    (
        "rescan and review again",
        "The item changed since the scan. Scan again and review it again.",
    ),
    (
        "authorization was cancelled or the password was not accepted",
        "Authorization was cancelled or the password was not accepted; nothing was changed.",
    ),
    (
        "not authorized (",
        "The action was not authorized: the password dialog was closed, the system's policy refused it, or no authentication agent is running. Nothing was changed.",
    ),
    (
        "is running (its database is locked)",
        "The package manager is busy; nothing was removed. Try again when it has finished.",
    ),
    (
        "changed since it was reviewed",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "changed since they were reviewed",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "changed since review",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "that was reviewed; nothing was",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "the one that was reviewed; nothing was removed",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "changed while it was checked; nothing was removed",
        "It changed after the review, so it was left untouched. Review it again.",
    ),
    (
        "it was put back and nothing was removed",
        "It changed while it was being removed; it was put back and nothing was removed.",
    ),
    (
        "was not part of the review",
        "This item was not part of the review; nothing was changed.",
    ),
    (
        "mount boundary",
        "Another filesystem is mounted inside this folder, so nothing was removed.",
    ),
    (
        "not owned by the current user",
        "Part of this item belongs to another user, so nothing was removed.",
    ),
    (
        "does not record when files were created",
        "This filesystem cannot prove that files are unchanged since the review, so permanent deletion is refused here. Moving to the Trash is still possible.",
    ),
    (
        "cannot tell a replaced file from the reviewed one",
        "This filesystem cannot prove that files are unchanged since the review, so permanent deletion is refused here. Moving to the Trash is still possible.",
    ),
    (
        "levels deep",
        "The folder is nested too deeply to remove safely; nothing was removed.",
    ),
    (
        "too many to review one by one",
        "The folder holds too many entries to review one by one; nothing was removed.",
    ),
    (
        "History record could not be written",
        "Done, but its History record could not be written. Restore it from the file manager if needed.",
    ),
    (
        "Trash information file could not be removed",
        "The item was deleted, but its Trash information file remains; the file manager may show a stale entry.",
    ),
    (
        "the backup could not be written, so nothing was changed",
        "The backup could not be written, so nothing was changed.",
    ),
    (
        "cache item(s) could not be removed",
        "Some items could not be removed; the others were removed.",
    ),
    (
        "not the reviewed",
        "The package version changed after the review; nothing was removed.",
    ),
];

/// The explanation key for an application-owned message, if TuxMaid wrote it.
pub fn explanation_for(message: &str) -> Option<&'static str> {
    if let Some((_, key)) = EXPLANATIONS
        .iter()
        .find(|(fragment, _)| message.contains(fragment))
    {
        return Some(key);
    }
    // "<item>: Close <application> first"
    if message.contains(": Close ") && message.trim_end().ends_with(" first") {
        return Some("Close the application first, then try again.");
    }
    None
}

/// Application-owned sentences that carry a value (a path, a name): (English prefix, English
/// suffix, catalogue key with `{value}`). The value itself stays exact.
pub const VALUE_TEMPLATES: &[(&str, &str, &str)] = &[(
    "Moves ",
    " back to its original location",
    "Moves {value} back to its original location",
)];

/// Operation names with a value, as review plans title them (History lists them).
pub const TITLE_TEMPLATES: &[(&str, &str, &str)] = &[
    ("Terminate Process ", "", "Terminate process {value}"),
    ("Create a snapshot of ", "", "Create a snapshot of {value}"),
    ("Delete snapshot ", "", "Delete snapshot {value}"),
    ("Enable repository ", "", "Enable repository {value}"),
    ("Disable repository ", "", "Disable repository {value}"),
    (
        "Clean the ",
        " download cache",
        "Clean the {value} download cache",
    ),
    ("Clean ", "", "Clean {value}"),
];

fn fill_template(
    text: &str,
    templates: &[(&str, &str, &str)],
    language: Language,
) -> Option<String> {
    templates.iter().find_map(|(prefix, suffix, key)| {
        let value = text.strip_prefix(prefix)?.strip_suffix(suffix)?;
        Some(translate(key, language).replace("{value}", translate(value, language)))
    })
}

/// A sentence TuxMaid itself wrote (a review reason, a result detail such as "Restored: …"), in
/// `language`: a catalogue entry, "<catalogue word>: <value>", or one of [`VALUE_TEMPLATES`].
/// Anything else (a system tool's own message) is shown as it is. Not for names of files or
/// entries: those use [`localized_label`].
pub fn localized_record_text(text: &str, language: Language) -> String {
    if language == Language::English {
        return text.to_string();
    }
    if has_turkish_entry(text) {
        return translate(text, language).to_string();
    }
    if let Some((head, value)) = text.split_once(": ") {
        if has_turkish_entry(head) {
            return format!("{}: {value}", translate(head, language));
        }
    }
    fill_template(text, VALUE_TEMPLATES, language).unwrap_or_else(|| text.to_string())
}

/// An operation's name as a review plan titles it, in `language`; History shows these.
pub fn localized_operation_name(title: &str, language: Language) -> String {
    if language == Language::English {
        return title.to_string();
    }
    let sentence = localized_record_text(title, language);
    if sentence != title {
        return sentence;
    }
    fill_template(title, TITLE_TEMPLATES, language).unwrap_or(sentence)
}

/// The name of an item (a file, a cache, an entry): a catalogue name is translated, any other
/// name stays exactly as it is.
pub fn localized_label(label: &str, language: Language) -> String {
    if let Some(name) = label.strip_prefix("Application: ") {
        return format!("{}: {name}", translate("Application", language));
    }
    translate(label, language).to_string()
}

/// `message` as the interface shows it: in English unchanged; in another language, the translated
/// explanation followed by the original message as a technical detail.
pub fn localized(message: &str, language: Language) -> String {
    if language == Language::English {
        return message.to_string();
    }
    match explanation_for(message) {
        Some(key) => format!(
            "{}\n{}: {message}",
            translate(key, language),
            translate("Technical details", language)
        ),
        None => localized_record_text(message, language),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_template_has_a_turkish_entry() {
        for (_, _, key) in VALUE_TEMPLATES.iter().chain(TITLE_TEMPLATES) {
            assert!(has_turkish_entry(key), "missing Turkish entry: {key}");
        }
    }

    #[test]
    fn restore_texts_read_in_turkish_and_names_stay_exact() {
        let tr = |text| localized_record_text(text, Language::Turkish);
        assert_eq!(
            tr("Restored: /home/u/a.txt"),
            "Geri yüklendi: /home/u/a.txt"
        );
        assert_eq!(
            tr("Moves /home/u/.local/share/Trash/files/a.txt back to its original location"),
            "/home/u/.local/share/Trash/files/a.txt öğesini özgün konumuna geri taşır"
        );
        assert_eq!(
            localized_record_text("Restored: /x", Language::English),
            "Restored: /x"
        );
        // File and entry names are never rewritten, whatever words they hold.
        for name in [
            "Clean Code.pdf",
            "Error: x.txt",
            "notes.txt",
            "Restored: draft.md",
        ] {
            assert_eq!(localized_label(name, Language::Turkish), name);
        }
        assert_eq!(
            localized_label("Application: Firefox", Language::Turkish),
            "Uygulama: Firefox"
        );
    }

    #[test]
    fn every_operation_name_a_review_plan_gives_reads_in_turkish() {
        use tuxmaid_core::review;
        use tuxmaid_core::startup::StartupChange;
        let path = std::path::Path::new("/home/u/.config/autostart/x.desktop");
        let mut titles: Vec<(String, Option<&str>)> = vec![
            (review::cleanup_plan("Smart Clean", &[]).title, None),
            (
                review::cleanup_plan("Browser Cache Cleanup", &[]).title,
                None,
            ),
            (review::purge_plan(&[]).title, None),
            (review::hosts_plan(&[]).title, None),
            (review::docker_build_cache_plan(1).title, None),
            (review::journal_vacuum_plan(2, 1).title, None),
            (
                review::smart_selftest_plan("WDC X", "/o").title,
                Some("WDC X"),
            ),
            (review::analyzer_trash_plan(&[], 0).title, None),
            (review::duplicate_trash_plan(&[], 0).title, None),
            (review::large_files_trash_plan(&[], 0).title, None),
            (review::downloads_trash_plan(&[], 0).title, None),
            (
                review::restore_plan(path, std::path::Path::new("/home/u/a")).title,
                None,
            ),
            // Titles built from a value, as the plan constructors format them.
            ("Clean Cargo registry".into(), Some("Cargo registry")),
            ("Terminate Process gedit".into(), Some("gedit")),
            ("Stop service: cups.service".into(), Some("cups.service")),
            ("Uninstall packages".into(), None),
            ("Create a snapshot of /home".into(), Some("/home")),
            ("Delete snapshot 42".into(), Some("42")),
            ("Enable repository updates".into(), Some("updates")),
            ("Disable repository updates".into(), Some("updates")),
            ("Clean the pacman download cache".into(), Some("pacman")),
        ];
        for change in [
            StartupChange::Add {
                name: "X".into(),
                exec: "/usr/bin/true".into(),
            },
            StartupChange::Disable { id: "x".into() },
            StartupChange::Enable { id: "x".into() },
            StartupChange::Remove { id: "x".into() },
        ] {
            titles.push((
                review::startup_plan(&change, path, "Fixture App", None).title,
                Some("Fixture App"),
            ));
        }
        for (title, value) in titles {
            let turkish = localized_operation_name(&title, Language::Turkish);
            assert_ne!(turkish, title, "{title} has no Turkish name");
            if let Some(value) = value {
                assert!(turkish.contains(value), "{title} -> {turkish}");
            }
            assert!(
                !turkish.contains("Clean") && !turkish.contains("the "),
                "{title} -> {turkish}"
            );
        }
    }

    #[test]
    fn every_explanation_has_a_turkish_entry() {
        for (_, key) in EXPLANATIONS {
            assert!(has_turkish_entry(key), "missing Turkish entry: {key}");
        }
        assert!(has_turkish_entry(
            "Close the application first, then try again."
        ));
        assert!(has_turkish_entry("Technical details"));
    }

    #[test]
    fn the_original_message_is_kept_as_a_technical_detail() {
        let raw = "Disposable cache: already gone before this operation; nothing was done";
        let shown = localized(raw, Language::Turkish);
        assert!(shown.ends_with(raw), "{shown}");
        assert!(shown.starts_with(translate(
            "The item was already gone; nothing was done.",
            Language::Turkish
        )));
        assert_eq!(localized(raw, Language::English), raw);
    }

    #[test]
    fn an_unknown_message_is_shown_unchanged() {
        let raw = "dpkg: error processing package foo (--remove)";
        assert_eq!(localized(raw, Language::Turkish), raw);
    }

    #[test]
    fn the_partial_removal_note_is_explained() {
        let raw = "Cache: partially completed: everything the review listed was removed, but 2 entries added or replaced after the review were kept, with the folders holding them (a, b)";
        assert!(explanation_for(raw).is_some_and(|key| key.starts_with("Partly done")));
    }

    #[test]
    fn the_explained_fragments_are_still_written_by_the_core() {
        // Each fragment must still occur in the source that writes it, or its explanation would
        // silently stop applying.
        let mut sources = String::new();
        for dir in [
            "../tuxmaid-core/src",
            "../tuxmaid-helper/src",
            "../tuxmaid-linux/src",
        ] {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
            let mut pending = vec![root];
            while let Some(dir) = pending.pop() {
                for entry in std::fs::read_dir(&dir).expect("source dir").flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        pending.push(path);
                    } else if path.extension().is_some_and(|ext| ext == "rs") {
                        sources.push_str(&std::fs::read_to_string(&path).expect("source"));
                    }
                }
            }
        }
        for (fragment, _) in EXPLANATIONS {
            let probe = fragment.replace(".tuxmaid-removing-", "");
            assert!(
                sources.contains(probe.trim()),
                "no longer written: {fragment}"
            );
        }
    }
}
