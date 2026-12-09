//! Result banners. A success replaces only an earlier success of its page; a warning (a failure,
//! a refusal, a cancellation, a partial result or an error) stays until the user dismisses it,
//! whatever finishes later. The store is bounded: past [`MAX_BANNERS`] the oldest success goes,
//! and only if there is none the oldest warning, which is then counted and said, never silently
//! dropped.

use crate::views::sidebar::NavTab;
use std::time::{Duration, Instant};

/// At most this many banners are kept.
pub const MAX_BANNERS: usize = 6;

/// After the banners above a page change height, clicks on the page are held back this long: the
/// control under the pointer may just have moved.
pub const BANNER_SETTLE: Duration = Duration::from_millis(500);

/// Phrases of the messages with which TuxMaid, or a package manager, refuses to go on: a target
/// that changed after its review, a path that is taken, a package that is needed.
const REFUSAL_MARKERS: &[&str] = &[
    "refus",
    "changed since",
    "changed after",
    "no longer",
    "already exists",
    "never removed",
    "nothing is offered",
    "nothing was",
    "dependency problems",
    "could not satisfy dependencies",
];

/// What a result means for the user; each kind has its own colour, icon and wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    /// Everything reviewed was done.
    Success,
    /// Everything reviewed was done; entries added after the review were kept.
    Partial,
    /// Some or all items failed or were skipped.
    Failure,
    /// TuxMaid refused to go on (a safety check, a changed target).
    Refused,
    /// The user cancelled.
    Cancelled,
    /// The authorization was not given: the password dialog was closed (some desktops report
    /// that like a denial), or the system's policy refused it.
    NotAuthorized,
    /// Any other error.
    Error,
}

impl BannerKind {
    /// Needs the user's attention: kept on the page that was open when it arrived.
    pub fn is_problem(self) -> bool {
        !matches!(self, BannerKind::Success)
    }

    /// The kind of an error message: cancelled authorizations and refusals are told apart from
    /// other errors.
    pub fn of_error(message: &str) -> Self {
        let lower = message.to_lowercase();
        if lower.contains("cancelled") || lower.contains("canceled") {
            BannerKind::Cancelled
        } else if lower.contains("not authorized") {
            BannerKind::NotAuthorized
        } else if REFUSAL_MARKERS.iter().any(|marker| lower.contains(marker)) {
            BannerKind::Refused
        } else {
            BannerKind::Error
        }
    }

    /// The catalogue word that starts an error banner of this kind.
    pub fn error_prefix(self) -> &'static str {
        match self {
            BannerKind::Cancelled => "Cancelled",
            BannerKind::NotAuthorized => "Not authorized",
            BannerKind::Refused => "Refused",
            _ => "Error",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Banner {
    /// The page it is shown on; `None` shows it on every page.
    pub tab: Option<NavTab>,
    pub message: String,
    pub kind: BannerKind,
}

#[derive(Default)]
pub struct Banners {
    items: Vec<Banner>,
    /// Warnings removed because the store was full; the interface says how many.
    evicted_warnings: usize,
}

impl Banners {
    /// Adds `banner`. A success replaces earlier successes of its page; a warning replaces only
    /// the same warning shown again on its page. When the store is full the oldest success goes
    /// first, then the oldest warning (counted in [`Self::evicted_warnings`]).
    pub fn push(&mut self, banner: Banner) {
        self.items.retain(|existing| {
            existing.tab != banner.tab
                || if banner.kind.is_problem() {
                    existing.message != banner.message
                } else {
                    existing.kind.is_problem()
                }
        });
        self.items.push(banner);
        while self.items.len() > MAX_BANNERS {
            match self
                .items
                .iter()
                .position(|banner| !banner.kind.is_problem())
            {
                Some(index) => {
                    self.items.remove(index);
                }
                None => {
                    self.items.remove(0);
                    self.evicted_warnings += 1;
                }
            }
        }
    }

    /// The banners shown on `tab`, oldest first, with their index for [`Self::dismiss`].
    pub fn for_tab(&self, tab: NavTab) -> Vec<(usize, Banner)> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, banner)| banner.tab.is_none_or(|own| own == tab))
            .map(|(index, banner)| (index, banner.clone()))
            .collect()
    }

    pub fn dismiss(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
        }
    }

    /// How many warnings had to be removed because too many were waiting.
    pub fn evicted_warnings(&self) -> usize {
        self.evicted_warnings
    }

    pub fn clear_evicted(&mut self) {
        self.evicted_warnings = 0;
    }

    /// The most recent banner, wherever it is shown.
    pub fn latest(&self) -> Option<&Banner> {
        self.items.last()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Holds clicks back for [`BANNER_SETTLE`] after the banners above the page changed height while
/// the same page stayed open.
#[derive(Default)]
pub struct BannerSettle {
    last: Option<(NavTab, f32)>,
    until: Option<Instant>,
}

impl BannerSettle {
    /// Records this frame's banner height on `tab`; true while clicks on the page are held back.
    pub fn update(&mut self, tab: NavTab, height: f32, now: Instant) -> bool {
        if let Some((last_tab, last_height)) = self.last {
            if last_tab != tab {
                // The user opened another page; its controls did not move under the pointer.
                self.until = None;
            } else if (last_height - height).abs() > 0.5 {
                self.until = Some(now + BANNER_SETTLE);
            }
        }
        self.last = Some((tab, height));
        self.until.is_some_and(|until| now < until)
    }

    /// How long clicks are still held back.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.until
            .and_then(|until| until.checked_duration_since(now))
            .filter(|left| !left.is_zero())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn banner(tab: Option<NavTab>, message: &str, kind: BannerKind) -> Banner {
        Banner {
            tab,
            message: message.into(),
            kind,
        }
    }

    #[test]
    fn a_warning_survives_a_result_on_another_page() {
        let mut banners = Banners::default();
        banners.push(banner(Some(NavTab::Hosts), "denied", BannerKind::Cancelled));
        banners.push(banner(
            Some(NavTab::SmartClean),
            "done",
            BannerKind::Success,
        ));
        assert_eq!(banners.for_tab(NavTab::Hosts).len(), 1);
        assert_eq!(banners.for_tab(NavTab::SmartClean).len(), 1);
        assert!(banners.for_tab(NavTab::Dashboard).is_empty());
    }

    #[test]
    fn a_success_replaces_only_an_earlier_success_of_its_page() {
        let mut banners = Banners::default();
        banners.push(banner(
            Some(NavTab::SmartClean),
            "first",
            BannerKind::Success,
        ));
        banners.push(banner(
            Some(NavTab::SmartClean),
            "second",
            BannerKind::Success,
        ));
        let shown = banners.for_tab(NavTab::SmartClean);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].1.message, "second");
    }

    #[test]
    fn a_warning_stays_when_a_later_result_on_its_page_arrives() {
        let mut banners = Banners::default();
        banners.push(banner(
            Some(NavTab::SmartClean),
            "partial",
            BannerKind::Partial,
        ));
        // A clean cleanup on the same page, then an error from a background job there.
        banners.push(banner(
            Some(NavTab::SmartClean),
            "done",
            BannerKind::Success,
        ));
        banners.push(banner(
            Some(NavTab::SmartClean),
            "scan failed",
            BannerKind::Error,
        ));
        let shown: Vec<_> = banners
            .for_tab(NavTab::SmartClean)
            .into_iter()
            .map(|(_, banner)| banner.message)
            .collect();
        assert_eq!(shown, ["partial", "done", "scan failed"]);
        // The same warning again is not shown twice.
        banners.push(banner(
            Some(NavTab::SmartClean),
            "scan failed",
            BannerKind::Error,
        ));
        assert_eq!(banners.for_tab(NavTab::SmartClean).len(), 3);
    }

    #[test]
    fn the_store_stays_bounded_and_counts_every_warning_it_drops() {
        let mut banners = Banners::default();
        banners.push(banner(Some(NavTab::Hosts), "warning", BannerKind::Failure));
        for tab in crate::views::sidebar::navigation_tabs() {
            if tab != NavTab::Hosts {
                banners.push(banner(Some(tab), "done", BannerKind::Success));
            }
        }
        assert!(banners.len() <= MAX_BANNERS);
        assert_eq!(banners.for_tab(NavTab::Hosts)[0].1.message, "warning");
        assert_eq!(banners.evicted_warnings(), 0);

        for index in 0..MAX_BANNERS + 2 {
            banners.push(banner(
                Some(NavTab::Hosts),
                &format!("warning {index}"),
                BannerKind::Failure,
            ));
        }
        assert_eq!(banners.len(), MAX_BANNERS);
        assert_eq!(
            banners.evicted_warnings(),
            3,
            "every warning that did not fit is counted"
        );
    }

    #[test]
    fn errors_tell_cancellation_and_refusal_apart() {
        assert_eq!(
            BannerKind::of_error(
                "authorization was cancelled or the password was not accepted; nothing was changed"
            ),
            BannerKind::Cancelled
        );
        assert_eq!(
            BannerKind::of_error("refusing to follow a symlinked ancestor"),
            BannerKind::Refused
        );
        // The refusals the acceptance checklist exercises, as TuxMaid words them.
        for refusal in [
            "Original path already exists: /home/u/a.txt",
            "the file changed since it was reviewed; nothing was written",
            "the packages changed since they were reviewed; nothing was removed",
            "linux is needed by the running system and is never removed by TuxMaid",
            "the package manager would remove a, b instead of exactly a; nothing is offered",
            "dpkg: dependency problems prevent removal of tuxmaid-vm-leaf:",
            "failed to prepare transaction (could not satisfy dependencies)",
            "The item in Trash is no longer the one TuxMaid moved there: /x",
            "item no longer matches what its scan would offer; rescan and review again",
        ] {
            assert_eq!(
                BannerKind::of_error(refusal),
                BannerKind::Refused,
                "{refusal}"
            );
        }
        assert_eq!(
            BannerKind::of_error(tuxmaid_core::privileged::describe_pkexec_status(127)),
            BannerKind::NotAuthorized
        );
        assert_eq!(
            BannerKind::of_error(tuxmaid_core::privileged::describe_pkexec_status(126)),
            BannerKind::Cancelled
        );
        assert_eq!(BannerKind::of_error("disk full"), BannerKind::Error);
    }

    #[test]
    fn clicks_wait_after_the_banners_change_height_on_the_same_page() {
        let mut settle = BannerSettle::default();
        let start = Instant::now();
        assert!(!settle.update(NavTab::SmartClean, 0.0, start));
        assert!(settle.update(NavTab::SmartClean, 40.0, start));
        assert!(settle.update(NavTab::SmartClean, 40.0, start + BANNER_SETTLE / 2));
        assert!(!settle.update(NavTab::SmartClean, 40.0, start + BANNER_SETTLE));
        // Opening another page is the user's own click: nothing is held back there, also right
        // after a banner appeared on the page before.
        assert!(settle.update(NavTab::SmartClean, 0.0, start + BANNER_SETTLE * 2));
        assert!(!settle.update(NavTab::Hosts, 0.0, start + BANNER_SETTLE * 2));
    }
}
