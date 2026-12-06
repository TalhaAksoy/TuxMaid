//! Disk space owned by other tools, read through their own interfaces: the Docker engine
//! (`docker system df`) and the systemd journal (`journalctl --disk-usage`). Read-only: TuxMaid
//! never prunes images or vacuums the journal; it shows the owning tool's command instead.

use std::time::Duration;

use crate::command::{run, CommandSpec};

/// One line of `docker system df`: images, containers, local volumes or build cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineUsage {
    pub kind: String,
    pub total_count: u64,
    pub active: u64,
    pub size_bytes: u64,
    pub reclaimable_bytes: u64,
}

/// A size as Docker prints it: decimal units (`1.612GB`, `512kB`, `0B`).
pub fn parse_docker_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f64 = number.parse().ok()?;
    let multiplier = match unit.trim() {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((value * multiplier).round() as u64)
}

/// Parse `docker system df --format '{{json .}}'` (one JSON object per line).
pub fn parse_docker_df(text: &str) -> Vec<EngineUsage> {
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| {
            let field = |key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or("");
            // "1.035GB (64%)" → the size before the percentage.
            let reclaimable = field("Reclaimable").split_whitespace().next().unwrap_or("");
            Some(EngineUsage {
                kind: field("Type").to_string(),
                total_count: field("TotalCount").parse().ok()?,
                active: field("Active").parse().unwrap_or(0),
                size_bytes: parse_docker_size(field("Size"))?,
                reclaimable_bytes: parse_docker_size(reclaimable).unwrap_or(0),
            })
        })
        .collect()
}

/// Docker's own disk-usage summary. Fails with the engine's message when the daemon is not
/// running or the user may not talk to it.
pub fn docker_disk_usage() -> Result<Vec<EngineUsage>, String> {
    let spec = CommandSpec::system("docker")
        .ok_or_else(|| "Docker is not installed".to_string())?
        .args(["system", "df", "--format", "{{json .}}"])
        .timeout(Duration::from_secs(30))
        .output_limit(1024 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if !output.success() {
        let message = output.stderr.trim();
        return Err(if message.is_empty() {
            "the Docker engine did not answer".to_string()
        } else {
            message.lines().last().unwrap_or(message).to_string()
        });
    }
    Ok(parse_docker_df(&output.stdout))
}

/// Remove Docker's unused build cache (`docker builder prune --force`); returns Docker's summary
/// line. Images, containers and volumes are not part of this command.
pub fn docker_prune_build_cache() -> Result<String, String> {
    let spec = CommandSpec::system("docker")
        .ok_or_else(|| "Docker is not installed".to_string())?
        .args(["builder", "prune", "--force"])
        .timeout(Duration::from_secs(600))
        .output_limit(1024 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if !output.success() {
        return Err(output.stderr.trim().to_string());
    }
    Ok(output
        .stdout
        .lines()
        // Older Docker prints "Total reclaimed space: …", newer "Total:\t…".
        .find(|line| line.contains("reclaimed") || line.starts_with("Total"))
        .unwrap_or("build cache removed")
        .trim()
        .to_string())
}

/// A size as journalctl prints it: binary units with a single-letter suffix (`48.4M`, `1.2G`).
pub fn parse_journal_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let (number, unit) = text.split_at(text.len().checked_sub(1)?);
    let multiplier = match unit {
        "B" => 1.0,
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        "T" => 1024.0_f64.powi(4),
        digit if digit.chars().all(|c| c.is_ascii_digit()) => {
            return text.parse().ok();
        }
        _ => return None,
    };
    Some((number.parse::<f64>().ok()? * multiplier).round() as u64)
}

/// Parse `journalctl --disk-usage`: "Archived and active journals take up 48.4M in the file
/// system."
pub fn parse_journal_disk_usage(text: &str) -> Option<u64> {
    let rest = text.split("take up ").nth(1)?;
    parse_journal_size(rest.split_whitespace().next()?)
}

/// Disk space of the journal files this user may read. A user outside the `systemd-journal`,
/// `adm` or `wheel` groups sees only their own journal, so the figure can be smaller than the
/// system total.
pub fn journal_disk_usage() -> Result<u64, String> {
    let spec = CommandSpec::system("journalctl")
        .ok_or_else(|| "journalctl is not installed".to_string())?
        .arg("--disk-usage")
        .timeout(Duration::from_secs(30))
        .output_limit(64 * 1024);
    let output = run(&spec).map_err(|error| error.to_string())?;
    if !output.success() {
        return Err(output.stderr.trim().to_string());
    }
    parse_journal_disk_usage(&output.stdout)
        .ok_or_else(|| format!("unexpected journalctl output: {}", output.stdout.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_docker_df_parses() {
        // Captured from Docker on the reference machine.
        let text = r#"{"Active":"1","Reclaimable":"1.035GB (64%)","Size":"1.612GB","TotalCount":"7","Type":"Images"}
{"Active":"1","Reclaimable":"0B (0%)","Size":"1.368GB","TotalCount":"1","Type":"Containers"}
{"Active":"0","Reclaimable":"0B","Size":"0B","TotalCount":"0","Type":"Local Volumes"}
{"Active":"0","Reclaimable":"0B","Size":"0B","TotalCount":"0","Type":"Build Cache"}
"#;
        let usage = parse_docker_df(text);
        assert_eq!(usage.len(), 4);
        assert_eq!(usage[0].kind, "Images");
        assert_eq!(usage[0].total_count, 7);
        assert_eq!(usage[0].size_bytes, 1_612_000_000);
        assert_eq!(usage[0].reclaimable_bytes, 1_035_000_000);
        assert_eq!(usage[3].kind, "Build Cache");
        assert_eq!(usage[3].size_bytes, 0);
    }

    #[test]
    #[ignore = "asks the host's Docker engine and journal; run with --ignored"]
    fn the_host_engine_and_journal_answer_through_the_command_runner() {
        let journal = journal_disk_usage().expect("journalctl answers");
        assert!(journal > 0);
        println!("journal: {journal} bytes");
        match docker_disk_usage() {
            Ok(usage) => {
                assert!(usage.iter().any(|u| u.kind == "Images"));
                println!("docker: {usage:?}");
            }
            Err(error) => println!("docker unavailable: {error}"),
        }
    }

    #[test]
    fn docker_and_journal_sizes_parse() {
        assert_eq!(parse_docker_size("512kB"), Some(512_000));
        assert_eq!(parse_docker_size("lots"), None);
        assert_eq!(
            parse_journal_disk_usage(
                "Archived and active journals take up 48.4M in the file system.\n"
            ),
            Some((48.4 * 1024.0 * 1024.0_f64).round() as u64)
        );
        assert_eq!(parse_journal_size("1.5G"), Some(1_610_612_736));
        assert_eq!(parse_journal_size("4096"), Some(4096));
        assert_eq!(
            parse_journal_disk_usage("No journal files were found."),
            None
        );
    }
}
