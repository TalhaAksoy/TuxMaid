//! End-to-end GUI workflows driven through the real application frame.
//!
//! The test renders `TuxMaidGuiApp::run_frame` headlessly, finds buttons by the text they paint,
//! and clicks them with pointer events — the same path a user's mouse takes, including the review
//! modal's arming delay and opt-in checkbox. Each workflow runs in an isolated child process whose
//! `HOME` and XDG directories point at a disposable fixture; `scripts/test-isolated.sh` additionally
//! runs it in a bubblewrap sandbox where the real home is not mounted at all.

#[path = "../../tuxmaid-core/tests/support/isolated_home.rs"]
mod isolated_home;

use eframe::egui::{self, epaint, Event, Pos2, Rect};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use tuxmaid_gui::views::sidebar::NavTab;
use tuxmaid_gui::TuxMaidGuiApp;

struct Driver {
    ctx: egui::Context,
    app: TuxMaidGuiApp,
    last: Option<egui::FullOutput>,
    size: egui::Vec2,
}

fn flatten<'a>(shape: &'a epaint::Shape, out: &mut Vec<&'a epaint::Shape>) {
    match shape {
        epaint::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
        other => out.push(other),
    }
}

fn texts(output: &egui::FullOutput) -> Vec<(String, Rect)> {
    let mut shapes = Vec::new();
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    shapes
        .into_iter()
        .filter_map(|shape| match shape {
            epaint::Shape::Text(text) => Some((
                text.galley.text().to_string(),
                text.galley.rect.translate(text.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect()
}

impl Driver {
    fn new(tab: NavTab) -> Self {
        let mut app = TuxMaidGuiApp::new();
        app.current_tab = tab;
        app.language = tuxmaid_core::i18n::Language::English;
        Self {
            ctx: egui::Context::default(),
            app,
            last: None,
            // Tall enough that every sidebar entry is on screen; the workflows, not the sidebar's
            // scrolling, are under test here.
            size: egui::vec2(1180.0, 1000.0),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = {
            let mut frame_output = self.ctx.run_ui(input, |root| app.run_frame(root));
            // Headless frames upload no textures; their deltas are dropped on purpose.
            frame_output.textures_delta.clear();
            frame_output
        };
        self.last = Some(output);
    }

    fn find(&self, label: &str) -> Option<Rect> {
        texts(self.last.as_ref()?)
            .into_iter()
            .find(|(text, _)| text == label)
            .map(|(_, rect)| rect)
    }

    fn click_at(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(Vec::new());
    }

    /// Click the painted text `label` (a button's caption).
    fn click(&mut self, label: &str) {
        self.frame(Vec::new());
        let rect = self
            .find(label)
            .unwrap_or_else(|| panic!("no painted text {label:?} on screen"));
        self.click_at(rect.center());
    }

    /// Click the checkbox drawn just left of the painted text `label`.
    fn click_checkbox_before(&mut self, label: &str) {
        self.frame(Vec::new());
        let rect = self
            .find(label)
            .unwrap_or_else(|| panic!("no painted text {label:?} on screen"));
        self.click_at(Pos2::new(rect.left() - 14.0, rect.top() + 8.0));
    }

    fn press_escape(&mut self) {
        self.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(Vec::new());
    }

    fn wait_until(&mut self, what: &str, done: impl Fn(&TuxMaidGuiApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            self.frame(Vec::new());
            if done(&self.app) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for a review that is prepared on a worker (Smart Clean, Developer Storage, Browser
    /// Privacy record the selected folders before the review opens).
    fn wait_for_review(&mut self) {
        self.wait_until("the review to be prepared", |app| {
            app.preparing_review.is_none()
        });
        self.frame(Vec::new());
    }

    /// Wait past the review modal's arming delay, then click "Authorize & Execute".
    fn authorize(&mut self) {
        self.authorize_label("Authorize & Execute");
    }

    /// [`Self::authorize`] with the button's caption in the window's language.
    fn authorize_label(&mut self, caption: &str) {
        std::thread::sleep(
            tuxmaid_gui::modals::review_modal::CONFIRM_ARM_DELAY + Duration::from_millis(100),
        );
        self.click(caption);
        self.wait_until("the operation to finish", |app| {
            app.review_modal.staged.is_none() && !app.review_modal.is_executing
        });
    }
}

/// Every file below `root` with its bytes, for exact before/after comparisons.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    out
}

fn make_old(path: &Path, days: u64) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
        .unwrap();
}

#[test]
fn smart_clean_scan_review_cancel_then_execute_changes_only_the_reviewed_cache() {
    const TEST_NAME: &str =
        "smart_clean_scan_review_cancel_then_execute_changes_only_the_reviewed_cache";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    let cache = home.join(".cache/fixture-app");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("blob.bin"), vec![3u8; 64 * 1024]).unwrap();
    // A second safe cache the user leaves unselected: no later scan may select it by itself.
    let other = home.join(".cache/other-app");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("blob.bin"), vec![4u8; 32 * 1024]).unwrap();
    fs::create_dir_all(home.join("Documents")).unwrap();
    fs::write(home.join("Documents/keep.txt"), b"personal").unwrap();
    for dir in [".local/share", ".local/state", ".config"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }

    // 1. Scan (Smart Clean scans when its tab is first shown).
    let mut driver = Driver::new(NavTab::SmartClean);
    driver.wait_until("the Smart Clean scan", |app| {
        app.smart_clean_state.has_scanned && !app.smart_clean_state.is_scanning
    });
    let items = driver.app.smart_clean_state.items.clone();
    assert!(
        items.iter().all(|i| i
            .path
            .as_ref()
            .is_none_or(|p| p.starts_with(&home) || p.starts_with("/var/crash"))),
        "the scan must stay inside the disposable home: {items:#?}"
    );
    // 2. Select: Safe items are pre-selected; the fixture cache is one of them.
    let fixture = items
        .iter()
        .find(|i| i.path.as_deref() == Some(cache.as_path()))
        .expect("the fixture cache is a candidate");
    assert!(driver
        .app
        .smart_clean_state
        .selected_ids
        .contains(&fixture.id));
    let other_id = items
        .iter()
        .find(|i| i.path.as_deref() == Some(other.as_path()))
        .expect("the second cache is a candidate")
        .id
        .clone();
    // What unticking its checkbox does (the row is inside a collapsed category here).
    driver.app.smart_clean_state.selected_ids.remove(&other_id);
    let unselected = |app: &TuxMaidGuiApp| {
        app.smart_clean_state
            .items
            .iter()
            .filter(|i| i.path.as_deref() == Some(other.as_path()))
            .all(|i| !app.smart_clean_state.selected_ids.contains(&i.id))
    };
    assert!(
        unselected(&driver.app),
        "the user unselected the second cache"
    );

    let before = snapshot(&home);

    // 3. Review, 4. cancel, 5. nothing changed.
    driver.click("Review selected");
    driver.wait_for_review();
    assert!(
        driver.app.review_modal.staged.is_some(),
        "the review opened"
    );
    driver.press_escape();
    assert!(
        driver.app.review_modal.staged.is_none(),
        "Escape cancels the review"
    );
    assert_eq!(
        snapshot(&home),
        before,
        "cancelling a review changes nothing"
    );
    driver.frame(Vec::new());
    assert!(
        driver
            .find("Last cleanup: Review cancelled. Nothing was deleted.")
            .is_some(),
        "the page says the review was cancelled"
    );

    // 6. Scan again.
    driver.click("Scan again");
    driver.wait_until("the second scan", |app| {
        app.smart_clean_state.has_scanned && !app.smart_clean_state.is_scanning
    });

    assert!(
        unselected(&driver.app),
        "scanning again keeps the user's selection"
    );

    // 7. Review and authorize, 8. execute.
    driver.click("Review selected");
    driver.wait_for_review();
    assert!(driver.app.review_modal.staged.is_some());
    driver.authorize();

    // 9. The reviewed cache is gone; personal files are untouched.
    assert!(!cache.exists(), "the reviewed cache was removed");
    // The page rescans after the cleanup: it reports the cleanup's own result, never "Nothing
    // deleted", and selects nothing by itself (it selected everything again).
    driver.wait_until("the rescan after the cleanup", |app| {
        !app.smart_clean_state.is_scanning
    });
    driver.frame(Vec::new());
    assert!(
        driver.find("Nothing deleted").is_none(),
        "a deletion is never reported as nothing deleted"
    );
    let shown = texts(driver.last.as_ref().unwrap());
    assert!(
        shown.iter().any(
            |(text, _)| text.starts_with("Last cleanup: Operation completed")
                && text.contains("reclaimed")
        ),
        "the page shows the cleanup's result: {:?}",
        shown.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    assert!(
        driver.app.smart_clean_state.selected_ids.is_empty(),
        "a rescan after a cleanup selects nothing by itself"
    );
    assert!(other.exists(), "the unselected cache was kept");
    assert_eq!(
        fs::read(home.join("Documents/keep.txt")).unwrap(),
        b"personal"
    );
    let history = tuxmaid_core::reporting::AuditLogger::default().read_history(50);
    assert!(
        history
            .iter()
            .any(|r| r.path.as_deref() == cache.to_str() && r.status == "success"),
        "the deletion is audited"
    );

    // 10. History counts the cleanup once, with the space it reclaimed (it showed none: only the
    // engine's own summary was written, and History does not count that one).
    let (operations, reclaimed) = tuxmaid_core::reporting::history_totals(&history);
    assert_eq!(operations, 1, "one cleanup is one operation");
    assert!(
        reclaimed >= 64 * 1024,
        "the cleanup reclaimed its bytes: {reclaimed}"
    );
    driver.click("History & Recovery");
    driver.wait_until("history", |app| !app.history_state.is_loading);
    driver.frame(Vec::new());
    assert!(
        driver.find("0 B reclaimed").is_none(),
        "History reports the reclaimed space"
    );
}

/// S6 and U6 through the real window: in Turkish, at the minimum window size, a file added to a
/// reviewed cache while its review is open is kept, the result reads "partially completed" with
/// the explanation and the original message as a technical detail, the banner's text stays inside
/// the window, and History shows the item as partially completed.
#[test]
fn a_partial_cleanup_is_reported_in_turkish_at_the_minimum_window() {
    const TEST_NAME: &str = "a_partial_cleanup_is_reported_in_turkish_at_the_minimum_window";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::i18n::{translate, Language};
    let home = isolated_home::home();
    let cache = home.join(".cache/fixture-app");
    fs::create_dir_all(cache.join("part")).unwrap();
    fs::write(cache.join("part/blob.bin"), vec![3u8; 64 * 1024]).unwrap();
    for dir in [".local/share", ".local/state", ".config"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }

    let mut driver = Driver::new(NavTab::SmartClean);
    driver.app.language = Language::Turkish;
    driver.size = egui::vec2(960.0, 640.0);
    driver.wait_until("the Smart Clean scan", |app| {
        app.smart_clean_state.has_scanned && !app.smart_clean_state.is_scanning
    });
    driver.click(translate("Review selected", Language::Turkish));
    driver.wait_for_review();
    assert!(
        driver.app.review_modal.staged.is_some(),
        "the review opened"
    );
    // Another program writes into the cache while the review is open.
    fs::write(cache.join("part/late.bin"), b"late").unwrap();
    std::thread::sleep(
        tuxmaid_gui::modals::review_modal::CONFIRM_ARM_DELAY + Duration::from_millis(100),
    );
    driver.click(translate("Authorize & Execute", Language::Turkish));
    driver.wait_until("the operation to finish", |app| {
        app.review_modal.staged.is_none() && !app.review_modal.is_executing
    });

    assert_eq!(fs::read(cache.join("part/late.bin")).unwrap(), b"late");
    assert!(!cache.join("part/blob.bin").exists());
    let (message, is_error) = driver.app.status().expect("a result banner");
    assert!(is_error, "a partial result is not shown as a plain success");
    assert!(
        message.starts_with(
            translate("Operation partially completed.", Language::Turkish).trim_end_matches('.')
        ),
        "{message}"
    );
    assert!(
        message.contains(translate("Technical details", Language::Turkish)),
        "{message}"
    );
    assert!(
        message.contains("partially completed:"),
        "the original message is kept"
    );

    driver.frame(Vec::new());
    let window = Rect::from_min_size(Pos2::ZERO, driver.size);
    let painted = texts(driver.last.as_ref().unwrap());
    let banner: Vec<&(String, Rect)> = painted
        .iter()
        .filter(|(text, _)| text.contains(translate("Technical details", Language::Turkish)))
        .collect();
    assert!(!banner.is_empty(), "the banner is painted");
    for (text, rect) in banner {
        assert!(
            rect.left() >= window.left() && rect.right() <= window.right() + 0.5,
            "banner text runs out of the window: {rect:?} {text}"
        );
    }
    let dismiss = driver
        .find(translate("Dismiss", Language::Turkish))
        .expect("the dismiss button");
    assert!(
        window.contains(dismiss.center()),
        "dismiss is reachable: {dismiss:?}"
    );

    let history = tuxmaid_core::reporting::AuditLogger::default().read_history(50);
    assert!(
        history
            .iter()
            .any(|r| r.path.as_deref() == cache.to_str() && r.status == "partial"),
        "the item is audited as partial"
    );
}

#[test]
fn downloads_trash_and_history_restore_round_trip_through_the_gui() {
    const TEST_NAME: &str = "downloads_trash_and_history_restore_round_trip_through_the_gui";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    let home = isolated_home::home();
    for dir in [
        "Downloads",
        ".local/share",
        ".local/state",
        ".config",
        ".cache",
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    let installer = home.join("Downloads/old-tool.deb");
    let content: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&installer, &content).unwrap();
    make_old(&installer, 60);

    let mut driver = Driver::new(NavTab::SmartDownloads);
    driver.click("Scan Downloads");
    driver.wait_until("the downloads scan", |app| {
        app.downloads_state.report.is_some() && !app.downloads_state.is_scanning
    });
    driver.click("Select Safe Cleanable");
    assert!(
        driver
            .app
            .downloads_state
            .selected_paths
            .contains(installer.to_str().unwrap()),
        "the old installer is selected"
    );
    driver.click("Move to Trash");
    assert!(
        driver.app.review_modal.staged.is_some(),
        "the review opened"
    );
    // Moving personal files needs the explicit opt-in.
    driver.click_checkbox_before(tuxmaid_core::review::OPT_IN_USER_FILES_TO_TRASH);
    assert!(
        driver.app.review_modal.allow_extra_opt_in,
        "the opt-in was ticked"
    );
    driver.authorize();

    assert!(!installer.exists(), "the installer left Downloads");
    let trash_files = home.join(".local/share/Trash/files");
    let trashed = trash_files.join("old-tool.deb");
    assert_eq!(
        fs::read(&trashed).unwrap(),
        content,
        "the Trash holds the exact bytes"
    );
    assert!(home
        .join(".local/share/Trash/info/old-tool.deb.trashinfo")
        .exists());

    // 10. Restore from History.
    driver.click("History & Recovery");
    driver.wait_until("history", |app| {
        !app.history_state.is_loading && !app.history_state.restorable.is_empty()
    });
    // History opens on its operations; the restore view is the button beside it.
    driver.click("Restore from Trash (1)");
    assert!(driver.app.history_state.show_only_restorable);
    driver.click("Restore");
    assert!(
        driver.app.review_modal.staged.is_some(),
        "the restore review opened"
    );
    driver.authorize();

    // 11. The recovered content is identical and the Trash entry is gone.
    assert_eq!(
        fs::read(&installer).unwrap(),
        content,
        "restored byte for byte"
    );
    assert!(!trashed.exists());
    assert!(!home
        .join(".local/share/Trash/info/old-tool.deb.trashinfo")
        .exists());

    // 12. History names the restored move "Restored" and counts two operations (the move and the
    // restore), not one per audit record (it showed 4 before).
    driver.click("Refresh");
    driver.wait_until("history after the restore", |app| {
        !app.history_state.is_loading && !app.history_state.restorable.is_empty()
    });
    assert!(driver.app.history_state.restorable[0].restored);
    driver.frame(Vec::new());
    assert!(
        driver.find("Restored").is_some(),
        "the restore view says Restored"
    );
    assert!(driver.find("No longer in Trash").is_none());
    driver.click("Operations");
    driver.frame(Vec::new());
    assert!(driver.find("2").is_some(), "two operations are counted");
    assert!(driver.find("3").is_none() && driver.find("4").is_none());
}

/// A small or scaled screen: at the minimum window, in Turkish, the sidebar shows icons only, the
/// review of many folders scrolls inside its dialog while the title, the Enter warning and both
/// Cancel and Authorize stay inside the window, and Authorize still works there.
#[test]
fn the_review_dialog_fits_the_minimum_window_in_turkish() {
    const TEST_NAME: &str = "the_review_dialog_fits_the_minimum_window_in_turkish";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::i18n::{translate, Language};
    let tr = |key| translate(key, Language::Turkish);
    let home = isolated_home::home();
    let caches: Vec<PathBuf> = (0..10)
        .map(|n| home.join(format!(".cache/fixture-app-{n}")))
        .collect();
    for cache in &caches {
        fs::create_dir_all(cache.join("part")).unwrap();
        fs::write(cache.join("part/blob.bin"), vec![5u8; 32 * 1024]).unwrap();
    }
    for dir in [".local/share", ".local/state", ".config"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }

    let mut driver = Driver::new(NavTab::SmartClean);
    driver.app.language = Language::Turkish;
    driver.wait_until("the Smart Clean scan", |app| {
        app.smart_clean_state.has_scanned && !app.smart_clean_state.is_scanning
    });
    let dashboard = NavTab::Dashboard.title(Language::Turkish);
    assert!(
        driver.find(dashboard).is_some(),
        "a wide window names the modules"
    );

    driver.click(tr("Review selected"));
    driver.wait_for_review();
    let staged_targets = driver
        .app
        .review_modal
        .staged
        .as_ref()
        .expect("the review opened")
        .plan()
        .items
        .len();
    assert!(staged_targets >= caches.len(), "{staged_targets} targets");

    driver.size = tuxmaid_gui::layout::MIN_WINDOW;
    for _ in 0..3 {
        driver.frame(Vec::new());
    }
    let window = Rect::from_min_size(Pos2::ZERO, driver.size);
    assert!(
        driver.find(dashboard).is_none(),
        "the narrow window's sidebar shows icons only"
    );
    for label in [tr("Safety Review"), tr("Cancel"), tr("Authorize & Execute")] {
        let rect = driver
            .find(label)
            .unwrap_or_else(|| panic!("{label:?} is painted"));
        assert!(
            window.contains_rect(rect),
            "{label:?} leaves the {window:?} window: {rect:?}"
        );
    }
    let warning = tuxmaid_gui::modals::review_modal::enter_warning(Language::Turkish);
    // The warning names the button by its own caption (they used to disagree in Turkish).
    assert!(warning.contains(tr("Authorize & Execute")), "{warning}");
    let painted = texts(driver.last.as_ref().unwrap());
    let warning_rects: Vec<Rect> = painted
        .iter()
        .filter(|(text, _)| text.as_str() == warning)
        .map(|(_, rect)| *rect)
        .collect();
    assert!(!warning_rects.is_empty(), "the Enter warning is painted");
    for rect in warning_rects {
        assert!(
            window.contains_rect(rect),
            "the Enter warning leaves the window: {rect:?}"
        );
    }

    std::thread::sleep(
        tuxmaid_gui::modals::review_modal::CONFIRM_ARM_DELAY + Duration::from_millis(100),
    );
    driver.click(tr("Authorize & Execute"));
    driver.wait_until("the operation to finish", |app| {
        app.review_modal.staged.is_none() && !app.review_modal.is_executing
    });
    for cache in &caches {
        assert!(!cache.exists(), "{} was removed", cache.display());
    }
}

/// The tallest review dialog (an opt-in box above the buttons) at the minimum window, in Turkish:
/// the opt-in, the Enter warning, Cancel and Authorize all stay inside the window, and the opt-in
/// can be ticked and the move authorized there.
#[test]
fn an_opt_in_review_fits_the_minimum_window_in_turkish() {
    const TEST_NAME: &str = "an_opt_in_review_fits_the_minimum_window_in_turkish";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::i18n::{translate, Language};
    let tr = |key| translate(key, Language::Turkish);
    let home = isolated_home::home();
    for dir in [
        "Downloads",
        ".local/share",
        ".local/state",
        ".config",
        ".cache",
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    let installers: Vec<PathBuf> = (0..6)
        .map(|n| home.join(format!("Downloads/old-tool-{n}.deb")))
        .collect();
    for installer in &installers {
        fs::write(installer, vec![1u8; 20_000]).unwrap();
        make_old(installer, 60);
    }

    let mut driver = Driver::new(NavTab::SmartDownloads);
    driver.app.language = Language::Turkish;
    driver.click(tr("Scan Downloads"));
    driver.wait_until("the downloads scan", |app| {
        app.downloads_state.report.is_some() && !app.downloads_state.is_scanning
    });
    driver.click(tr("Select Safe Cleanable"));
    assert_eq!(
        driver.app.downloads_state.selected_paths.len(),
        installers.len()
    );
    driver.click(tr("Move to Trash"));
    assert!(
        driver.app.review_modal.staged.is_some(),
        "the review opened"
    );

    driver.size = tuxmaid_gui::layout::MIN_WINDOW;
    for _ in 0..3 {
        driver.frame(Vec::new());
    }
    let window = Rect::from_min_size(Pos2::ZERO, driver.size);
    let opt_in = tr(tuxmaid_core::review::OPT_IN_USER_FILES_TO_TRASH);
    for label in [
        tr("Safety Review"),
        opt_in,
        tr("Cancel"),
        tr("Authorize & Execute"),
    ] {
        let rect = driver
            .find(label)
            .unwrap_or_else(|| panic!("{label:?} is painted"));
        assert!(
            window.contains_rect(rect),
            "{label:?} leaves the {window:?} window: {rect:?}"
        );
    }
    driver.click_checkbox_before(opt_in);
    assert!(
        driver.app.review_modal.allow_extra_opt_in,
        "the opt-in was ticked"
    );
    driver.authorize_label(tr("Authorize & Execute"));
    for installer in &installers {
        assert!(
            !installer.exists(),
            "{} left Downloads",
            installer.display()
        );
    }
}

/// A narrow scaled screen (1280×720 at 200 %, a maximised 640-point window): every module's page
/// keeps its header action inside the window instead of pushing it off to the right, so the page
/// needs no sideways scrolling to reach it.
#[test]
fn page_actions_stay_inside_a_narrow_window() {
    const TEST_NAME: &str = "page_actions_stay_inside_a_narrow_window";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::i18n::{translate, Language};
    let home = isolated_home::home();
    for dir in [
        ".local/share",
        ".local/state",
        ".config",
        ".cache",
        "Downloads",
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    for (tab, action) in [
        (NavTab::SmartClean, "Scan again"),
        (NavTab::Dashboard, "Open System Monitor"),
        (NavTab::LargeFiles, "Scan Large Files"),
        (NavTab::SmartDownloads, "Scan Downloads"),
    ] {
        let mut driver = Driver::new(tab);
        driver.app.language = Language::Turkish;
        driver.size = egui::vec2(640.0, 314.0);
        if tab == NavTab::SmartClean {
            // Its scan starts on opening; the action reads "Scan again" once it finished.
            driver.wait_until("the Smart Clean scan", |app| {
                app.smart_clean_state.has_scanned && !app.smart_clean_state.is_scanning
            });
        }
        for _ in 0..4 {
            driver.frame(Vec::new());
        }
        let window = Rect::from_min_size(Pos2::ZERO, driver.size);
        let label = translate(action, Language::Turkish);
        let rect = driver
            .find(label)
            .unwrap_or_else(|| panic!("{tab:?}: {label:?} is painted"));
        assert!(
            rect.right() <= window.right() && rect.left() >= window.left(),
            "{tab:?}: {label:?} leaves the {window:?} window: {rect:?}"
        );
    }
}

/// A narrow scaled screen, every module: in a 640×600 window (the compact sidebar, the narrowest
/// page layout), with synthetic data in the home and the scans that need no input run, no text is
/// painted beyond the window's right edge. A control pushed off the side (as the process table's
/// Stop buttons were) fails this.
#[test]
fn no_module_paints_beyond_a_narrow_window() {
    const TEST_NAME: &str = "no_module_paints_beyond_a_narrow_window";
    if !isolated_home::run_in_child(TEST_NAME) {
        return;
    }
    use tuxmaid_core::i18n::{translate, Language};
    let home = isolated_home::home();
    for dir in [
        ".local/share",
        ".local/state",
        ".config",
        "Documents",
        "Downloads",
        "Projects/demo/target/debug",
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    fs::write(
        home.join("Projects/demo/Cargo.toml"),
        "[package]\nname = \"demo\"\n",
    )
    .unwrap();
    fs::write(
        home.join("Projects/demo/target/debug/demo"),
        vec![1u8; 4096],
    )
    .unwrap();
    for (dir, n) in [
        (".cache/fixture-app/part", 8),
        (".cache/thumbnails/normal", 4),
    ] {
        fs::create_dir_all(home.join(dir)).unwrap();
        for i in 0..n {
            fs::write(home.join(format!("{dir}/f{i}.bin")), vec![3u8; 8192]).unwrap();
        }
    }
    let duplicate = vec![7u8; 2 * 1024 * 1024];
    fs::write(home.join("Documents/a.bin"), &duplicate).unwrap();
    fs::write(home.join("Documents/a-copy.bin"), &duplicate).unwrap();
    let installer = home.join("Downloads/old-tool-with-a-long-name.deb");
    fs::write(&installer, vec![1u8; 20_000]).unwrap();
    make_old(&installer, 60);

    for tab in tuxmaid_gui::views::sidebar::navigation_tabs() {
        let mut driver = Driver::new(tab);
        driver.app.language = Language::Turkish;
        driver.size = egui::vec2(640.0, 600.0);
        for _ in 0..3 {
            driver.frame(Vec::new());
        }
        // Start the scans that need no choice, so their results are on screen too.
        for action in [
            "Scan Downloads",
            "Find Duplicates",
            "Scan Projects",
            "Scan Developer Storage",
            "Review Browsers",
        ] {
            let label = translate(action, Language::Turkish);
            if driver.find(label).is_some() {
                driver.click(label);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            driver.frame(Vec::new());
            let app = &driver.app;
            if !(app.smart_clean_state.is_scanning
                || app.downloads_state.is_scanning
                || app.duplicates_state.is_scanning
                || app.project_purge_state.is_scanning
                || app.developer_state.is_scanning
                || app.browser_state.is_scanning)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if tab == NavTab::MemoryManagement {
            driver.wait_until("the process list", |app| {
                !app.memory_state.processes.is_empty()
            });
        }
        for _ in 0..3 {
            driver.frame(Vec::new());
        }
        let window = Rect::from_min_size(Pos2::ZERO, driver.size);
        if tab == NavTab::MemoryManagement {
            // Off-window text is not painted at all, so the process table's last column is
            // asserted by name: its header must be on screen whole.
            let action = translate("Action", Language::Turkish);
            let rect = driver
                .find(action)
                .unwrap_or_else(|| panic!("the process table's {action:?} column is painted"));
            assert!(
                window.contains_rect(rect),
                "the {action:?} column leaves the window: {rect:?}"
            );
        }
        for (text, rect) in texts(driver.last.as_ref().unwrap()) {
            if text.trim().is_empty() {
                continue;
            }
            assert!(
                rect.right() <= window.right() + 1.0,
                "{tab:?}: {text:?} is painted beyond the {window:?} window: {rect:?}"
            );
        }
    }
}
