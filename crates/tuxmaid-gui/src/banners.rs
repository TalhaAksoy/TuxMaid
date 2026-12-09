//! Result banners. Each page keeps its own latest result until it is dismissed or a newer result
//! for the same page replaces it, so a warning is never lost because an operation on another page
//! finished. The store is small and bounded.

use crate::views::sidebar::NavTab;
use std::time::{Duration, Instant};

/// At most this many banners are kept (one per page at most, plus one that belongs to no page).
pub const MAX_BANNERS: usize = 6;

/// After the banners above a page change height, clicks on the page are held back this long: the
/// control under the pointer may just have moved.
pub const BANNER_SETTLE: Duration = Duration::from_millis(500);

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
    /// The user cancelled, or the authorization was not given.
    Cancelled,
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
        } else if lower.contains("refus") {
            BannerKind::Refused
        } else {
            BannerKind::Error
        }
    }

    /// The catalogue word that starts an error banner of this kind.
    pub fn error_prefix(self) -> &'static str {
        match self {
            BannerKind::Cancelled => "Cancelled",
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
}

impl Banners {
    /// Adds `banner`, replacing the earlier banner of the same page. When the store is full the
    /// oldest success goes first, then the oldest banner.
    pub fn push(&mut self, banner: Banner) {
        self.items.retain(|existing| existing.tab != banner.tab);
        self.items.push(banner);
        while self.items.len() > MAX_BANNERS {
            let index = self
                .items
                .iter()
                .position(|banner| !banner.kind.is_problem())
                .unwrap_or(0);
            self.items.remove(index);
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
    fn a_newer_result_on_the_same_page_replaces_the_older() {
        let mut banners = Banners::default();
        banners.push(banner(
            Some(NavTab::SmartClean),
            "partial",
            BannerKind::Partial,
        ));
        banners.push(banner(
            Some(NavTab::SmartClean),
            "done",
            BannerKind::Success,
        ));
        let shown = banners.for_tab(NavTab::SmartClean);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].1.message, "done");
    }

    #[test]
    fn the_store_stays_bounded_and_drops_successes_first() {
        let mut banners = Banners::default();
        banners.push(banner(Some(NavTab::Hosts), "warning", BannerKind::Failure));
        for tab in crate::views::sidebar::navigation_tabs() {
            if tab != NavTab::Hosts {
                banners.push(banner(Some(tab), "done", BannerKind::Success));
            }
        }
        assert!(banners.len() <= MAX_BANNERS);
        assert_eq!(banners.for_tab(NavTab::Hosts)[0].1.message, "warning");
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
