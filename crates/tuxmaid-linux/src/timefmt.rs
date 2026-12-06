//! Timestamp formatting through the C library (`gmtime_r`/`localtime_r`), which is thread-safe
//! and needs no date-time dependency.

use std::time::{SystemTime, UNIX_EPOCH};

fn seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

fn broken_down(time: SystemTime, local: bool) -> Option<libc::tm> {
    let t: libc::time_t = seconds(time) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the duration of the call; the *_r variants write only
    // to the caller's struct.
    let result = unsafe {
        if local {
            libc::localtime_r(&t, &mut tm)
        } else {
            libc::gmtime_r(&t, &mut tm)
        }
    };
    (!result.is_null()).then_some(tm)
}

fn ymd_hms(tm: &libc::tm) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// RFC 3339 in UTC, e.g. `2026-12-06T10:00:00+00:00`.
pub fn rfc3339_utc(time: SystemTime) -> String {
    broken_down(time, false)
        .map(|tm| format!("{}+00:00", ymd_hms(&tm)))
        .unwrap_or_else(|| "1970-01-01T00:00:00+00:00".into())
}

pub fn now_rfc3339_utc() -> String {
    rfc3339_utc(SystemTime::now())
}

/// Local wall-clock time `YYYY-MM-DDThh:mm:ss` without a zone, as the freedesktop Trash
/// specification requires for `DeletionDate`.
pub fn local_naive(time: SystemTime) -> String {
    broken_down(time, true)
        .map(|tm| ymd_hms(&tm))
        .unwrap_or_else(|| "1970-01-01T00:00:00".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn utc_formatting_matches_known_instants() {
        assert_eq!(rfc3339_utc(UNIX_EPOCH), "1970-01-01T00:00:00+00:00");
        let t = UNIX_EPOCH + Duration::from_secs(1_796_555_271);
        assert_eq!(rfc3339_utc(t), "2026-12-06T11:07:51+00:00");
        let leap_day = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(rfc3339_utc(leap_day), "2000-02-29T00:00:00+00:00");
    }

    #[test]
    fn local_time_has_the_trash_specification_shape() {
        let text = local_naive(SystemTime::now());
        assert_eq!(text.len(), 19);
        assert_eq!(&text[4..5], "-");
        assert_eq!(&text[10..11], "T");
        assert!(!text.contains('+'));
    }
}
