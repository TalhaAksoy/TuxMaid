//! `/etc/hosts`: parsing, validation and exact edits.
//!
//! Every line is kept as it was read; an edit replaces, inserts or removes whole lines, so comments,
//! spacing and lines TuxMaid does not understand survive unchanged. The file is written by the
//! privileged helper only (`tuxmaid-helper hosts-write`), after the user reviewed the exact
//! difference, and only if the file still has the content that difference was computed from.

use std::net::IpAddr;

pub const HOSTS_PATH: &str = "/etc/hosts";

/// One line of the hosts file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostsLine {
    /// `address name [aliases…] [# comment]`.
    Entry {
        address: IpAddr,
        names: Vec<String>,
        comment: Option<String>,
        raw: String,
    },
    Comment(String),
    Blank(String),
    /// Text that is not a valid entry; kept as is and reported.
    Invalid(String),
}

impl HostsLine {
    pub fn raw(&self) -> &str {
        match self {
            Self::Entry { raw, .. }
            | Self::Comment(raw)
            | Self::Blank(raw)
            | Self::Invalid(raw) => raw,
        }
    }

    /// A loopback entry that names `localhost`: the system depends on it.
    pub fn is_protected(&self) -> bool {
        matches!(self, Self::Entry { address, names, .. }
            if address.is_loopback() && names.iter().any(|n| n == "localhost"))
    }
}

/// Whether `name` is a valid host name: dot-separated labels of letters, digits and inner hyphens,
/// each 1–63 characters, 253 characters in total.
pub fn valid_hostname(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

pub fn parse_line(raw: &str) -> HostsLine {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return HostsLine::Blank(raw.to_string());
    }
    if trimmed.starts_with('#') {
        return HostsLine::Comment(raw.to_string());
    }
    let (body, comment) = match trimmed.split_once('#') {
        Some((body, comment)) => (body, Some(comment.trim().to_string())),
        None => (trimmed, None),
    };
    let mut fields = body.split_whitespace();
    let Some(address) = fields.next().and_then(|a| a.parse::<IpAddr>().ok()) else {
        return HostsLine::Invalid(raw.to_string());
    };
    let names: Vec<String> = fields.map(str::to_string).collect();
    if names.is_empty() || !names.iter().all(|n| valid_hostname(n)) {
        return HostsLine::Invalid(raw.to_string());
    }
    HostsLine::Entry {
        address,
        names,
        comment,
        raw: raw.to_string(),
    }
}

/// The whole file as lines, plus whether it ended with a newline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostsFile {
    pub lines: Vec<HostsLine>,
    pub trailing_newline: bool,
}

/// Something worth telling the user before they write the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostsWarning {
    /// The same name maps to different addresses of the same family.
    Conflict {
        name: String,
        lines: Vec<usize>,
    },
    /// The same address and name appear more than once.
    Duplicate {
        name: String,
        lines: Vec<usize>,
    },
    Invalid {
        line: usize,
    },
}

impl HostsFile {
    pub fn parse(text: &str) -> Self {
        Self {
            lines: text.lines().map(parse_line).collect(),
            trailing_newline: text.is_empty() || text.ends_with('\n'),
        }
    }

    pub fn render(&self) -> String {
        let mut text = self
            .lines
            .iter()
            .map(HostsLine::raw)
            .collect::<Vec<_>>()
            .join("\n");
        if self.trailing_newline && !self.lines.is_empty() {
            text.push('\n');
        }
        text
    }

    /// Entries that conflict, repeat, or cannot be read.
    pub fn warnings(&self) -> Vec<HostsWarning> {
        use std::collections::BTreeMap;
        let mut by_name: BTreeMap<(String, bool), Vec<(usize, IpAddr)>> = BTreeMap::new();
        let mut warnings = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            match line {
                HostsLine::Entry { address, names, .. } => {
                    for name in names {
                        by_name
                            .entry((name.to_lowercase(), address.is_ipv4()))
                            .or_default()
                            .push((index, *address));
                    }
                }
                HostsLine::Invalid(_) => warnings.push(HostsWarning::Invalid { line: index }),
                _ => {}
            }
        }
        for ((name, _), uses) in by_name {
            if uses.len() < 2 {
                continue;
            }
            let lines = uses.iter().map(|(line, _)| *line).collect();
            let first = uses[0].1;
            if uses.iter().all(|(_, address)| *address == first) {
                warnings.push(HostsWarning::Duplicate { name, lines });
            } else {
                warnings.push(HostsWarning::Conflict { name, lines });
            }
        }
        warnings
    }
}

/// One edit the user asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostsEdit {
    Add {
        address: String,
        names: Vec<String>,
        comment: Option<String>,
    },
    Replace {
        line: usize,
        address: String,
        names: Vec<String>,
        comment: Option<String>,
    },
    Remove {
        line: usize,
    },
}

fn entry_text(address: &str, names: &[String], comment: &Option<String>) -> Result<String, String> {
    let parsed: IpAddr = address
        .trim()
        .parse()
        .map_err(|_| format!("{address:?} is not an IPv4 or IPv6 address"))?;
    if names.is_empty() {
        return Err("an entry needs at least one host name".into());
    }
    for name in names {
        if !valid_hostname(name) {
            return Err(format!("{name:?} is not a valid host name"));
        }
    }
    let mut text = format!("{parsed}\t{}", names.join(" "));
    if let Some(comment) = comment.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        if comment.contains('\n') {
            return Err("a comment cannot span lines".into());
        }
        text.push_str(&format!("\t# {comment}"));
    }
    Ok(text)
}

/// Apply `edit` and return the new file. Protected localhost entries cannot be replaced or
/// removed; every other line stays byte for byte.
pub fn apply(file: &HostsFile, edit: &HostsEdit) -> Result<HostsFile, String> {
    let mut next = file.clone();
    match edit {
        HostsEdit::Add {
            address,
            names,
            comment,
        } => {
            let text = entry_text(address, names, comment)?;
            next.lines.push(parse_line(&text));
            next.trailing_newline = true;
        }
        HostsEdit::Replace {
            line,
            address,
            names,
            comment,
        } => {
            let current = next
                .lines
                .get(*line)
                .ok_or_else(|| format!("line {} does not exist", line + 1))?;
            if current.is_protected() {
                return Err("the localhost entry is protected".into());
            }
            let text = entry_text(address, names, comment)?;
            next.lines[*line] = parse_line(&text);
        }
        HostsEdit::Remove { line } => {
            let current = next
                .lines
                .get(*line)
                .ok_or_else(|| format!("line {} does not exist", line + 1))?;
            if current.is_protected() {
                return Err("the localhost entry is protected".into());
            }
            next.lines.remove(*line);
        }
    }
    Ok(next)
}

/// Lines removed (`-`) and added (`+`) between two versions, for the review.
pub fn diff(before: &HostsFile, after: &HostsFile) -> Vec<String> {
    let old: Vec<&str> = before.lines.iter().map(HostsLine::raw).collect();
    let new: Vec<&str> = after.lines.iter().map(HostsLine::raw).collect();
    // Edits change at most a few lines; a longest-common-subsequence table is small enough.
    let (n, m) = (old.len(), new.len());
    let mut table = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if old[i] == new[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            i += 1;
            j += 1;
        } else if j < m && (i == n || table[i][j + 1] >= table[i + 1][j]) {
            out.push(format!("+ {}", new[j]));
            j += 1;
        } else {
            out.push(format!("- {}", old[i]));
            i += 1;
        }
    }
    out
}

/// Every check the helper repeats as root before it writes: the text parses, it still holds every
/// localhost entry the current file holds, and it is not absurdly large.
pub fn validate_replacement(current: &str, replacement: &str) -> Result<(), String> {
    if replacement.len() > 1024 * 1024 {
        return Err("the new hosts file is larger than 1 MiB".into());
    }
    if replacement.contains('\0') {
        return Err("the new hosts file contains a NUL byte".into());
    }
    let new = HostsFile::parse(replacement);
    for line in HostsFile::parse(current)
        .lines
        .iter()
        .filter(|l| l.is_protected())
    {
        if !new.lines.iter().any(|candidate| candidate == line) {
            return Err(format!(
                "the protected entry {:?} must stay unchanged",
                line.raw().trim()
            ));
        }
    }
    // A new entry naming localhost may only point at a loopback address: one placed before the
    // protected lines would otherwise redirect "localhost" for resolvers that take the first match.
    let existing = HostsFile::parse(current);
    for line in &new.lines {
        // A line TuxMaid cannot parse is still read by the system's resolver; a new one is never
        // written (an invalid name next to "localhost" would otherwise slip past the rule below).
        if let HostsLine::Invalid(raw) = line {
            if !existing.lines.contains(line) {
                return Err(format!(
                    "{:?} is not a valid hosts entry; nothing was written",
                    raw.trim()
                ));
            }
        }
        if let HostsLine::Entry { address, names, .. } = line {
            let names_localhost = names.iter().any(|n| {
                let n = n.to_ascii_lowercase();
                n == "localhost" || n.starts_with("localhost.") || n.ends_with(".localhost")
            });
            if names_localhost && !address.is_loopback() && !existing.lines.contains(line) {
                return Err(format!(
                    "{:?} would send localhost to an address that is not this computer",
                    line.raw().trim()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Standard host addresses\n127.0.0.1  localhost\n::1        localhost ip6-localhost ip6-loopback\nff02::1    ip6-allnodes\n\n# This host address\n127.0.1.1  workstation\n";

    #[test]
    fn parsing_and_rendering_keeps_every_byte() {
        let file = HostsFile::parse(SAMPLE);
        assert_eq!(file.render(), SAMPLE);
        assert!(file.lines[1].is_protected());
        assert!(file.lines[2].is_protected());
        assert!(!file.lines[6].is_protected());
        assert!(file.warnings().is_empty());
        let no_newline = "127.0.0.1 localhost";
        assert_eq!(HostsFile::parse(no_newline).render(), no_newline);
    }

    #[test]
    fn addresses_and_host_names_are_validated() {
        for good in ["localhost", "my-host.lan", "a1.b2", "x"] {
            assert!(valid_hostname(good), "{good}");
        }
        for bad in [
            "",
            "-bad",
            "bad-",
            "a..b",
            "has space",
            "under_score",
            &"a".repeat(64),
        ] {
            assert!(!valid_hostname(bad), "{bad}");
        }
        let file = HostsFile::parse(SAMPLE);
        for (address, names) in [
            ("999.1.1.1", vec!["ok"]),
            ("10.0.0.1", vec![]),
            ("10.0.0.1", vec!["bad name"]),
        ] {
            let edit = HostsEdit::Add {
                address: address.into(),
                names: names.into_iter().map(String::from).collect(),
                comment: None,
            };
            assert!(apply(&file, &edit).is_err(), "{address}");
        }
        assert!(matches!(
            parse_line("not-an-ip host"),
            HostsLine::Invalid(_)
        ));
    }

    #[test]
    fn edits_touch_only_their_line_and_localhost_is_protected() {
        let file = HostsFile::parse(SAMPLE);
        let added = apply(
            &file,
            &HostsEdit::Add {
                address: "fd00::5".into(),
                names: vec!["nas".into(), "nas.lan".into()],
                comment: Some("storage".into()),
            },
        )
        .unwrap();
        assert!(added.render().starts_with(SAMPLE));
        assert!(added
            .render()
            .ends_with("fd00::5\tnas nas.lan\t# storage\n"));
        assert_eq!(diff(&file, &added), ["+ fd00::5\tnas nas.lan\t# storage"]);

        let removed = apply(&added, &HostsEdit::Remove { line: 6 }).unwrap();
        assert_eq!(diff(&added, &removed), ["- 127.0.1.1  workstation"]);

        for line in [1, 2] {
            assert!(apply(&file, &HostsEdit::Remove { line }).is_err());
            assert!(apply(
                &file,
                &HostsEdit::Replace {
                    line,
                    address: "10.0.0.1".into(),
                    names: vec!["localhost".into()],
                    comment: None
                }
            )
            .is_err());
        }
    }

    #[test]
    fn conflicts_and_duplicates_are_reported() {
        let text = "10.0.0.1 nas\n10.0.0.2 nas\n10.0.0.3 web\n10.0.0.3 web\nfd00::1 nas\n";
        let warnings = HostsFile::parse(text).warnings();
        assert!(warnings.contains(&HostsWarning::Conflict {
            name: "nas".into(),
            lines: vec![0, 1]
        }));
        assert!(warnings.contains(&HostsWarning::Duplicate {
            name: "web".into(),
            lines: vec![2, 3]
        }));
        // IPv4 and IPv6 addresses for one name are normal, not a conflict.
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn a_replacement_must_keep_every_localhost_entry() {
        validate_replacement(SAMPLE, &format!("{SAMPLE}10.0.0.9 extra\n")).unwrap();
        let without = SAMPLE.replace("127.0.0.1  localhost\n", "");
        assert!(validate_replacement(SAMPLE, &without).is_err());
        assert!(validate_replacement(SAMPLE, "127.0.0.1 localhost\0").is_err());
        // Shadowing localhost ahead of the protected lines is refused; loopback aliases are fine.
        assert!(validate_replacement(SAMPLE, &format!("203.0.113.7 localhost\n{SAMPLE}")).is_err());
        assert!(
            validate_replacement(SAMPLE, &format!("{SAMPLE}203.0.113.7 LocalHost.lan\n")).is_err()
        );
        validate_replacement(SAMPLE, &format!("{SAMPLE}127.0.0.2 localhost.dev\n")).unwrap();
        // Review finding: one invalid name made the line Invalid and skipped the localhost rule.
        for bypass in [
            "10.6.6.6 localhost x_y\n",
            "10.6.6.6 LOCALHOST.\n",
            "fe80::1%eth0 localhost\n",
        ] {
            assert!(
                validate_replacement(SAMPLE, &format!("{bypass}{SAMPLE}")).is_err(),
                "{bypass:?}"
            );
        }
    }
}
