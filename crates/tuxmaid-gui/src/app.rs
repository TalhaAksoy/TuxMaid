use crate::app_icons::BundleIconPixels;
use crate::branding::BrandedLogo;
use crate::icons::{icon, Icon};
use crate::modals::review_modal::{render_review_modal, ModalAction, ReviewModalState};
use crate::monitoring::{GpuStatus, HardwareInfo, LiveSnapshot, MonitorState};
use crate::scan_progress::{
    duplicate_processed, duplicate_stage, purge_stage, ProgressThrottle, ScanProgress,
    ScanProgressRegistry, ScanScope, PROGRESS_MIN_INTERVAL,
};
use crate::theme::{metrics, text, ThemeMode};
use crate::treemap_cache::{
    listing_from_directory, TreemapListing, TreemapSessionCache, TreemapStoreOutcome,
};
use crate::views::browser::{
    render_browser_privacy_view, BrowserPrivacyAction, BrowserPrivacyViewState,
};
use crate::views::dashboard::{render_dashboard_view, DashboardAction, ReclaimableSummary};
use crate::views::developer::{
    render_developer_storage_view, DeveloperStorageAction, DeveloperStorageViewState,
};
use crate::views::downloads::{
    render_smart_downloads_view, SmartDownloadsAction, SmartDownloadsViewState,
};
use crate::views::duplicates::{render_duplicates_view, DuplicateAction, DuplicateFinderViewState};
use crate::views::hardware::{render_hardware_view, HardwareAction};
use crate::views::history::{render_history_view, HistoryAction, HistoryViewState};
use crate::views::hosts::{render_hosts_view, HostsAction, HostsViewState};
use crate::views::large_files::{render_large_files_view, LargeFilesAction, LargeFilesViewState};
use crate::views::memory::{render_memory_view, MemoryAction, MemoryViewState};
use crate::views::monitor::{render_monitor_view, MonitorAction};
use crate::views::packages::{render_packages_view, PackagesAction, PackagesViewState};
use crate::views::project_purge::{
    render_project_purge_view, ProjectPurgeAction, ProjectPurgeViewState,
};
use crate::views::services::{render_services_view, ServicesAction, ServicesViewState};
use crate::views::settings::{render_settings_view, SettingsAction, SettingsViewState};
use crate::views::sidebar::{
    render_sidebar_with_status, NavTab, SidebarDiskSummary, SIDEBAR_WIDTH,
};
use crate::views::smart_clean::{render_smart_clean_view, SmartCleanAction, SmartCleanViewState};
use crate::views::snapshots::{render_snapshots_view, SnapshotsAction, SnapshotsViewState};
use crate::views::startup::{render_startup_view, StartupAction, StartupViewState};
use crate::views::treemap::{
    render_treemap_view, TreemapAction, TreemapListingPolicy, TreemapScanDecision, TreemapViewState,
};
use crate::views::widgets::status_banner;
use eframe::egui::{self, RichText, Stroke};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tuxmaid_core::analyzer::{EntryMeasurement, IncrementalAnalyzer};
use tuxmaid_core::browser_storage::{BrowserProfileReport, BrowserStorageInspector};
use tuxmaid_core::cancellation::CancellationToken;
use tuxmaid_core::config::{AppSettings, Config};
use tuxmaid_core::developer::{DeveloperSection, DeveloperStorageCenter};
use tuxmaid_core::duplicates::DuplicateFinder;
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::large_files::LargeOldFileScanner;
use tuxmaid_core::memory::{MemoryService, ProcessInfo};
use tuxmaid_core::models::{RiskLevel, ScanResult};
use tuxmaid_core::operations::{OperationReport, OperationService, StagedOperation};
use tuxmaid_core::purge::{ProjectArtifact, ProjectPurgeManager};
use tuxmaid_core::recovery::RestorableItem;
use tuxmaid_core::reporting::OperationRecord;
use tuxmaid_core::scanner::Scanner;
use tuxmaid_core::smart_downloads::{SmartDownloadsReport, SmartDownloadsScanner};
use tuxmaid_core::system::{human_bytes, statvfs_disk_info, DiskStats};

type HistoryResult = Result<(Vec<OperationRecord>, Vec<RestorableItem>), String>;

/// Bounded queue between workers and the render thread.
///
/// A worker blocks briefly when the UI is behind instead of growing an unbounded backlog. The
/// render loop drains at most [`MAX_WORKER_MESSAGES_PER_FRAME`] messages per tick, so a burst that
/// arrives between frames can never turn one frame into unbounded work.
const WORKER_QUEUE_CAPACITY: usize = 256;
const MAX_WORKER_MESSAGES_PER_FRAME: usize = 64;

/// Measurement rows one Storage Treemap publication may carry before it is sent.
const TREEMAP_MEASUREMENT_BATCH_ROWS: usize = 32;
/// The longest a single measured row waits for the next publication.
const TREEMAP_MEASUREMENT_FLUSH_INTERVAL: Duration = Duration::from_millis(100);

enum WorkerMessage {
    CleanScanned(u64, Result<ScanResult, String>),
    DiskStatsLoaded(Option<DiskStats>),
    PurgeScanned(u64, Result<Vec<ProjectArtifact>, String>),
    DeveloperScanned(u64, Result<Vec<DeveloperSection>, String>),
    ManagedStorageRead(crate::views::developer::ManagedStorage),
    MemorySampled(Result<Vec<ProcessInfo>, String>),
    MemoryIconLoaded {
        bundle_path: String,
        pixels: Option<BundleIconPixels>,
    },
    MemoryIconsLoaded(Vec<(String, Option<BundleIconPixels>)>),
    TreemapUpdated {
        generation: u64,
        /// The exact path this walk started in, so its result can never be painted under another
        /// breadcrumb.
        path: PathBuf,
        /// The cache epoch the walk started in. A walk from an older epoch predates a completed
        /// operation and is not retained.
        epoch: u64,
        update: TreemapUpdate,
    },
    DuplicatesScanned(
        u64,
        Result<tuxmaid_core::duplicates::DuplicateSearch, String>,
    ),
    LargeFilesScanned(
        u64,
        Result<Vec<tuxmaid_core::large_files::LargeOldFile>, String>,
    ),
    DownloadsScanned(u64, Result<SmartDownloadsReport, String>),
    BrowserScanned(u64, Result<Vec<BrowserProfileReport>, String>),
    HistoryLoaded(HistoryResult),
    MonitorSampled(Result<Box<LiveSnapshot>, String>),
    ServicesLoaded(
        tuxmaid_linux::systemd::Scope,
        Result<Vec<tuxmaid_core::services::ServiceRow>, String>,
    ),
    ServiceDetailsLoaded(
        String,
        Result<Box<tuxmaid_linux::systemd::UnitDetails>, String>,
    ),
    ServiceJournalLoaded(String, Result<String, String>),
    ReviewStaged(Box<Result<StagedOperation, String>>),
    /// A staging that records large folders, prepared on a worker; `id` names the preparation.
    ReviewPrepared {
        id: u64,
        staged: Box<Result<StagedOperation, String>>,
    },
    StartupLoaded(Vec<tuxmaid_linux::autostart::AutostartEntry>),
    HostsLoaded(Result<String, String>, Vec<(String, String)>),
    SnapshotsLoaded(Result<tuxmaid_core::snapshots::SnapshotInventory, String>),
    RepositoriesLoaded(tuxmaid_linux::repos::RepositoryListing),
    UpdatesLoaded(crate::views::packages::UpdateListings),
    AppsLoaded(crate::views::packages::AppInventories),
    PackageDetailsLoaded(
        tuxmaid_linux::packages::Manager,
        String,
        Result<tuxmaid_linux::package_details::PackageDetails, String>,
    ),
    PackagesLoaded(
        Vec<(
            tuxmaid_linux::packages::Manager,
            Result<tuxmaid_core::packages::PackageInventory, String>,
        )>,
    ),
    GpuSampled(Vec<GpuStatus>),
    HardwareLoaded(Result<Box<HardwareInfo>, String>),
    OperationFinished(Result<OperationReport, String>),
}

/// What one Storage Treemap worker reports, in the order it happens.
enum TreemapUpdate {
    /// The anchored immediate listing, published before any descendant is measured.
    Listed(TreemapListing),
    /// Rows whose size changed since the previous publication, matched by exact path.
    Measured(Vec<EntryMeasurement>),
    /// The finished measurement, or the error that stopped the walk.
    Finished(Result<TreemapListing, String>),
}

/// The one Storage Treemap worker that may be running, and the token that stops it when the user
/// navigates before it finishes.
struct TreemapJob {
    generation: u64,
    path: PathBuf,
    cancellation: CancellationToken,
}

pub struct TuxMaidGuiApp {
    pub theme_mode: ThemeMode,
    pub current_tab: NavTab,
    pub language: Language,

    pub smart_clean_state: SmartCleanViewState,
    pub project_purge_state: ProjectPurgeViewState,
    pub developer_state: DeveloperStorageViewState,
    pub memory_state: MemoryViewState,
    /// When the active Memory tab last asked the sampler for a snapshot.
    memory_last_sample: Option<Instant>,
    pub treemap_state: TreemapViewState,
    pub duplicates_state: DuplicateFinderViewState,
    pub large_files_state: LargeFilesViewState,
    pub downloads_state: SmartDownloadsViewState,
    pub browser_state: BrowserPrivacyViewState,
    pub history_state: HistoryViewState,
    pub settings_state: SettingsViewState,

    pub review_modal: ReviewModalState,
    /// Result banners, one per page at most. A successful result belongs to its module's page.
    /// An error or a partial result belongs to the page that was open when it arrived, so it is
    /// seen also when it arrives while another page is open. Each stays until dismissed or until
    /// a newer result for the same page replaces it.
    pub banners: crate::banners::Banners,
    banner_settle: crate::banners::BannerSettle,
    /// A review being prepared on a worker (see [`PreparingReview`]).
    pub preparing_review: Option<PreparingReview>,
    next_preparation: u64,
    /// Fits the window to a small or scaled monitor once it opens.
    pub window_fit: crate::layout::WindowFit,
    /// The user's sidebar choice: `Some(true)` icons only, `Some(false)` names shown, `None`
    /// follows the window width.
    pub sidebar_compact_choice: Option<bool>,
    /// Live progress of the scan each tab is running. Updates carry the generation of the scan
    /// that produced them, so a superseded scan can neither repaint nor clear the indicator.
    scan_progress: ScanProgressRegistry,
    /// Directory listings the Storage Treemap already walked; see `treemap_cache`. RAM only, and
    /// dropped by every completed operation.
    treemap_cache: TreemapSessionCache,
    /// The single worker measuring the directory on screen.
    treemap_job: Option<TreemapJob>,
    /// The latest directory a navigation asked for while that worker was still exiting.
    treemap_pending: Option<PathBuf>,
    active_operation_scope: Option<String>,
    sidebar_disk: Option<SidebarDiskSummary>,
    disk_stats_loaded: bool,
    logo: BrandedLogo,

    config: Config,
    memory_service: Arc<MemoryService>,
    worker_tx: SyncSender<WorkerMessage>,
    worker_rx: Receiver<WorkerMessage>,
    auto_started: HashSet<NavTab>,
    pub monitor_state: MonitorState,
    pub services_state: ServicesViewState,
    pub startup_state: StartupViewState,
    pub packages_state: PackagesViewState,
    pub hosts_state: HostsViewState,
    pub snapshots_state: SnapshotsViewState,
    /// How many Storage Treemap walks were started; lets tests observe a rescan even when the
    /// walk already finished before the assertion runs.
    #[cfg(test)]
    treemap_scans_started: u64,
    system_monitor: Arc<std::sync::Mutex<tuxmaid_linux::monitor::SystemMonitor>>,
}

/// A staging that walks the selected folders to record every entry the review will cover (S6) or
/// to measure them. It runs on a worker so a large folder never freezes the window; the user can
/// cancel it, and a cancelled or superseded preparation is dropped without a review or a token.
pub struct PreparingReview {
    id: u64,
    cancel: CancellationToken,
    started: Instant,
    scope: &'static str,
}

impl PreparingReview {
    pub fn scope(&self) -> &'static str {
        self.scope
    }
}

/// A preparation shorter than this shows no dialog, so a small review opens without a flash.
const PREPARING_NOTICE_DELAY: Duration = Duration::from_millis(150);

impl Default for TuxMaidGuiApp {
    fn default() -> Self {
        Self::new()
    }
}

impl TuxMaidGuiApp {
    pub fn new() -> Self {
        let config = Config::default();
        let settings = config.load_settings();
        let language = Language::from_code(&settings.language);
        let theme_mode = if settings.theme == "light" {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        let (worker_tx, worker_rx) = sync_channel(WORKER_QUEUE_CAPACITY);

        Self {
            theme_mode,
            current_tab: NavTab::Dashboard,
            language,
            smart_clean_state: SmartCleanViewState::default(),
            project_purge_state: ProjectPurgeViewState::default(),
            developer_state: DeveloperStorageViewState::default(),
            memory_state: MemoryViewState::default(),
            memory_last_sample: None,
            treemap_state: TreemapViewState::default(),
            duplicates_state: DuplicateFinderViewState::default(),
            large_files_state: LargeFilesViewState::default(),
            downloads_state: SmartDownloadsViewState::default(),
            browser_state: BrowserPrivacyViewState::default(),
            history_state: HistoryViewState::default(),
            settings_state: SettingsViewState::default(),
            review_modal: ReviewModalState::default(),
            preparing_review: None,
            next_preparation: 0,
            window_fit: crate::layout::WindowFit::default(),
            sidebar_compact_choice: None,
            banners: crate::banners::Banners::default(),
            banner_settle: crate::banners::BannerSettle::default(),
            scan_progress: ScanProgressRegistry::default(),
            treemap_cache: TreemapSessionCache::default(),
            treemap_job: None,
            treemap_pending: None,
            active_operation_scope: None,
            sidebar_disk: None,
            disk_stats_loaded: false,
            logo: BrandedLogo::default(),
            config,
            memory_service: Arc::new(MemoryService::default()),
            worker_tx,
            worker_rx,
            auto_started: HashSet::new(),
            monitor_state: MonitorState::default(),
            services_state: ServicesViewState::default(),
            startup_state: StartupViewState::default(),
            packages_state: PackagesViewState::default(),
            hosts_state: HostsViewState::default(),
            snapshots_state: SnapshotsViewState::default(),
            #[cfg(test)]
            treemap_scans_started: 0,
            system_monitor: Arc::new(std::sync::Mutex::new(
                tuxmaid_linux::monitor::SystemMonitor::new(),
            )),
        }
    }

    fn t(&self, key: &'static str) -> &'static str {
        translate(key, self.language)
    }

    fn persist_preferences(&mut self) {
        let settings = AppSettings {
            language: self.language.code().to_string(),
            theme: match self.theme_mode {
                ThemeMode::Dark => "dark".into(),
                ThemeMode::Light => "light".into(),
            },
        };
        if let Err(error) = self.config.save_settings(&settings) {
            let message = format!("{}: {error}", self.t("Could not save settings."));
            self.banners.push(crate::banners::Banner {
                tab: Some(self.current_tab),
                message,
                kind: crate::banners::BannerKind::Error,
            });
        }
    }

    fn spawn<F>(&self, ctx: &egui::Context, task: F)
    where
        F: FnOnce(SyncSender<WorkerMessage>) + Send + 'static,
    {
        let tx = self.worker_tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            task(tx);
            ctx.request_repaint();
        });
    }

    fn set_error(&mut self, message: impl Into<String>) {
        let message = message.into();
        let kind = crate::banners::BannerKind::of_error(&message);
        let message = crate::localize::localized(&message, self.language);
        self.banners.push(crate::banners::Banner {
            tab: Some(self.current_tab),
            message: format!("{}: {message}", self.t(kind.error_prefix())),
            kind,
        });
    }

    /// The most recent banner's text and whether it needs attention.
    pub fn status(&self) -> Option<(String, bool)> {
        self.banners
            .latest()
            .map(|banner| (banner.message.clone(), banner.kind.is_problem()))
    }

    /// A new scan replaces the items an open review was built from, so the review of that scope
    /// is closed and every token already issued for the scope becomes stale.
    fn invalidate_reviews_for(&mut self, scope: &str) {
        tuxmaid_core::review::AUTHORIZATION_MANAGER.bump_generation(scope);
        if self
            .preparing_review
            .as_ref()
            .is_some_and(|preparing| preparing.scope == scope)
        {
            self.cancel_review_preparation();
        }
        if !self.review_modal.is_executing
            && self
                .review_modal
                .staged
                .as_ref()
                .is_some_and(|staged| staged.scope() == scope)
        {
            self.review_modal.staged = None;
            self.review_modal.staged_at = None;
            self.review_modal.allow_extra_opt_in = false;
        }
    }

    /// After an operation the selection of its scope names items that were just moved or
    /// deleted, so it is cleared whichever tab is visible.
    fn clear_selection_for_scope(&mut self, scope: &str) {
        match scope {
            "clean" => self.smart_clean_state.selected_ids.clear(),
            "duplicates" => self.duplicates_state.selected_paths.clear(),
            "large-files" => self.large_files_state.selected_paths.clear(),
            "downloads" => self.downloads_state.selected_paths.clear(),
            "purge" => self.project_purge_state.selected_paths.clear(),
            "browser" => self.browser_state.selected_cache_paths.clear(),
            _ => {}
        }
    }

    /// Staging from a list that is being rescanned would review items of the previous scan.
    fn refuse_while_scanning(&mut self, scanning: bool) -> bool {
        if scanning {
            self.set_error(self.t("Wait for the scan to finish before reviewing."));
        }
        scanning
    }

    /// Stage on a worker. Used for the stagings that walk the selected folders: recording a large
    /// folder's entries takes long enough to freeze the window if it ran here.
    fn prepare_review<F>(&mut self, ctx: &egui::Context, scope: &'static str, stage: F)
    where
        F: FnOnce(&OperationService) -> Result<StagedOperation, String> + Send + 'static,
    {
        if self.preparing_review.is_some() {
            // A second click while the first review is still being prepared changes nothing.
            return;
        }
        if self.review_modal.staged.is_some() || self.review_modal.is_executing {
            self.set_error(self.t(ANOTHER_REVIEW_OPEN));
            return;
        }
        self.next_preparation += 1;
        let id = self.next_preparation;
        let cancel = CancellationToken::new();
        self.preparing_review = Some(PreparingReview {
            id,
            cancel: cancel.clone(),
            started: Instant::now(),
            scope,
        });
        self.spawn(ctx, move |tx| {
            let staged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                stage(&OperationService::default().with_cancellation(cancel))
            }))
            .unwrap_or_else(|_| Err("review preparation panicked".into()));
            let _ = tx.send(WorkerMessage::ReviewPrepared {
                id,
                staged: Box::new(staged),
            });
        });
    }

    /// Stop the review being prepared. Its result, whenever it arrives, is dropped.
    fn cancel_review_preparation(&mut self) {
        if let Some(preparing) = self.preparing_review.take() {
            preparing.cancel.cancel();
        }
    }

    /// A prepared review arrived from its worker.
    fn review_prepared(&mut self, id: u64, staged: Result<StagedOperation, String>) {
        let Some(preparing) = self
            .preparing_review
            .take_if(|preparing| preparing.id == id)
        else {
            // Cancelled or superseded: the staged operation is dropped with its token unused.
            return;
        };
        if preparing.cancel.is_cancelled() {
            return;
        }
        // A rescan that started meanwhile replaces the items this review was built from.
        if self.scope_is_scanning(preparing.scope) {
            self.set_error(self.t("Wait for the scan to finish before reviewing."));
            return;
        }
        self.open_review(staged, false);
    }

    fn scope_is_scanning(&self, scope: &str) -> bool {
        match scope {
            "clean" => self.smart_clean_state.is_scanning,
            "developer" => self.developer_state.is_scanning,
            "browser" => self.browser_state.is_scanning,
            _ => false,
        }
    }

    fn open_review(&mut self, staged: Result<StagedOperation, String>, allow_extra_default: bool) {
        match staged {
            // A review that arrives while another is open or running (a slow background staging
            // finishing late) never replaces it: the user would confirm something they did not
            // look at, and the running operation's result would close the wrong review. The late
            // operation is dropped, so its single-use token can never be presented.
            Ok(_) if self.review_modal.staged.is_some() || self.review_modal.is_executing => {
                self.set_error(self.t(ANOTHER_REVIEW_OPEN));
            }
            Ok(operation) => {
                self.review_modal.staged = Some(operation);
                self.review_modal.allow_extra_opt_in = allow_extra_default;
                self.review_modal.is_executing = false;
                self.review_modal.staged_at = Some(std::time::Instant::now());
            }
            Err(error) => self.set_error(error),
        }
    }

    fn start_clean_scan(&mut self, ctx: &egui::Context) {
        if self.smart_clean_state.is_scanning {
            return;
        }
        self.smart_clean_state.is_scanning = true;
        self.invalidate_reviews_for("clean");
        let scan = self.scan_progress.begin(ScanScope::SmartClean);
        let generation = scan.generation();
        let profile = self.smart_clean_state.profile;
        let include_trash = self.smart_clean_state.include_trash;
        let include_system_temp = self.smart_clean_state.include_system_temp;
        self.spawn(ctx, move |tx| {
            let scanner = Scanner::default();
            let result = std::panic::catch_unwind(move || {
                scanner.scan(
                    profile,
                    include_trash,
                    include_system_temp,
                    None,
                    |_, stage, detail| {
                        // The cleanup scanner reports stage boundaries only, so every callback is
                        // a new phase and replaces the previous strip text.
                        scan.report(ScanProgress::new(stage, Some(detail), None));
                    },
                )
            })
            .map_err(|_| "cleanup scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::CleanScanned(generation, result));
        });
    }

    fn start_purge_scan(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if self.project_purge_state.is_scanning {
            return;
        }
        self.project_purge_state.is_scanning = true;
        self.invalidate_reviews_for("purge");
        let scan = self.scan_progress.begin(ScanScope::ProjectPurge);
        let generation = scan.generation();
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(move || {
                ProjectPurgeManager::scan_projects(&paths, None, |scanned, path, phase| {
                    // Measuring a large artifact and returning to the walk are both starts that a
                    // sampled report would miss, so every purge callback replaces the strip.
                    scan.report(ScanProgress::new(
                        purge_stage(phase),
                        Some(path),
                        Some(scanned as u64),
                    ));
                })
            })
            .map_err(|_| "project purge scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::PurgeScanned(generation, result));
        });
    }

    fn start_developer_scan(&mut self, ctx: &egui::Context) {
        if self.developer_state.is_scanning {
            return;
        }
        self.developer_state.is_scanning = true;
        for scope in ["developer", "journal", "docker"] {
            self.invalidate_reviews_for(scope);
        }
        let generation = self
            .scan_progress
            .begin(ScanScope::DeveloperStorage)
            .generation();
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(|| DeveloperStorageCenter::scan_storage(None))
                .map_err(|_| "developer scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::DeveloperScanned(generation, result));
            if let Ok(managed) =
                std::panic::catch_unwind(crate::views::developer::ManagedStorage::read)
            {
                let _ = tx.send(WorkerMessage::ManagedStorageRead(managed));
            }
        });
    }

    /// The ten-minute detector needs a sample every five seconds while the tab is visible. The
    /// timer is driven by the tab, so no process table is sampled in the background.
    /// Live monitoring is driven by the visible tab: nothing is sampled while no monitoring view
    /// is on screen, so an idle window costs no CPU.
    fn tick_monitoring(&mut self, ctx: &egui::Context) {
        let live_tab = matches!(
            self.current_tab,
            NavTab::Dashboard | NavTab::SystemMonitor | NavTab::Hardware
        );
        if !live_tab {
            return;
        }
        if self.monitor_state.hardware.is_none() && !self.monitor_state.hardware_loading {
            self.start_hardware_load(ctx);
        }
        let now = Instant::now();
        if self.monitor_state.sample_due(now) {
            self.monitor_state.sampling = true;
            self.monitor_state.last_sample = Some(now);
            let monitor = Arc::clone(&self.system_monitor);
            self.spawn(ctx, move |tx| {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let sample = monitor
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .sample();
                    Box::new(LiveSnapshot {
                        sample,
                        sensors: tuxmaid_linux::sensors::read(),
                        power: tuxmaid_linux::power::read(),
                        filesystems: tuxmaid_linux::storage::filesystem_usage(),
                    })
                }))
                .map_err(|_| "system sampler panicked".to_string());
                let _ = tx.send(WorkerMessage::MonitorSampled(result));
            });
        }
        if self.monitor_state.gpu_due(now) {
            self.monitor_state.gpu_sampling = true;
            self.monitor_state.last_gpu_sample = Some(now);
            self.spawn(ctx, move |tx| {
                let statuses = std::panic::catch_unwind(|| {
                    tuxmaid_linux::gpu::enumerate()
                        .into_iter()
                        .map(|device| {
                            let power = tuxmaid_linux::gpu::runtime_power(&device);
                            let reading = tuxmaid_linux::gpu::sample(&device);
                            GpuStatus {
                                device,
                                power,
                                reading,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
                let _ = tx.send(WorkerMessage::GpuSampled(statuses));
            });
        }
        if !self.monitor_state.paused {
            ctx.request_repaint_after(self.monitor_state.refresh.duration());
        }
    }

    fn start_services_load(&mut self, ctx: &egui::Context) {
        if self.services_state.loading {
            return;
        }
        self.services_state.loading = true;
        self.invalidate_reviews_for("services");
        let scope = self.services_state.scope;
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(move || tuxmaid_core::services::list(scope))
                .unwrap_or_else(|_| Err("service listing panicked".into()));
            let _ = tx.send(WorkerMessage::ServicesLoaded(scope, result));
        });
    }

    fn start_service_details(&mut self, unit: String, ctx: &egui::Context) {
        self.services_state.details_loading = true;
        self.services_state.journal = None;
        let scope = self.services_state.scope;
        self.spawn(ctx, move |tx| {
            let result =
                std::panic::catch_unwind(|| tuxmaid_linux::systemd::unit_details(scope, &unit))
                    .unwrap_or_else(|_| Err("unit details panicked".into()))
                    .map(Box::new);
            let _ = tx.send(WorkerMessage::ServiceDetailsLoaded(unit, result));
        });
    }

    fn handle_services_action(&mut self, action: ServicesAction, ctx: &egui::Context) {
        match action {
            ServicesAction::None => {}
            ServicesAction::Refresh => self.start_services_load(ctx),
            ServicesAction::SetScope(scope) => {
                if self.services_state.scope != scope {
                    self.services_state.scope = scope;
                    self.services_state.rows.clear();
                    self.services_state.selected = None;
                    self.services_state.details = None;
                    self.services_state.journal = None;
                    self.start_services_load(ctx);
                }
            }
            ServicesAction::Select(unit) => {
                self.services_state.selected = Some(unit.clone());
                self.start_service_details(unit, ctx);
            }
            ServicesAction::LoadJournal(unit) => {
                self.services_state.journal_loading = true;
                let scope = self.services_state.scope;
                self.spawn(ctx, move |tx| {
                    let result = std::panic::catch_unwind(|| {
                        tuxmaid_linux::systemd::journal(scope, &unit, 200)
                    })
                    .unwrap_or_else(|_| Err("journal reader panicked".into()));
                    let _ = tx.send(WorkerMessage::ServiceJournalLoaded(unit, result));
                });
            }
            ServicesAction::Stage(unit, verb) => {
                let scope = self.services_state.scope;
                // Staging asks systemd for the unit's current state, so it runs on a worker.
                self.spawn(ctx, move |tx| {
                    let staged = std::panic::catch_unwind(|| {
                        OperationService::default().stage_service(scope, &unit, verb)
                    })
                    .unwrap_or_else(|_| Err("service staging panicked".into()));
                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                });
            }
        }
    }

    fn start_hosts_load(&mut self, ctx: &egui::Context) {
        if self.hosts_state.loading {
            return;
        }
        self.hosts_state.loading = true;
        self.invalidate_reviews_for("hosts");
        self.spawn(ctx, |tx| {
            let text = std::fs::read_to_string(tuxmaid_core::hosts::HOSTS_PATH)
                .map_err(|e| format!("{}: {e}", tuxmaid_core::hosts::HOSTS_PATH));
            let mut backups: Vec<(String, String)> =
                std::fs::read_dir(tuxmaid_core::privileged::BACKUP_DIR)
                    .map(|entries| {
                        entries
                            .flatten()
                            .filter_map(|entry| {
                                let name = entry.file_name().to_string_lossy().to_string();
                                (name.starts_with("hosts-") && name.ends_with(".bak"))
                                    .then(|| (entry.path().display().to_string(), name))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            backups.sort();
            let _ = tx.send(WorkerMessage::HostsLoaded(text, backups));
        });
    }

    fn start_repositories_load(&mut self, ctx: &egui::Context) {
        self.packages_state.repositories_loading = true;
        self.invalidate_reviews_for("repositories");
        self.spawn(ctx, |tx| {
            let repositories = std::panic::catch_unwind(tuxmaid_linux::repos::read_repositories)
                .unwrap_or_default();
            let _ = tx.send(WorkerMessage::RepositoriesLoaded(repositories));
        });
    }

    fn start_snapshots_read(&mut self, ctx: &egui::Context) {
        if self.snapshots_state.loading {
            return;
        }
        self.snapshots_state.loading = true;
        self.invalidate_reviews_for("snapshots");
        self.spawn(ctx, |tx| {
            let result = std::panic::catch_unwind(tuxmaid_core::snapshots::read_inventory)
                .unwrap_or_else(|_| Err("snapshot reading panicked".into()));
            let _ = tx.send(WorkerMessage::SnapshotsLoaded(result));
        });
    }

    fn stage_hosts(&mut self, contents: Result<String, String>, ctx: &egui::Context) {
        self.spawn(ctx, move |tx| {
            let staged = contents.and_then(|contents| {
                std::panic::catch_unwind(|| {
                    OperationService::default().stage_hosts_change(contents)
                })
                .unwrap_or_else(|_| Err("hosts staging panicked".into()))
            });
            let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
        });
    }

    fn start_packages_load(&mut self, ctx: &egui::Context) {
        if self.packages_state.loading {
            return;
        }
        self.packages_state.loading = true;
        self.invalidate_reviews_for("packages");
        self.spawn(ctx, |tx| {
            let inventories =
                std::panic::catch_unwind(tuxmaid_core::packages::load_all).unwrap_or_default();
            let _ = tx.send(WorkerMessage::PackagesLoaded(inventories));
        });
    }

    fn start_startup_load(&mut self, ctx: &egui::Context) {
        if self.startup_state.loading {
            return;
        }
        self.startup_state.loading = true;
        self.invalidate_reviews_for("startup");
        self.spawn(ctx, |tx| {
            let entries = std::panic::catch_unwind(tuxmaid_linux::autostart::read_entries)
                .unwrap_or_default();
            let _ = tx.send(WorkerMessage::StartupLoaded(entries));
        });
    }

    fn handle_startup_action(&mut self, action: StartupAction, ctx: &egui::Context) {
        match action {
            StartupAction::None => {}
            StartupAction::Refresh => self.start_startup_load(ctx),
            StartupAction::Stage(change) => {
                self.spawn(ctx, move |tx| {
                    let staged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        OperationService::default().stage_startup(change)
                    }))
                    .unwrap_or_else(|_| Err("startup staging panicked".into()));
                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                });
            }
        }
    }

    fn start_hardware_load(&mut self, ctx: &egui::Context) {
        self.monitor_state.hardware_loading = true;
        self.invalidate_reviews_for("smart");
        self.spawn(ctx, |tx| {
            let result = std::panic::catch_unwind(|| Box::new(HardwareInfo::detect()))
                .map_err(|_| "hardware probe panicked".to_string());
            let _ = tx.send(WorkerMessage::HardwareLoaded(result));
        });
    }

    fn tick_memory_sampling(&mut self, ctx: &egui::Context) {
        if self.current_tab != NavTab::MemoryManagement {
            return;
        }
        let due = self.memory_last_sample.is_none_or(|last| {
            last.elapsed() >= Duration::from_secs(tuxmaid_core::memory::SAMPLE_INTERVAL_SECONDS)
        });
        if due && !self.memory_state.is_refreshing {
            self.memory_last_sample = Some(Instant::now());
            self.start_memory_refresh(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs(
            tuxmaid_core::memory::SAMPLE_INTERVAL_SECONDS,
        ));
    }

    fn start_memory_refresh(&mut self, ctx: &egui::Context) {
        self.memory_state.is_refreshing = true;
        let memory = Arc::clone(&self.memory_service);
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(|| memory.snapshot())
                .map_err(|_| "memory sampler panicked".to_string());
            let _ = tx.send(WorkerMessage::MemorySampled(result));
        });
    }

    fn start_treemap_scan(&mut self, path: PathBuf, ctx: &egui::Context) {
        if self.treemap_job.is_some() {
            return;
        }
        self.treemap_pending = None;
        self.treemap_state.is_scanning = true;
        #[cfg(test)]
        {
            self.treemap_scans_started += 1;
        }
        let scan = self.scan_progress.begin(ScanScope::Treemap);
        let generation = scan.generation();
        // The walk records the epoch it starts in. If an operation completes while it runs, the
        // cache is invalidated and every message this walk sends is refused.
        let epoch = self.treemap_cache.epoch();
        let cancellation = CancellationToken::new();
        self.treemap_job = Some(TreemapJob {
            generation,
            path: path.clone(),
            cancellation: cancellation.clone(),
        });
        let scanned_path = path.clone();
        self.spawn(ctx, move |tx| {
            let mut throttle = ProgressThrottle::new(PROGRESS_MIN_INTERVAL);
            // Phase one reads metadata only: the listing is published before a single descendant
            // is opened, so the canvas can be used while the sizes are still being computed.
            let listing = match IncrementalAnalyzer::list_immediate(&path, Some(&cancellation)) {
                Ok(listing) => listing,
                Err(error) => {
                    let _ = tx.send(WorkerMessage::TreemapUpdated {
                        generation,
                        path: scanned_path,
                        epoch,
                        update: TreemapUpdate::Finished(Err(error)),
                    });
                    return;
                }
            };
            let _ = tx.send(WorkerMessage::TreemapUpdated {
                generation,
                path: scanned_path.clone(),
                epoch,
                update: TreemapUpdate::Listed(listing_from_directory(listing.clone())),
            });

            // Phase two measures one recursive total per immediate child without building a
            // subtree. A changed row is coalesced with its neighbours so a directory with many
            // folders publishes batches, never one message per row, and a slow row still reaches
            // the canvas after a bounded wait.
            let measured = {
                let mut pending: Vec<EntryMeasurement> = Vec::new();
                let mut last_flush = Instant::now();
                let result = IncrementalAnalyzer::measure_sizes_with(
                    &listing,
                    Some(&cancellation),
                    tuxmaid_core::analyzer::MeasureBackend::for_application(),
                    |done, current| {
                        let current = current.to_string_lossy();
                        if let Some(update) = throttle.accept(
                            ScanScope::Treemap.initial_stage(),
                            Some(&current),
                            Some(done as u64),
                        ) {
                            scan.report(update);
                        }
                    },
                    |updates| {
                        pending.extend_from_slice(updates);
                        if pending.len() >= TREEMAP_MEASUREMENT_BATCH_ROWS
                            || last_flush.elapsed() >= TREEMAP_MEASUREMENT_FLUSH_INTERVAL
                        {
                            let batch = std::mem::take(&mut pending);
                            last_flush = Instant::now();
                            let _ = tx.send(WorkerMessage::TreemapUpdated {
                                generation,
                                path: scanned_path.clone(),
                                epoch,
                                update: TreemapUpdate::Measured(batch),
                            });
                        }
                    },
                );
                if !pending.is_empty() {
                    let _ = tx.send(WorkerMessage::TreemapUpdated {
                        generation,
                        path: scanned_path.clone(),
                        epoch,
                        update: TreemapUpdate::Measured(pending),
                    });
                }
                result
            };
            let _ = tx.send(WorkerMessage::TreemapUpdated {
                generation,
                path: scanned_path,
                epoch,
                update: TreemapUpdate::Finished(measured.map(listing_from_directory)),
            });
        });
    }

    /// Show a directory on the treemap canvas and walk it when the canvas has no listing for it.
    ///
    /// `ReuseSession` is ordinary navigation: a directory this session already measured is painted
    /// from the cache and nothing is scanned, which is what makes coming back through the
    /// breadcrumbs instant — including a directory that really is empty. `RefreshFromDisk` is an
    /// explicit request and never reads the cache, so Scan Current, Scan Home, Cmd+R and the
    /// refresh after an operation always walk the disk again.
    ///
    /// Navigation never waits for a measurement: a cache hit paints at once, and a directory that
    /// has to be walked becomes the single latest destination. The running worker is cancelled so
    /// it stops reading a directory the user left, and the replacement starts only when that worker
    /// has exited. No second worker is ever started beside it.
    fn show_treemap_directory(
        &mut self,
        path: PathBuf,
        policy: TreemapListingPolicy,
        ctx: &egui::Context,
    ) {
        // An invalidation that happened while a worker was still running must survive this
        // navigation: if that worker's result is refused, the canvas still needs its replacement.
        let entry_refresh = self.treemap_state.pending_refresh;
        let decision =
            self.treemap_state
                .open_directory(&mut self.treemap_cache, path.clone(), policy);
        if self.treemap_job.is_some() {
            if decision == TreemapScanDecision::Reused {
                // The cached listing is what the user asked to see. The old worker still has to
                // exit, but the canvas is not waiting for it.
                self.treemap_pending = None;
                self.treemap_state.is_scanning = false;
            } else {
                self.treemap_pending = Some(path);
                self.treemap_state.pending_refresh = entry_refresh;
            }
            if let Some(job) = &self.treemap_job {
                job.cancellation.cancel();
            }
            return;
        }
        if decision == TreemapScanDecision::ScanRequired {
            self.start_treemap_scan(path, ctx);
        }
    }

    /// Adopt a finished walk and retain it for the rest of the session.
    ///
    /// The caller has already refused a walk from an older epoch, so a listing the cache still
    /// refuses here is one an invalidation made stale in between. That listing is neither retained
    /// nor painted, and no replacement is started from this path: the invalidation marked the
    /// canvas for a walk and `resume_treemap_refresh` is the only place that takes it.
    fn apply_treemap_listing(&mut self, epoch: u64, path: PathBuf, listing: TreemapListing) {
        let outcome = self
            .treemap_cache
            .store_walk(epoch, path.clone(), listing.clone());
        // A listing too wide to retain is still the walk of the directory on screen; the canvas
        // keeps its own reference for as long as it shows it.
        if outcome != TreemapStoreOutcome::StaleEpoch {
            self.treemap_state.adopt_listing(&path, listing);
        }
    }

    /// Drop both copies of a listing after a completed operation or restore: the session cache and
    /// the listing the canvas is showing, which the cache cannot reach.
    fn invalidate_treemap_listings(&mut self) {
        self.treemap_cache.invalidate();
        self.treemap_state.invalidate();
        // The walk in flight describes storage the completion may have changed. Ask it to stop
        // instead of letting it finish work whose result will be refused, and so an entry refresh
        // is not queued behind a long anchored enumeration.
        if let Some(job) = &self.treemap_job {
            job.cancellation.cancel();
        }
    }

    /// Update cached and visible Treemap listings in place when an operation cleanly removed
    /// exact entries with zero failures or skips; otherwise fail closed with full invalidation.
    ///
    /// Returns `true` when the visible canvas stayed valid without needing a disk re-walk.
    fn update_treemap_after_operation(&mut self, report: &OperationReport) -> bool {
        if self.treemap_job.is_some()
            || !report.succeeded()
            || report.skipped > 0
            || report.removed_entries.is_empty()
        {
            self.invalidate_treemap_listings();
            return false;
        }

        let trash_dir = tuxmaid_core::safety::dirs_home().map(|home| home.join(".Trash"));
        let mut canvas_deltas = HashMap::new();
        if self.treemap_state.has_scanned
            && !self.treemap_state.is_scanning
            && self.treemap_state.items.complete
            && !self.treemap_state.items.walk_failed
        {
            for record in &report.removed_entries {
                if record.path.parent() == Some(self.treemap_state.current_path.as_path()) {
                    let delta = self
                        .treemap_state
                        .items
                        .iter()
                        .find(|entry| entry.path == record.path)
                        .and_then(|entry| {
                            (entry.state == tuxmaid_core::analyzer::MeasurementState::Complete)
                                .then_some(entry.bytes)
                        });
                    canvas_deltas.insert(record.path.clone(), delta);
                }
            }
        }

        let resolved = self.treemap_cache.apply_removed_entries(
            &report.removed_entries,
            trash_dir.as_deref(),
            &canvas_deltas,
        );
        self.treemap_state.apply_removed_entries(
            &report.removed_entries,
            trash_dir.as_deref(),
            &resolved,
        )
    }

    /// Walk the Treemap directory again when the canvas is shown after an invalidation.
    ///
    /// The request is only taken while the tab is visible and no walk is running, so a mutation on
    /// another tab never starts a Treemap scan by itself and one entry starts one walk. This is also
    /// the only place a walk that predates an operation is replaced: taking the request is what
    /// spends the retry, so a refused stale result — success or failure — leaves one walk behind
    /// it instead of one per completion.
    fn resume_treemap_refresh(&mut self, ctx: &egui::Context) {
        if self.current_tab != NavTab::StorageTreemap || self.treemap_job.is_some() {
            return;
        }
        let Some(path) = self.treemap_state.take_entry_refresh() else {
            return;
        };
        self.show_treemap_directory(path, TreemapListingPolicy::RefreshFromDisk, ctx);
    }

    fn start_duplicate_scan(&mut self, ctx: &egui::Context) {
        if self.duplicates_state.is_scanning {
            return;
        }
        self.duplicates_state.is_scanning = true;
        self.invalidate_reviews_for("duplicates");
        let scan = self.scan_progress.begin(ScanScope::Duplicates);
        let generation = scan.generation();
        let paths = self.duplicates_state.search_paths.clone();
        let minimum = self.duplicates_state.min_size_bytes;
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(move || {
                DuplicateFinder::search(&paths, minimum, None, |processed, path, phase| {
                    // Prefix reads and full hashes each start a potentially slow I/O operation, so
                    // every callback replaces the strip instead of being sampled away.
                    scan.report(ScanProgress::new(
                        duplicate_stage(phase),
                        Some(path),
                        duplicate_processed(phase, processed),
                    ));
                })
            })
            .map_err(|_| "duplicate scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::DuplicatesScanned(generation, result));
        });
    }

    fn start_large_file_scan(&mut self, ctx: &egui::Context) {
        if self.large_files_state.is_scanning {
            return;
        }
        self.large_files_state.is_scanning = true;
        self.invalidate_reviews_for("large-files");
        let scan = self.scan_progress.begin(ScanScope::LargeFiles);
        let generation = scan.generation();
        let paths = self.large_files_state.search_paths.clone();
        let minimum = self.large_files_state.min_size_bytes;
        let older = self.large_files_state.older_than_days;
        self.spawn(ctx, move |tx| {
            let mut throttle = ProgressThrottle::new(PROGRESS_MIN_INTERVAL);
            let result = std::panic::catch_unwind(move || {
                LargeOldFileScanner::scan(&paths, minimum, older, None, |scanned, path| {
                    if let Some(update) = throttle.accept(
                        ScanScope::LargeFiles.initial_stage(),
                        Some(path),
                        Some(scanned as u64),
                    ) {
                        scan.report(update);
                    }
                })
            })
            .map_err(|_| "large file scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::LargeFilesScanned(generation, result));
        });
    }

    fn start_downloads_scan(&mut self, min_age_days: u64, ctx: &egui::Context) {
        if self.downloads_state.is_scanning {
            return;
        }
        self.downloads_state.is_scanning = true;
        self.invalidate_reviews_for("downloads");
        let generation = self.scan_progress.begin(ScanScope::Downloads).generation();
        self.spawn(ctx, move |tx| {
            let result =
                std::panic::catch_unwind(|| SmartDownloadsScanner::scan(min_age_days, None))
                    .map_err(|_| "Downloads scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::DownloadsScanned(generation, result));
        });
    }

    fn start_disk_stats_probe(&self, ctx: &egui::Context) {
        self.spawn(ctx, |tx| {
            let stats = std::panic::catch_unwind(|| statvfs_disk_info(Path::new("/")))
                .ok()
                .flatten();
            let _ = tx.send(WorkerMessage::DiskStatsLoaded(stats));
        });
    }

    fn start_browser_scan(&mut self, ctx: &egui::Context) {
        if self.browser_state.is_scanning {
            return;
        }
        self.browser_state.is_scanning = true;
        self.invalidate_reviews_for("browser");
        let generation = self
            .scan_progress
            .begin(ScanScope::BrowserPrivacy)
            .generation();
        self.spawn(ctx, move |tx| {
            let result = std::panic::catch_unwind(BrowserStorageInspector::inspect)
                .map_err(|_| "browser storage scanner panicked".to_string());
            let _ = tx.send(WorkerMessage::BrowserScanned(generation, result));
        });
    }

    fn start_history_load(&mut self, ctx: &egui::Context) {
        self.history_state.is_loading = true;
        self.invalidate_reviews_for("restore");
        self.spawn(ctx, |tx| {
            let result = std::panic::catch_unwind(|| {
                let logger = tuxmaid_core::reporting::AuditLogger::default();
                let operations = logger.read_history(200);
                let restorable = tuxmaid_core::recovery::RecoveryCenter::list_restorable(200);
                (operations, restorable)
            })
            .map_err(|_| "history worker panicked".to_string());
            let _ = tx.send(WorkerMessage::HistoryLoaded(result));
        });
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        let mut received = false;
        let mut treemap_rows_changed = false;
        let mut processed = 0usize;
        while processed < MAX_WORKER_MESSAGES_PER_FRAME {
            let message = match self.worker_rx.try_recv() {
                Ok(message) => message,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            };
            received = true;
            processed += 1;
            match message {
                WorkerMessage::CleanScanned(generation, result) => {
                    if !self.scan_progress.finish(ScanScope::SmartClean, generation) {
                        continue;
                    }
                    self.smart_clean_state.is_scanning = false;
                    match result {
                        Ok(scan) => {
                            if scan.is_complete() {
                                self.smart_clean_state.selected_ids = rescan_selection(
                                    &scan.items,
                                    &self.smart_clean_state.items,
                                    &self.smart_clean_state.selected_ids,
                                    self.smart_clean_state.has_scanned,
                                );
                                self.smart_clean_state.has_scanned = true;
                                self.smart_clean_state.items = scan.items;
                            } else {
                                self.smart_clean_state.has_scanned = true;
                                self.smart_clean_state.items.clear();
                                self.smart_clean_state.selected_ids.clear();
                                self.set_error(format!(
                                    "{} {}",
                                    self.t("Scan failed."),
                                    scan.issues.join("; ")
                                ));
                            }
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::DiskStatsLoaded(stats) => {
                    self.sidebar_disk = stats.map(|s| SidebarDiskSummary {
                        used_bytes: s.total_bytes.saturating_sub(s.available_bytes),
                        total_bytes: s.total_bytes,
                        available_bytes: s.available_bytes,
                    });
                }
                WorkerMessage::PurgeScanned(generation, result) => {
                    if !self
                        .scan_progress
                        .finish(ScanScope::ProjectPurge, generation)
                    {
                        continue;
                    }
                    self.project_purge_state.is_scanning = false;
                    match result {
                        Ok(artifacts) => {
                            self.project_purge_state.artifacts = artifacts;
                            self.project_purge_state.selected_paths.clear();
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::DeveloperScanned(generation, result) => {
                    if !self
                        .scan_progress
                        .finish(ScanScope::DeveloperStorage, generation)
                    {
                        continue;
                    }
                    self.developer_state.is_scanning = false;
                    match result {
                        Ok(sections) => {
                            self.developer_state.has_scanned = true;
                            self.developer_state.sections = sections;
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::ManagedStorageRead(managed) => {
                    self.developer_state.managed = Some(managed);
                }
                WorkerMessage::MemorySampled(Ok(processes)) => {
                    self.memory_state.is_refreshing = false;
                    self.memory_state.has_loaded = true;
                    self.memory_state.processes = processes;
                }
                WorkerMessage::MemorySampled(Err(error)) => {
                    self.memory_state.is_refreshing = false;
                    self.set_error(error);
                }
                WorkerMessage::MemoryIconLoaded {
                    bundle_path,
                    pixels,
                } => {
                    self.memory_state.icons.store(&bundle_path, pixels);
                }
                WorkerMessage::MemoryIconsLoaded(icons) => {
                    for (bundle_path, pixels) in icons {
                        self.memory_state.icons.store(&bundle_path, pixels);
                    }
                }
                WorkerMessage::TreemapUpdated {
                    generation,
                    path,
                    epoch,
                    update,
                } => {
                    // An update is current only while the worker that sent it is still the one
                    // measuring the directory on screen, in the cache epoch it started in. A
                    // navigation, an operation or a newer walk makes every later message stale.
                    let current = epoch == self.treemap_cache.epoch()
                        && self.treemap_state.current_path == path
                        && self
                            .scan_progress
                            .active(ScanScope::Treemap)
                            .is_some_and(|active| active.generation == generation);
                    let running = current
                        && self.treemap_job.as_ref().is_some_and(|job| {
                            job.generation == generation
                                && job.path == path
                                && !job.cancellation.is_cancelled()
                        });
                    match update {
                        TreemapUpdate::Listed(listing) => {
                            if running {
                                self.treemap_state.adopt_progress_listing(&path, listing);
                            }
                        }
                        TreemapUpdate::Measured(updates) => {
                            if running && self.treemap_state.apply_measurements(&path, &updates) {
                                treemap_rows_changed = true;
                            }
                        }
                        TreemapUpdate::Finished(result) => {
                            if !self.scan_progress.finish(ScanScope::Treemap, generation) {
                                continue;
                            }
                            let job = self.treemap_job.take();
                            let cancelled = job.as_ref().is_some_and(|job| {
                                job.generation == generation
                                    && job.path == path
                                    && job.cancellation.is_cancelled()
                            });
                            self.treemap_state.is_scanning = false;
                            // A walk that started before a completed operation described storage
                            // that operation changed, and a cancelled walk described a directory
                            // the user left: neither is painted, retained or reported.
                            if current && !cancelled {
                                match result {
                                    Ok(listing) => {
                                        self.apply_treemap_listing(epoch, path.clone(), listing)
                                    }
                                    Err(error) => {
                                        // The failure disproves what the session retained for
                                        // this directory, so the exact listing is dropped instead
                                        // of being served again from the breadcrumbs. A terminal
                                        // failure also settles the rows the canvas is showing: no
                                        // row can still claim it is measuring after the walk that
                                        // would have measured it has stopped, and a listing with
                                        // no pending row is marked partial too.
                                        self.treemap_cache.evict(&path);
                                        self.treemap_state.settle_failure();
                                        self.set_error(error);
                                    }
                                }
                            }
                            // The latest destination of a navigation interrupted this worker. It
                            // is spent once, and only while the epoch it belongs to is current.
                            if let Some(next) = self.treemap_pending.take() {
                                if next == self.treemap_state.current_path
                                    && epoch == self.treemap_cache.epoch()
                                {
                                    self.start_treemap_scan(next, ctx);
                                }
                            }
                        }
                    }
                }
                WorkerMessage::DuplicatesScanned(generation, result) => {
                    if !self.scan_progress.finish(ScanScope::Duplicates, generation) {
                        continue;
                    }
                    self.duplicates_state.is_scanning = false;
                    match result {
                        Ok(search) => {
                            self.duplicates_state.has_scanned = true;
                            self.duplicates_state.skipped_changed = search.skipped_changed;
                            self.duplicates_state.skipped_unreadable = search.skipped_unreadable;
                            self.duplicates_state.groups = search.groups;
                            self.duplicates_state.selected_paths.clear();
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::LargeFilesScanned(generation, result) => {
                    if !self.scan_progress.finish(ScanScope::LargeFiles, generation) {
                        continue;
                    }
                    self.large_files_state.is_scanning = false;
                    match result {
                        Ok(files) => {
                            self.large_files_state.has_scanned = true;
                            self.large_files_state.files = files;
                            self.large_files_state.selected_paths.clear();
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::DownloadsScanned(generation, result) => {
                    if !self.scan_progress.finish(ScanScope::Downloads, generation) {
                        continue;
                    }
                    self.downloads_state.is_scanning = false;
                    match result {
                        Ok(report) => {
                            self.downloads_state.report = Some(report);
                            self.downloads_state.selected_paths.clear();
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::BrowserScanned(generation, result) => {
                    if !self
                        .scan_progress
                        .finish(ScanScope::BrowserPrivacy, generation)
                    {
                        continue;
                    }
                    self.browser_state.is_scanning = false;
                    match result {
                        Ok(reports) => {
                            self.browser_state.reports = reports;
                            self.browser_state.selected_cache_paths.clear();
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::ServicesLoaded(scope, result) => {
                    if scope != self.services_state.scope {
                        continue;
                    }
                    self.services_state.loading = false;
                    match result {
                        Ok(rows) => {
                            self.services_state.rows = rows;
                            self.services_state.error = None;
                        }
                        Err(error) => self.services_state.error = Some(error),
                    }
                }
                WorkerMessage::ServiceDetailsLoaded(unit, result) => {
                    if self.services_state.selected.as_deref() != Some(unit.as_str()) {
                        continue;
                    }
                    self.services_state.details_loading = false;
                    match result {
                        Ok(details) => self.services_state.details = Some(*details),
                        Err(error) => {
                            self.services_state.details = None;
                            self.set_error(error);
                        }
                    }
                }
                WorkerMessage::ServiceJournalLoaded(unit, result) => {
                    if self.services_state.selected.as_deref() != Some(unit.as_str()) {
                        continue;
                    }
                    self.services_state.journal_loading = false;
                    match result {
                        Ok(text) => self.services_state.journal = Some(text),
                        Err(error) => self.services_state.journal = Some(error),
                    }
                }
                WorkerMessage::ReviewStaged(staged) => self.open_review(*staged, false),
                WorkerMessage::ReviewPrepared { id, staged } => self.review_prepared(id, *staged),
                WorkerMessage::StartupLoaded(entries) => {
                    self.startup_state.loading = false;
                    self.startup_state.loaded = true;
                    self.startup_state.entries = entries;
                }
                WorkerMessage::UpdatesLoaded(updates) => {
                    self.packages_state.updates_loading = false;
                    self.packages_state.updates = Some(updates);
                }
                WorkerMessage::AppsLoaded(apps) => {
                    self.packages_state.apps_loading = false;
                    self.packages_state.apps = Some(apps);
                }
                WorkerMessage::PackageDetailsLoaded(manager, name, details) => {
                    // A slower answer for a package no longer selected is dropped.
                    if self.packages_state.details_for.as_ref() == Some(&(manager, name)) {
                        self.packages_state.details = Some(details);
                    }
                }
                WorkerMessage::RepositoriesLoaded(repositories) => {
                    self.packages_state.repositories_loading = false;
                    self.packages_state.repositories = Some(repositories);
                }
                WorkerMessage::SnapshotsLoaded(result) => {
                    self.snapshots_state.loading = false;
                    self.snapshots_state.inventory = Some(result);
                }
                WorkerMessage::HostsLoaded(text, backups) => {
                    self.hosts_state.set_loaded(text, backups);
                }
                WorkerMessage::PackagesLoaded(inventories) => {
                    self.packages_state.loading = false;
                    self.packages_state.loaded = true;
                    self.packages_state.inventories = inventories;
                }
                WorkerMessage::MonitorSampled(result) => {
                    self.monitor_state.sampling = false;
                    match result {
                        Ok(live) => self.monitor_state.apply_live(*live),
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::GpuSampled(statuses) => self.monitor_state.apply_gpus(statuses),
                WorkerMessage::HardwareLoaded(result) => {
                    self.monitor_state.hardware_loading = false;
                    match result {
                        Ok(info) => self.monitor_state.hardware = Some(*info),
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::HistoryLoaded(result) => {
                    self.history_state.is_loading = false;
                    match result {
                        Ok((operations, restorable)) => {
                            self.history_state.operations = operations;
                            self.history_state.restorable = restorable;
                        }
                        Err(error) => self.set_error(error),
                    }
                }
                WorkerMessage::OperationFinished(result) => {
                    self.review_modal.is_executing = false;
                    self.review_modal.staged = None;
                    self.review_modal.staged_at = None;
                    self.start_disk_stats_probe(ctx);
                    let active_scope = self.active_operation_scope.take();
                    match result {
                        Ok(report) => {
                            let treemap_patched = self.update_treemap_after_operation(&report);
                            if report.scope == "restore" {
                                // A restore put a directory entry back: every listing that
                                // predates it may describe storage that has changed.
                                self.invalidate_treemap_listings();
                            }
                            self.clear_selection_for_scope(&report.scope);
                            self.mark_history_stale(ctx);
                            if report.scope == "hosts" {
                                self.hosts_state.keep_draft_on_reload =
                                    report.failed > 0 || report.skipped > 0 || report.partial > 0;
                            }
                            let message = operation_result_message(&report, self.language);
                            let problem =
                                report.failed > 0 || report.skipped > 0 || report.partial > 0;
                            if report.scope == "clean" {
                                let line = message.lines().next().unwrap_or_default();
                                self.smart_clean_state.last_result =
                                    Some((line.to_string(), problem));
                            }
                            let kind = if report.failed > 0 || report.skipped > 0 {
                                crate::banners::BannerKind::Failure
                            } else if report.partial > 0 {
                                crate::banners::BannerKind::Partial
                            } else {
                                crate::banners::BannerKind::Success
                            };
                            self.banners.push(crate::banners::Banner {
                                tab: if problem {
                                    Some(self.current_tab)
                                } else {
                                    tab_for_scope(&report.scope)
                                },
                                message,
                                kind,
                            });
                            if !(report.scope == "analyzer" && treemap_patched) {
                                self.refresh_after_operation(&report.scope, ctx);
                            }
                        }
                        Err(error) => {
                            self.invalidate_treemap_listings();
                            self.mark_history_stale(ctx);
                            if active_scope.as_deref() == Some("hosts") {
                                self.hosts_state.keep_draft_on_reload = true;
                            }
                            if active_scope.as_deref() == Some("clean") {
                                self.smart_clean_state.last_result = Some((
                                    format!(
                                        "{}: {}",
                                        self.t("Cleanup not completed"),
                                        crate::localize::localized(&error, self.language)
                                            .lines()
                                            .next()
                                            .unwrap_or_default()
                                    ),
                                    true,
                                ));
                            }
                            self.set_error(error);
                            if let Some(scope) = active_scope {
                                self.refresh_after_operation(&scope, ctx);
                            }
                        }
                    }
                }
            }
        }
        if treemap_rows_changed {
            // Rows are matched by path while they arrive, so the canvas can be re-ranked once for
            // the whole batch instead of once per row.
            self.treemap_state.sort_listing();
        }
        if received {
            // A budgeted drain that stopped with messages still queued must be picked up on the
            // next frame even when no worker thread is left to request it.
            ctx.request_repaint();
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // While a review is open nothing behind it may change: no tab switch and no rescan that
        // would replace the items the review was built from.
        if self.review_modal.staged.is_some() || self.preparing_review.is_some() {
            return;
        }
        let shortcut_tabs = [
            NavTab::SmartClean,
            NavTab::ProjectPurge,
            NavTab::DeveloperStorage,
            NavTab::MemoryManagement,
            NavTab::StorageTreemap,
            NavTab::DuplicateFinder,
            NavTab::LargeFiles,
            NavTab::SmartDownloads,
            NavTab::BrowserPrivacy,
        ];
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ];
        for (tab, key) in shortcut_tabs.into_iter().zip(keys) {
            if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, key)) {
                self.current_tab = tab;
            }
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Comma)) {
            self.current_tab = NavTab::Settings;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::R)) {
            self.refresh_current(ctx);
        }
    }

    fn refresh_current(&mut self, ctx: &egui::Context) {
        let busy = match self.current_tab {
            NavTab::Dashboard | NavTab::SystemMonitor => self.monitor_state.sampling,
            NavTab::Hardware => self.monitor_state.hardware_loading,
            NavTab::SmartClean => self.smart_clean_state.is_scanning,
            NavTab::ProjectPurge => self.project_purge_state.is_scanning,
            NavTab::DeveloperStorage => self.developer_state.is_scanning,
            NavTab::MemoryManagement => self.memory_state.is_refreshing,
            NavTab::StorageTreemap => self.treemap_state.is_scanning,
            NavTab::DuplicateFinder => self.duplicates_state.is_scanning,
            NavTab::LargeFiles => self.large_files_state.is_scanning,
            NavTab::SmartDownloads => self.downloads_state.is_scanning,
            NavTab::BrowserPrivacy => self.browser_state.is_scanning,
            NavTab::History => self.history_state.is_loading,
            NavTab::Services => self.services_state.loading,
            NavTab::Startup => self.startup_state.loading,
            NavTab::Packages => self.packages_state.loading,
            NavTab::Hosts => self.hosts_state.loading,
            NavTab::Snapshots => self.snapshots_state.loading,
            NavTab::Settings => false,
        };
        if busy {
            return;
        }
        match self.current_tab {
            NavTab::Dashboard | NavTab::SystemMonitor => {
                self.monitor_state.last_sample = None;
                self.monitor_state.last_gpu_sample = None;
            }
            NavTab::Hardware => self.start_hardware_load(ctx),
            NavTab::SmartClean => self.start_clean_scan(ctx),
            NavTab::ProjectPurge => {
                let paths = self.project_purge_state.search_paths.clone();
                self.start_purge_scan(paths, ctx);
            }
            NavTab::DeveloperStorage => self.start_developer_scan(ctx),
            NavTab::MemoryManagement => self.start_memory_refresh(ctx),
            NavTab::StorageTreemap => {
                let path = self.treemap_state.current_path.clone();
                self.show_treemap_directory(path, TreemapListingPolicy::RefreshFromDisk, ctx);
            }
            NavTab::DuplicateFinder => self.start_duplicate_scan(ctx),
            NavTab::LargeFiles => self.start_large_file_scan(ctx),
            NavTab::SmartDownloads => {
                self.start_downloads_scan(self.downloads_state.min_age_days, ctx)
            }
            NavTab::BrowserPrivacy => self.start_browser_scan(ctx),
            NavTab::History => self.start_history_load(ctx),
            NavTab::Services => self.start_services_load(ctx),
            NavTab::Startup => self.start_startup_load(ctx),
            NavTab::Packages => self.start_packages_load(ctx),
            NavTab::Hosts => self.start_hosts_load(ctx),
            // Reading snapshots asks for a password, so it never starts by itself.
            NavTab::Snapshots => {}
            NavTab::Settings => {}
        }
    }

    /// History lists every operation; after any of them its page reloads the next time it is
    /// shown (at once when it is the visible page). Nothing polls the disk.
    fn mark_history_stale(&mut self, ctx: &egui::Context) {
        self.auto_started.remove(&NavTab::History);
        if self.current_tab == NavTab::History {
            self.auto_started.insert(NavTab::History);
            self.start_history_load(ctx);
        }
    }

    fn refresh_after_operation(&mut self, scope: &str, ctx: &egui::Context) {
        match (scope, self.current_tab) {
            ("clean", NavTab::SmartClean) => self.start_clean_scan(ctx),
            ("purge", NavTab::ProjectPurge) => {
                let paths = self.project_purge_state.search_paths.clone();
                self.start_purge_scan(paths, ctx)
            }
            ("developer", NavTab::DeveloperStorage) => self.start_developer_scan(ctx),
            ("memory", NavTab::MemoryManagement) => self.start_memory_refresh(ctx),
            ("analyzer", NavTab::StorageTreemap) => {
                let path = self.treemap_state.current_path.clone();
                self.show_treemap_directory(path, TreemapListingPolicy::RefreshFromDisk, ctx)
            }
            ("duplicates", NavTab::DuplicateFinder) => self.start_duplicate_scan(ctx),
            ("large-files", NavTab::LargeFiles) => self.start_large_file_scan(ctx),
            ("downloads", NavTab::SmartDownloads) => {
                self.start_downloads_scan(self.downloads_state.min_age_days, ctx)
            }
            ("browser", NavTab::BrowserPrivacy) => self.start_browser_scan(ctx),
            ("smart", NavTab::Hardware) => self.start_hardware_load(ctx),
            ("hosts", NavTab::Hosts) => self.start_hosts_load(ctx),
            ("snapshots", NavTab::Snapshots) => self.start_snapshots_read(ctx),
            ("packages", NavTab::Packages) => self.start_packages_load(ctx),
            ("repositories", NavTab::Packages) => self.start_repositories_load(ctx),
            ("journal" | "docker", NavTab::DeveloperStorage) => self.start_developer_scan(ctx),
            ("startup", NavTab::Startup) => {
                self.startup_state.new_name.clear();
                self.startup_state.new_exec.clear();
                self.start_startup_load(ctx);
            }
            ("services", NavTab::Services) => {
                self.start_services_load(ctx);
                if let Some(unit) = self.services_state.selected.clone() {
                    self.start_service_details(unit, ctx);
                }
            }
            _ => {}
        }
    }

    fn maybe_start_initial_scan(&mut self, ctx: &egui::Context) {
        if !self.disk_stats_loaded {
            self.disk_stats_loaded = true;
            self.start_disk_stats_probe(ctx);
        }
        if !self.auto_started.insert(self.current_tab) {
            return;
        }
        match self.current_tab {
            NavTab::SmartClean => self.start_clean_scan(ctx),
            NavTab::DeveloperStorage => self.start_developer_scan(ctx),
            NavTab::MemoryManagement => self.start_memory_refresh(ctx),
            NavTab::BrowserPrivacy => self.start_browser_scan(ctx),
            NavTab::History => self.start_history_load(ctx),
            NavTab::Services => self.start_services_load(ctx),
            NavTab::Startup => self.start_startup_load(ctx),
            NavTab::Packages => self.start_packages_load(ctx),
            NavTab::Hosts => self.start_hosts_load(ctx),
            _ => {}
        }
    }

    fn handle_smart_clean_action(&mut self, action: SmartCleanAction, ctx: &egui::Context) {
        match action {
            SmartCleanAction::None => {}
            SmartCleanAction::TriggerScan { .. } => self.start_clean_scan(ctx),
            SmartCleanAction::StageClean(items) => {
                if !self.refuse_while_scanning(self.smart_clean_state.is_scanning) {
                    self.prepare_review(ctx, "clean", move |service| service.stage_clean(items))
                }
            }
        }
    }

    fn handle_project_purge_action(&mut self, action: ProjectPurgeAction, ctx: &egui::Context) {
        match action {
            ProjectPurgeAction::None => {}
            ProjectPurgeAction::TriggerScan(paths) => self.start_purge_scan(paths, ctx),
            ProjectPurgeAction::StagePurge(artifacts) => {
                if !self.refuse_while_scanning(self.project_purge_state.is_scanning) {
                    self.open_review(OperationService::default().stage_purge(artifacts), false)
                }
            }
        }
    }

    fn handle_developer_action(&mut self, action: DeveloperStorageAction, ctx: &egui::Context) {
        match action {
            DeveloperStorageAction::None => {}
            DeveloperStorageAction::TriggerScan => self.start_developer_scan(ctx),
            DeveloperStorageAction::StageClean(section) => {
                self.prepare_review(ctx, "developer", move |service| {
                    service.stage_developer_clean(section)
                })
            }
            // Both ask a tool for its current state first, so they stage on a worker.
            DeveloperStorageAction::StageJournalVacuum(max_bytes) => {
                self.spawn(ctx, move |tx| {
                    let staged = std::panic::catch_unwind(|| {
                        OperationService::default().stage_journal_vacuum(max_bytes)
                    })
                    .unwrap_or_else(|_| Err("journal staging panicked".into()));
                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                });
            }
            DeveloperStorageAction::StageDockerBuildCache => {
                self.spawn(ctx, |tx| {
                    let staged = std::panic::catch_unwind(|| {
                        OperationService::default().stage_docker_build_cache()
                    })
                    .unwrap_or_else(|_| Err("Docker staging panicked".into()));
                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                });
            }
        }
    }

    fn handle_memory_action(&mut self, action: MemoryAction, ctx: &egui::Context) {
        match action {
            MemoryAction::None => {}
            MemoryAction::Refresh => self.start_memory_refresh(ctx),
            MemoryAction::StageTerminate { process, force } => self.open_review(
                OperationService::default().stage_process(*process, force),
                false,
            ),
            MemoryAction::LoadIcon { bundle_path } => {
                self.spawn(ctx, move |tx| {
                    let pixels = std::panic::catch_unwind(|| {
                        crate::app_icons::read_bundle_icon(&bundle_path)
                    })
                    .ok()
                    .flatten();
                    let _ = tx.send(WorkerMessage::MemoryIconLoaded {
                        bundle_path,
                        pixels,
                    });
                });
            }
            MemoryAction::LoadIcons { bundle_paths } => {
                self.spawn(ctx, move |tx| {
                    let icons = bundle_paths
                        .into_iter()
                        .map(|bundle_path| {
                            let pixels = std::panic::catch_unwind(|| {
                                crate::app_icons::read_bundle_icon(&bundle_path)
                            })
                            .ok()
                            .flatten();
                            (bundle_path, pixels)
                        })
                        .collect();
                    let _ = tx.send(WorkerMessage::MemoryIconsLoaded(icons));
                });
            }
        }
    }

    /// Apply a Treemap action as if the canvas had returned it: the same path a click takes. Used
    /// by the developer performance harness (`examples/treemap_perf.rs`) to drive navigation.
    pub fn apply_treemap_action(&mut self, action: TreemapAction, ctx: &egui::Context) {
        self.handle_treemap_action(action, ctx);
    }

    fn handle_treemap_action(&mut self, action: TreemapAction, ctx: &egui::Context) {
        match action {
            TreemapAction::None => {}
            TreemapAction::Navigate(path) => {
                self.show_treemap_directory(path, TreemapListingPolicy::ReuseSession, ctx)
            }
            TreemapAction::TriggerScan(path) => {
                self.show_treemap_directory(path, TreemapListingPolicy::RefreshFromDisk, ctx)
            }
            TreemapAction::ShowInFolder(path) => {
                // Opens the containing folder in the user's file manager. The folder is passed as
                // one argument vector element to `xdg-open`; nothing goes through a shell.
                let folder = if path.is_dir() {
                    Some(path)
                } else {
                    path.parent().map(Path::to_path_buf)
                };
                if let Some(folder) = folder {
                    self.spawn(ctx, move |_| {
                        if let Some(spec) = tuxmaid_linux::command::CommandSpec::system("xdg-open")
                        {
                            let _ = tuxmaid_linux::command::run(
                                &spec.arg(folder).timeout(Duration::from_secs(10)),
                            );
                        }
                    });
                }
            }
            TreemapAction::StageTrash(path) => self.open_review(
                OperationService::default()
                    .stage_trash(tuxmaid_core::operations::TrashSource::Analyzer, vec![path]),
                false,
            ),
        }
    }

    fn handle_duplicates_action(&mut self, action: DuplicateAction, ctx: &egui::Context) {
        match action {
            DuplicateAction::None => {}
            DuplicateAction::TriggerScan { .. } => self.start_duplicate_scan(ctx),
            DuplicateAction::StageTrash { groups, selected } => {
                if !self.refuse_while_scanning(self.duplicates_state.is_scanning) {
                    self.open_review(
                        OperationService::default().stage_duplicate_trash(&groups, selected),
                        false,
                    )
                }
            }
        }
    }

    fn handle_large_files_action(&mut self, action: LargeFilesAction, ctx: &egui::Context) {
        match action {
            LargeFilesAction::None => {}
            LargeFilesAction::TriggerScan { .. } => self.start_large_file_scan(ctx),
            LargeFilesAction::StageTrash(paths) => {
                if !self.refuse_while_scanning(self.large_files_state.is_scanning) {
                    self.open_review(
                        OperationService::default()
                            .stage_trash(tuxmaid_core::operations::TrashSource::LargeFile, paths),
                        false,
                    )
                }
            }
        }
    }

    fn handle_downloads_action(&mut self, action: SmartDownloadsAction, ctx: &egui::Context) {
        match action {
            SmartDownloadsAction::None => {}
            SmartDownloadsAction::TriggerScan(days) => self.start_downloads_scan(days, ctx),
            SmartDownloadsAction::StageTrash(paths) => {
                if !self.refuse_while_scanning(self.downloads_state.is_scanning) {
                    self.open_review(
                        OperationService::default()
                            .stage_trash(tuxmaid_core::operations::TrashSource::Download, paths),
                        false,
                    )
                }
            }
        }
    }

    fn handle_browser_action(&mut self, action: BrowserPrivacyAction, ctx: &egui::Context) {
        match action {
            BrowserPrivacyAction::None => {}
            BrowserPrivacyAction::Refresh => self.start_browser_scan(ctx),
            BrowserPrivacyAction::StageClean(paths) => {
                if !self.refuse_while_scanning(self.browser_state.is_scanning) {
                    self.prepare_review(ctx, "browser", move |service| {
                        service.stage_browser_caches(paths)
                    })
                }
            }
        }
    }

    fn handle_history_action(&mut self, action: HistoryAction, ctx: &egui::Context) {
        match action {
            HistoryAction::None => {}
            HistoryAction::Refresh => self.start_history_load(ctx),
            HistoryAction::Restore {
                trash_path,
                original_path,
            } => self.open_review(
                OperationService::default().stage_restore(trash_path, original_path),
                false,
            ),
        }
    }

    fn handle_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::None => {}
            SettingsAction::AddWhitelistRule(rule) => match self.config.add_rule(&rule) {
                Ok(()) => {
                    self.settings_state.whitelist_rules =
                        self.config.patterns(false).unwrap_or_default();
                    self.settings_state.whitelist_error = None;
                }
                Err(error) => self.settings_state.whitelist_error = Some(error.to_string()),
            },
            SettingsAction::RemoveWhitelistRule(rule) => match self.config.remove_rule(&rule) {
                Ok(()) => {
                    self.settings_state.whitelist_rules =
                        self.config.patterns(false).unwrap_or_default();
                    self.settings_state.whitelist_error = None;
                }
                Err(error) => self.settings_state.whitelist_error = Some(error.to_string()),
            },
        }
    }

    fn handle_modal_action(&mut self, modal_action: ModalAction, ctx: &egui::Context) {
        match modal_action {
            ModalAction::None => {}
            ModalAction::Cancel => {
                if !self.review_modal.is_executing {
                    if self
                        .review_modal
                        .staged
                        .as_ref()
                        .is_some_and(|staged| staged.scope() == "clean")
                    {
                        self.smart_clean_state.last_result = Some((
                            self.t("Review cancelled. Nothing was deleted.").to_string(),
                            false,
                        ));
                    }
                    self.review_modal.staged = None;
                    self.review_modal.staged_at = None;
                    self.review_modal.allow_extra_opt_in = false;
                }
            }
            ModalAction::Confirm { allow_extra } => {
                let Some(staged) = self.review_modal.staged.clone() else {
                    return;
                };
                self.review_modal.is_executing = true;
                self.active_operation_scope = Some(staged.scope().to_string());
                self.spawn(ctx, move |tx| {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        OperationService::default().execute(staged, allow_extra)
                    }))
                    .unwrap_or_else(|_| Err("operation worker panicked".into()));
                    let _ = tx.send(WorkerMessage::OperationFinished(result));
                });
            }
        }
    }
}

const ANOTHER_REVIEW_OPEN: &str =
    "Another review is open or running. Finish or cancel it, then try again.";

/// How many skip or failure reasons the status banner lists before pointing to History.
const MAX_STATUS_DETAILS: usize = 4;

/// The result banner of a finished operation: headline, sizes, counts and the reasons.
/// Entries kept because they were added after the review are named only when there were some; a
/// partial result whose only problem was metadata cleanup does not mention kept entries.
/// The page whose operation reports `scope`, for its result banner.
fn tab_for_scope(scope: &str) -> Option<NavTab> {
    Some(match scope {
        "clean" => NavTab::SmartClean,
        "purge" => NavTab::ProjectPurge,
        "developer" | "journal" | "docker" => NavTab::DeveloperStorage,
        "analyzer" => NavTab::StorageTreemap,
        "duplicates" => NavTab::DuplicateFinder,
        "large-files" => NavTab::LargeFiles,
        "downloads" => NavTab::SmartDownloads,
        "browser" => NavTab::BrowserPrivacy,
        "memory" => NavTab::MemoryManagement,
        "restore" => NavTab::History,
        "services" => NavTab::Services,
        "startup" => NavTab::Startup,
        "packages" | "repositories" => NavTab::Packages,
        "hosts" => NavTab::Hosts,
        "snapshots" => NavTab::Snapshots,
        "smart" => NavTab::Hardware,
        _ => return None,
    })
}

/// The Smart Clean selection after a scan. The first scan of a profile proposes its safe items;
/// a rescan (after a cleanup, or the user's own) keeps only what the user still had selected and
/// still exists, and never selects an item it newly found. A scan gives its items new ids, so an
/// item is recognised by its category, label and path.
pub fn rescan_selection(
    items: &[tuxmaid_core::models::CleanupItem],
    previous_items: &[tuxmaid_core::models::CleanupItem],
    previous: &HashSet<String>,
    rescan: bool,
) -> HashSet<String> {
    let key = |item: &tuxmaid_core::models::CleanupItem| {
        (
            format!("{:?}", item.category),
            item.label.clone(),
            item.path.clone(),
        )
    };
    let kept: HashSet<_> = previous_items
        .iter()
        .filter(|item| previous.contains(&item.id))
        .map(key)
        .collect();
    items
        .iter()
        .filter(|item| {
            if rescan {
                kept.contains(&key(item))
            } else {
                item.risk == RiskLevel::Safe
            }
        })
        .map(|item| item.id.clone())
        .collect()
}

fn operation_result_message(report: &OperationReport, language: Language) -> String {
    let t = |key| translate(key, language);
    let headline = operation_headline(report);
    // The headline is a sentence; the figures after it are joined with " · ", so its full stop
    // goes. A size reclaimed is reported for cleanups (also when it is 0 B: a Trash move frees
    // nothing yet), never for a hosts edit, a service or a package change.
    let mut message = t(headline).trim_end_matches('.').to_string();
    // Moving to the Trash frees nothing yet, so a Trash move reports only what it moved.
    if report.reclaimed_bytes > 0
        || (tuxmaid_core::review::scope_reclaims_space(&report.scope) && report.trashed_bytes == 0)
    {
        message.push_str(&format!(
            " · {} {}",
            human_bytes(report.reclaimed_bytes),
            t("reclaimed")
        ));
    }
    if report.trashed_bytes > 0 {
        message.push_str(&format!(
            " · {} {}",
            human_bytes(report.trashed_bytes),
            t("moved to Trash")
        ));
    }
    if report.failed > 0 {
        message.push_str(&format!(" · {} {}", report.failed, t("Failed")));
    }
    if report.skipped > 0 {
        message.push_str(&format!(" · {} {}", report.skipped, t("Skipped")));
    }
    if report.kept_unreviewed > 0 {
        message.push_str(&format!(
            " · {} {}",
            report.kept_unreviewed,
            t("kept (added or changed after the review)")
        ));
    }
    // Every reason an item was skipped or failed is shown, not only the
    // counts, so a run that changed nothing never reads as a success.
    for detail in report.details.iter().take(MAX_STATUS_DETAILS) {
        message.push('\n');
        message.push_str(&crate::localize::localized(detail, language));
    }
    if report.details.len() > MAX_STATUS_DETAILS {
        message.push_str(&format!(
            "\n… {} {}",
            report.details.len() - MAX_STATUS_DETAILS,
            t("more in History")
        ));
    }
    message
}

/// The headline of a finished operation. A run that changed nothing because every item was
/// skipped or failed must not be announced as completed.
fn operation_headline(report: &OperationReport) -> &'static str {
    let changed = report.processed_bytes > 0
        || report.trashed_bytes > 0
        || report.reclaimed_bytes > 0
        || !report.removed_entries.is_empty()
        || report.scope == "memory"
        || report.scope == "services"
        || report.scope == "startup"
        || report.scope == "restore";
    if report.failed == 0 && report.skipped == 0 && report.partial == 0 {
        "Operation completed."
    } else if report.failed == 0 && report.skipped == 0 {
        // Everything reviewed was done; entries added after the review were kept.
        "Operation partially completed."
    } else if changed {
        "Operation finished with problems."
    } else {
        "Nothing was changed."
    }
}

impl eframe::App for TuxMaidGuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.run_frame(ui);
    }
}

impl TuxMaidGuiApp {
    /// One frame of the application. `eframe` calls it through `App::ui` with the root `Ui`;
    /// headless workflow tests call it directly inside `egui::Context::run_ui`, so they exercise
    /// exactly the code a user's clicks go through.
    pub fn run_frame(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        self.window_fit.tick(ctx);
        self.poll_workers(ctx);
        // Progress is a latest-value slot, not a message queue: the visible tab takes whatever
        // its worker published most recently on this tick. A worker therefore never wakes or
        // queues behind the render thread, and a burst of reports collapses to the newest state.
        self.scan_progress.take_visible(self.current_tab);
        self.tick_memory_sampling(ctx);
        self.tick_monitoring(ctx);
        self.theme_mode.apply(ctx);
        self.handle_shortcuts(ctx);
        self.logo.ensure_loaded(ctx);

        let previous_language = self.language;
        let previous_theme = self.theme_mode;
        let logo = self.logo.texture();

        let sidebar_compact = crate::layout::sidebar_is_compact(
            self.sidebar_compact_choice,
            ctx.content_rect().width(),
        );

        let mut toggle_sidebar = false;
        let content_padding = crate::layout::content_padding(ctx.content_rect().size());

        // The shared Pure shell: one top bar, a flat monochrome sidebar and the content column.
        egui::Panel::top("tuxmaid_topbar")
            .exact_size(metrics::HEADER_HEIGHT)
            .frame(
                egui::Frame::NONE
                    .fill(self.theme_mode.bg())
                    .inner_margin(egui::Margin::symmetric(content_padding.x as i8, 0)),
            )
            .show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        icon(ui, Icon::Shield, self.theme_mode.text_secondary(), 13.0);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.t("Local Processing"))
                                .size(text::META)
                                .color(self.theme_mode.text_secondary()),
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if crate::views::sidebar::sidebar_toggle(
                                ui,
                                &self.theme_mode,
                                sidebar_compact,
                                self.language,
                            ) {
                                toggle_sidebar = true;
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("TuxMaid")
                                    .size(text::META)
                                    .color(self.theme_mode.text_secondary()),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("/")
                                    .size(text::META)
                                    .color(self.theme_mode.text_secondary()),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(self.current_tab.title(self.language))
                                    .size(text::META)
                                    .strong()
                                    .color(self.theme_mode.text_primary()),
                            );
                        });
                    });
                });
                let line_y = ui.max_rect().bottom() - 0.5;
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    line_y,
                    Stroke::new(1.0_f32, self.theme_mode.separator_color()),
                );
            });

        if toggle_sidebar {
            self.sidebar_compact_choice = Some(!sidebar_compact);
        }

        egui::Panel::left("tuxmaid_sidebar")
            .resizable(false)
            .exact_size(if sidebar_compact {
                crate::views::sidebar::SIDEBAR_COMPACT_WIDTH
            } else {
                SIDEBAR_WIDTH
            })
            .frame(
                egui::Frame::NONE
                    .fill(self.theme_mode.sidebar_bg())
                    .inner_margin(egui::Margin::symmetric(
                        if sidebar_compact {
                            crate::views::sidebar::SIDEBAR_COMPACT_PADDING_X
                        } else {
                            crate::views::sidebar::SIDEBAR_PADDING_X
                        },
                        0,
                    )),
            )
            .show(root, |ui| {
                render_sidebar_with_status(
                    ui,
                    &mut self.current_tab,
                    self.language,
                    &mut self.theme_mode,
                    logo,
                    self.sidebar_disk.as_ref(),
                    sidebar_compact,
                );
            });

        // Sidebar and shortcuts may have just brought the user back to the canvas. An operation or
        // restore completed while it was off screen, so the directory it shows is walked again
        // before the frame paints rather than leaving pre-operation data or an empty canvas there.
        self.resume_treemap_refresh(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(self.theme_mode.bg()).inner_margin(
                egui::Margin::symmetric(
                    content_padding.x as i8,
                    content_padding.y as i8,
                ),
            ))
            .show(root, |ui| {
                let banners_top = ui.cursor().top();
                for (index, banner) in self.banners.for_tab(self.current_tab) {
                    if status_banner(
                        ui,
                        &self.theme_mode,
                        &banner.message,
                        banner.kind,
                        self.t("Dismiss"),
                    ) {
                        self.banners.dismiss(index);
                    }
                    ui.add_space(8.0);
                }
                let evicted = self.banners.evicted_warnings();
                if evicted > 0 {
                    let message = self
                        .t("{count} earlier warnings were removed to make room; History lists every operation.")
                        .replace("{count}", &evicted.to_string());
                    if status_banner(
                        ui,
                        &self.theme_mode,
                        &message,
                        crate::banners::BannerKind::Partial,
                        self.t("Dismiss"),
                    ) {
                        self.banners.clear_evicted();
                    }
                    ui.add_space(8.0);
                }
                let now = std::time::Instant::now();
                let holding_clicks = self.banner_settle.update(
                    self.current_tab,
                    ui.cursor().top() - banners_top,
                    now,
                );
                let page_rect = egui::Rect::from_min_max(
                    egui::pos2(ui.max_rect().left(), ui.cursor().top()),
                    ui.max_rect().max,
                );

                // The status banner above stays in view; the page below scrolls when the window
                // is smaller than the layout needs.
                // Each page keeps its own scroll position.
                crate::layout::scrollable_page(ui, self.current_tab, |ui| match self.current_tab {
                    NavTab::Dashboard => {
                        let reclaimable = ReclaimableSummary {
                            scanned: self.smart_clean_state.has_scanned
                                && !self.smart_clean_state.is_scanning,
                            scanning: self.smart_clean_state.is_scanning,
                            bytes: self
                                .smart_clean_state
                                .items
                                .iter()
                                .map(|item| item.estimated_bytes)
                                .sum(),
                            items: self.smart_clean_state.items.len(),
                        };
                        let action = render_dashboard_view(
                            ui,
                            &self.theme_mode,
                            &self.monitor_state,
                            &reclaimable,
                            self.language,
                        );
                        match action {
                            DashboardAction::None => {}
                            DashboardAction::Open(tab) => self.current_tab = tab,
                            DashboardAction::StartCleanScan => {
                                // The scan is read-only; its results wait in Smart Clean for review.
                                self.auto_started.insert(NavTab::SmartClean);
                                self.start_clean_scan(ctx);
                            }
                        }
                    }
                    NavTab::SystemMonitor => {
                        match render_monitor_view(
                            ui,
                            &self.theme_mode,
                            &self.monitor_state,
                            self.language,
                        ) {
                            MonitorAction::None => {}
                            MonitorAction::SetRefresh(rate) => self.monitor_state.refresh = rate,
                            MonitorAction::TogglePause => {
                                self.monitor_state.paused = !self.monitor_state.paused
                            }
                        }
                    }
                    NavTab::Hardware => {
                        match render_hardware_view(
                            ui,
                            &self.theme_mode,
                            &self.monitor_state,
                            self.language,
                        ) {
                            HardwareAction::None => {}
                            HardwareAction::Refresh => self.start_hardware_load(ctx),
                            HardwareAction::StartSelftest(path) => {
                                // Staging asks UDisks2 for the drive's state, so it runs on a
                                // worker like service staging.
                                self.spawn(ctx, move |tx| {
                                    let staged = std::panic::catch_unwind(|| {
                                        OperationService::default().stage_smart_selftest(&path)
                                    })
                                    .unwrap_or_else(|_| Err("self-test staging panicked".into()));
                                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                                });
                            }
                        }
                    }
                    NavTab::SmartClean => {
                        let action = render_smart_clean_view(
                            ui,
                            &self.theme_mode,
                            &mut self.smart_clean_state,
                            self.scan_progress.active(ScanScope::SmartClean),
                            self.language,
                        );
                        self.handle_smart_clean_action(action, ctx);
                    }
                    NavTab::ProjectPurge => {
                        let action = render_project_purge_view(
                            ui,
                            &self.theme_mode,
                            &mut self.project_purge_state,
                            self.scan_progress.active(ScanScope::ProjectPurge),
                            self.language,
                        );
                        self.handle_project_purge_action(action, ctx);
                    }
                    NavTab::DeveloperStorage => {
                        let action = render_developer_storage_view(
                            ui,
                            &self.theme_mode,
                            &mut self.developer_state,
                            self.scan_progress.active(ScanScope::DeveloperStorage),
                            self.language,
                        );
                        self.handle_developer_action(action, ctx);
                    }
                    NavTab::MemoryManagement => {
                        let action = render_memory_view(
                            ui,
                            &self.theme_mode,
                            &mut self.memory_state,
                            self.language,
                        );
                        self.handle_memory_action(action, ctx);
                    }
                    NavTab::StorageTreemap => {
                        let action = render_treemap_view(
                            ui,
                            &self.theme_mode,
                            &mut self.treemap_state,
                            self.scan_progress.active(ScanScope::Treemap),
                            self.language,
                        );
                        self.handle_treemap_action(action, ctx);
                    }
                    NavTab::DuplicateFinder => {
                        let action = render_duplicates_view(
                            ui,
                            &self.theme_mode,
                            &mut self.duplicates_state,
                            self.scan_progress.active(ScanScope::Duplicates),
                            self.language,
                        );
                        self.handle_duplicates_action(action, ctx);
                    }
                    NavTab::LargeFiles => {
                        let action = render_large_files_view(
                            ui,
                            &self.theme_mode,
                            &mut self.large_files_state,
                            self.scan_progress.active(ScanScope::LargeFiles),
                            self.language,
                        );
                        self.handle_large_files_action(action, ctx);
                    }
                    NavTab::SmartDownloads => {
                        let action = render_smart_downloads_view(
                            ui,
                            &self.theme_mode,
                            &mut self.downloads_state,
                            self.scan_progress.active(ScanScope::Downloads),
                            self.language,
                        );
                        self.handle_downloads_action(action, ctx);
                    }
                    NavTab::BrowserPrivacy => {
                        let action = render_browser_privacy_view(
                            ui,
                            &self.theme_mode,
                            &mut self.browser_state,
                            self.scan_progress.active(ScanScope::BrowserPrivacy),
                            self.language,
                        );
                        self.handle_browser_action(action, ctx);
                    }
                    NavTab::History => {
                        let action = render_history_view(
                            ui,
                            &self.theme_mode,
                            &mut self.history_state,
                            self.language,
                        );
                        self.handle_history_action(action, ctx);
                    }
                    NavTab::Services => {
                        let action = render_services_view(
                            ui,
                            &self.theme_mode,
                            &mut self.services_state,
                            self.language,
                        );
                        self.handle_services_action(action, ctx);
                    }
                    NavTab::Startup => {
                        let action = render_startup_view(
                            ui,
                            &self.theme_mode,
                            &mut self.startup_state,
                            self.language,
                        );
                        self.handle_startup_action(action, ctx);
                    }
                    NavTab::Packages => {
                        match render_packages_view(
                            ui,
                            &self.theme_mode,
                            &mut self.packages_state,
                            self.language,
                        ) {
                            PackagesAction::None => {}
                            PackagesAction::LoadUpdates => {
                                self.packages_state.updates_loading = true;
                                self.packages_state.updates = None;
                                self.spawn(ctx, |tx| {
                                    let updates = std::panic::catch_unwind(|| {
                                        tuxmaid_linux::packages::detect()
                                            .into_iter()
                                            .map(|m| {
                                                (
                                                    m,
                                                    tuxmaid_linux::package_details::available_updates(m),
                                                )
                                            })
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                    let _ = tx.send(WorkerMessage::UpdatesLoaded(updates));
                                });
                            }
                            PackagesAction::LoadApps => {
                                self.packages_state.apps_loading = true;
                                self.spawn(ctx, |tx| {
                                    use tuxmaid_linux::command::find_program;
                                    use tuxmaid_linux::package_details::{flatpak_list, snap_list};
                                    let apps = std::panic::catch_unwind(|| {
                                        crate::views::packages::AppInventories {
                                            flatpak: find_program("flatpak").map(|_| flatpak_list()),
                                            snap: find_program("snap").map(|_| snap_list()),
                                        }
                                    })
                                    .unwrap_or_default();
                                    let _ = tx.send(WorkerMessage::AppsLoaded(apps));
                                });
                            }
                            PackagesAction::CloseDetails => {
                                self.packages_state.details_for = None;
                                self.packages_state.details = None;
                            }
                            PackagesAction::LoadDetails(manager, name) => {
                                self.packages_state.details_for = Some((manager, name.clone()));
                                self.packages_state.details = None;
                                self.spawn(ctx, move |tx| {
                                    let details = std::panic::catch_unwind(|| {
                                        tuxmaid_linux::package_details::details(manager, &name)
                                    })
                                    .unwrap_or_else(|_| Err("reading details panicked".into()));
                                    let _ = tx.send(WorkerMessage::PackageDetailsLoaded(
                                        manager, name, details,
                                    ));
                                });
                            }
                            PackagesAction::Refresh => {
                                self.packages_state.updates = None;
                                self.packages_state.apps = None;
                                self.packages_state.details_for = None;
                                self.packages_state.details = None;
                                self.packages_state.repositories = None;
                                self.start_packages_load(ctx);
                            }
                            PackagesAction::LoadRepositories => self.start_repositories_load(ctx),
                            PackagesAction::StageRepositoryToggle(repo, enabled) => self
                                .open_review(
                                    OperationService::default()
                                        .stage_repository_toggle(&repo, enabled),
                                    false,
                                ),
                            PackagesAction::StageRemoval(manager, names) => {
                                self.spawn(ctx, move |tx| {
                                    let staged = std::panic::catch_unwind(|| {
                                        OperationService::default()
                                            .stage_package_removal(manager, &names)
                                    })
                                    .unwrap_or_else(|_| Err("removal staging panicked".into()));
                                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                                });
                            }
                            PackagesAction::StageCacheClean(manager) => {
                                self.spawn(ctx, move |tx| {
                                    let staged = std::panic::catch_unwind(|| {
                                        OperationService::default()
                                            .stage_package_cache_clean(manager)
                                    })
                                    .unwrap_or_else(|_| Err("cache staging panicked".into()));
                                    let _ = tx.send(WorkerMessage::ReviewStaged(Box::new(staged)));
                                });
                            }
                        }
                    }
                    NavTab::Hosts => {
                        match render_hosts_view(
                            ui,
                            &self.theme_mode,
                            &mut self.hosts_state,
                            self.language,
                        ) {
                            HostsAction::None => {}
                            HostsAction::Refresh => self.start_hosts_load(ctx),
                            HostsAction::Review(contents) => self.stage_hosts(Ok(contents), ctx),
                            HostsAction::RestoreBackup(path) => {
                                let contents = std::fs::read_to_string(&path)
                                    .map_err(|e| format!("{path}: {e}"));
                                self.stage_hosts(contents, ctx);
                            }
                        }
                    }
                    NavTab::Snapshots => {
                        match render_snapshots_view(
                            ui,
                            &self.theme_mode,
                            &mut self.snapshots_state,
                            self.language,
                        ) {
                            SnapshotsAction::None => {}
                            SnapshotsAction::Read => self.start_snapshots_read(ctx),
                            SnapshotsAction::StageCreate {
                                config,
                                subvolume,
                                description,
                            } => self.open_review(
                                OperationService::default().stage_snapshot_create(
                                    &config,
                                    &subvolume,
                                    &description,
                                ),
                                false,
                            ),
                            SnapshotsAction::StageDelete { config, snapshot } => self.open_review(
                                OperationService::default()
                                    .stage_snapshot_delete(&config, snapshot),
                                false,
                            ),
                        }
                    }
                    NavTab::Settings => {
                        let action = render_settings_view(
                            ui,
                            &mut self.theme_mode,
                            &mut self.language,
                            &mut self.settings_state,
                        );
                        self.handle_settings_action(action);
                    }
                });
                if holding_clicks {
                    // The banners above just changed height, so the page moved under the
                    // pointer: an invisible layer takes the clicks until it has settled.
                    egui::Area::new(egui::Id::unique("tuxmaid_banner_settle"))
                        .order(egui::Order::Middle)
                        .fixed_pos(page_rect.min)
                        .show(ctx, |ui| {
                            ui.allocate_rect(
                                egui::Rect::from_min_size(page_rect.min, page_rect.size()),
                                egui::Sense::click_and_drag(),
                            );
                        });
                }
                if let Some(left) = self.banner_settle.remaining(now) {
                    ctx.request_repaint_after(left);
                }
            });

        if self.language != previous_language || self.theme_mode != previous_theme {
            self.persist_preferences();
        }

        let modal_action =
            render_review_modal(ctx, &self.theme_mode, &mut self.review_modal, self.language);
        self.handle_modal_action(modal_action, ctx);
        if let Some(preparing) = &self.preparing_review {
            ctx.request_repaint_after(Duration::from_millis(50));
            if preparing.started.elapsed() >= PREPARING_NOTICE_DELAY
                && crate::modals::review_modal::render_preparing_modal(
                    ctx,
                    &self.theme_mode,
                    self.language,
                )
            {
                self.cancel_review_preparation();
            }
        }

        self.maybe_start_initial_scan(ctx);

        if self
            .scan_progress
            .active_for_tab(self.current_tab)
            .is_some()
        {
            // The indeterminate bar is positioned from frame time, so the visible strip needs a
            // steady repaint; every other busy state is fine with a slow tick.
            ctx.request_repaint_after(Duration::from_millis(40));
        } else if self.review_modal.staged.is_some()
            || self.review_modal.is_executing
            || self.smart_clean_state.is_scanning
            || self.project_purge_state.is_scanning
            || self.developer_state.is_scanning
            || self.memory_state.is_refreshing
            || self.treemap_state.is_scanning
            || self.duplicates_state.is_scanning
            || self.large_files_state.is_scanning
            || self.downloads_state.is_scanning
            || self.browser_state.is_scanning
            || self.history_state.is_loading
            || self.services_state.loading
            || self.services_state.details_loading
            || self.services_state.journal_loading
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuxmaid_core::analyzer::{DirectoryEntry, MeasurementState};

    fn staged_startup_add(name: &str) -> StagedOperation {
        // Staging an autostart addition only reads the autostart folder; nothing is written.
        OperationService::default()
            .stage_startup(tuxmaid_core::startup::StartupChange::Add {
                name: name.into(),
                exec: "/usr/bin/true".into(),
            })
            .expect("stage")
    }

    /// A partial result whose only problem was the Trash metadata names no kept entries; one that
    /// kept entries names how many; refused and failed results keep their own wording.
    #[test]
    fn the_result_banner_mentions_kept_entries_only_when_some_were_kept() {
        let kept = "kept (added or changed after the review)";
        let metadata_only = OperationReport {
            scope: "clean".into(),
            reclaimed_bytes: 4096,
            partial: 1,
            kept_unreviewed: 0,
            details: vec!["partially completed: the item was removed, but its Trash metadata could not be cleaned".into()],
            ..OperationReport::default()
        };
        let message = operation_result_message(&metadata_only, Language::English);
        assert!(
            message.starts_with("Operation partially completed ·"),
            "{message}"
        );
        assert!(!message.contains(kept), "{message}");
        assert!(!message.contains(" 0 "), "{message}");
        let turkish = operation_result_message(&metadata_only, Language::Turkish);
        assert!(
            !turkish.contains(translate(kept, Language::Turkish)),
            "{turkish}"
        );

        let with_kept = OperationReport {
            kept_unreviewed: 2,
            ..metadata_only.clone()
        };
        let message = operation_result_message(&with_kept, Language::English);
        assert!(message.contains(&format!("2 {kept}")), "{message}");

        let failed = OperationReport {
            scope: "clean".into(),
            failed: 1,
            details: vec!["refused: the item changed since the review".into()],
            ..OperationReport::default()
        };
        let message = operation_result_message(&failed, Language::English);
        assert!(message.starts_with("Nothing was changed"), "{message}");
        assert!(message.contains("1 Failed"), "{message}");
        assert!(!message.contains(kept), "{message}");

        let completed = OperationReport {
            scope: "clean".into(),
            reclaimed_bytes: 4096,
            ..OperationReport::default()
        };
        let message = operation_result_message(&completed, Language::English);
        assert!(message.starts_with("Operation completed ·"), "{message}");
        assert!(!message.contains(kept), "{message}");
    }

    /// A change that frees no space (a service, the hosts file, a package removal) reports no
    /// "0 B reclaimed", and no headline is followed by a full stop and a separator.
    #[test]
    fn the_result_banner_reports_reclaimed_space_only_for_cleanups() {
        for scope in ["services", "hosts", "startup", "restore", "packages"] {
            let report = OperationReport {
                scope: scope.into(),
                ..OperationReport::default()
            };
            for language in [Language::English, Language::Turkish] {
                let message = operation_result_message(&report, language);
                assert!(
                    !message.contains(translate("reclaimed", language)),
                    "{scope}: {message}"
                );
                assert!(!message.contains(". ·"), "{scope}: {message}");
            }
        }
        let trash_move = OperationReport {
            scope: "large-files".into(),
            trashed_bytes: 520_000_000,
            ..OperationReport::default()
        };
        // A Trash move frees nothing yet: it says what it moved, not "0 B reclaimed".
        let message = operation_result_message(&trash_move, Language::English);
        assert!(message.contains("moved to Trash"), "{message}");
        assert!(!message.contains("reclaimed"), "{message}");
        assert!(!message.contains(". ·"), "{message}");
        // A permanent cleanup reports what it freed, also when that was nothing.
        let permanent = OperationReport {
            scope: "large-files".into(),
            ..OperationReport::default()
        };
        let message = operation_result_message(&permanent, Language::English);
        assert!(message.contains("0 B reclaimed"), "{message}");
    }

    #[test]
    fn a_late_review_never_replaces_an_open_or_running_one() {
        let mut app = TuxMaidGuiApp::new();
        app.open_review(Ok(staged_startup_add("Reviewed First")), false);
        let first = app
            .review_modal
            .staged
            .as_ref()
            .unwrap()
            .plan()
            .title
            .clone();

        app.open_review(Ok(staged_startup_add("Arrived Late")), false);
        assert_eq!(
            app.review_modal.staged.as_ref().unwrap().plan().title,
            first
        );

        app.review_modal.staged = None;
        app.review_modal.is_executing = true;
        app.open_review(Ok(staged_startup_add("Arrived While Running")), false);
        assert!(
            app.review_modal.staged.is_none(),
            "nothing opens over a running operation"
        );
    }

    /// An app whose canvas shows `path`, without a window and without a first walk.
    ///
    /// `path` deliberately does not exist, so a walk a resumed entry starts fails on the spot
    /// instead of reading the disk; every completion this module needs is delivered by the test.
    fn app_showing(path: PathBuf) -> TuxMaidGuiApp {
        let mut app = TuxMaidGuiApp::new();
        app.current_tab = NavTab::StorageTreemap;
        app.treemap_state.current_path = path.clone();
        app.treemap_state.breadcrumbs = vec![path];
        app
    }

    fn walked_listing() -> TreemapListing {
        TreemapListing {
            entries: Arc::new(vec![DirectoryEntry {
                name: "Installers".into(),
                path: PathBuf::from("/home/fixture/Downloads/Installers"),
                bytes: 4_000,
                is_dir: true,
                state: MeasurementState::Complete,
            }]),
            issues: Arc::new(Vec::new()),
            complete: true,
            walk_failed: false,
            path_index: Default::default(),
        }
    }

    /// Wait for the worker the app really started to report its terminal message.
    fn wait_for_treemap_worker(app: &mut TuxMaidGuiApp, ctx: &egui::Context) {
        for _ in 0..400 {
            app.poll_workers(ctx);
            if app.treemap_job.is_none() && !app.treemap_state.is_scanning {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the Storage Treemap worker did not finish");
    }

    /// The app begins a walk of the visible canvas and an operation completes while it runs.
    fn interrupt_treemap_walk(app: &mut TuxMaidGuiApp) -> (u64, u64) {
        let generation = app.scan_progress.begin(ScanScope::Treemap).generation();
        let epoch = app.treemap_cache.epoch();
        app.treemap_state.is_scanning = true;
        app.invalidate_treemap_listings();
        (generation, epoch)
    }

    #[test]
    fn a_stale_walk_result_is_refused_and_the_entry_refresh_starts_one_replacement() {
        let fixture = tempfile::tempdir().expect("fixture");
        let removed = fixture.path().join("removed-by-the-operation");
        let mut app = app_showing(removed.clone());
        let ctx = egui::Context::default();
        let (stale_generation, stale_epoch) = interrupt_treemap_walk(&mut app);

        app.worker_tx
            .send(WorkerMessage::TreemapUpdated {
                generation: stale_generation,
                path: removed.clone(),
                epoch: stale_epoch,
                update: TreemapUpdate::Finished(Ok(walked_listing())),
            })
            .expect("send");
        app.poll_workers(&ctx);

        assert!(!app.treemap_state.is_scanning);
        assert!(
            app.treemap_state.items.is_empty(),
            "a listing from before the operation must not be painted on the cleared canvas"
        );
        assert!(
            app.scan_progress.active(ScanScope::Treemap).is_none(),
            "the completion itself must not start a replacement walk"
        );
        assert!(
            app.treemap_state.pending_refresh,
            "the entry refresh must still own the replacement"
        );

        app.resume_treemap_refresh(&ctx);
        let fresh_generation = app
            .scan_progress
            .active(ScanScope::Treemap)
            .expect("the entry must start the replacement")
            .generation;
        assert_ne!(fresh_generation, stale_generation);
        assert!(app.treemap_state.is_scanning);
        assert!(
            !app.treemap_state.pending_refresh,
            "the retry is spent once, not once per completion"
        );

        // The first fresh walk fails, because the operation removed the directory.
        wait_for_treemap_worker(&mut app, &ctx);

        assert!(!app.treemap_state.is_scanning);
        assert!(
            app.status().as_ref().is_some_and(|(_, is_error)| *is_error),
            "a walk of the current epoch fails on real terms and is reported"
        );
        app.resume_treemap_refresh(&ctx);
        assert!(
            app.scan_progress.active(ScanScope::Treemap).is_none(),
            "a failed first replacement must not queue a second one"
        );
    }

    /// Put a job in the app with a token the test can observe, without starting a real walk.
    fn fake_treemap_job(app: &mut TuxMaidGuiApp, path: PathBuf) -> CancellationToken {
        let generation = app.scan_progress.begin(ScanScope::Treemap).generation();
        let token = CancellationToken::new();
        app.treemap_job = Some(TreemapJob {
            generation,
            path,
            cancellation: token.clone(),
        });
        app.treemap_state.is_scanning = true;
        token
    }

    #[test]
    fn invalidation_cancels_the_walk_whose_result_it_will_refuse() {
        let fixture = tempfile::tempdir().expect("fixture");
        let path = fixture.path().join("walked");
        let mut app = app_showing(path.clone());
        let token = fake_treemap_job(&mut app, path);
        let epoch = app.treemap_cache.epoch();

        app.invalidate_treemap_listings();

        assert!(
            token.is_cancelled(),
            "an operation must stop the walk it just made stale instead of waiting for it"
        );
        assert_ne!(app.treemap_cache.epoch(), epoch);
        assert!(app.treemap_state.pending_refresh);
    }

    #[test]
    fn a_terminal_error_settles_pending_rows_instead_of_leaving_them_measuring() {
        let fixture = tempfile::tempdir().expect("fixture");
        let path = fixture.path().join("walked");
        let mut app = app_showing(path.clone());
        let ctx = egui::Context::default();
        let pending = TreemapListing {
            entries: Arc::new(vec![DirectoryEntry {
                name: "Folder".into(),
                path: path.join("Folder"),
                bytes: 0,
                is_dir: true,
                state: MeasurementState::Pending,
            }]),
            issues: Arc::new(Vec::new()),
            complete: false,
            walk_failed: false,
            path_index: Default::default(),
        };
        assert!(app.treemap_state.adopt_progress_listing(&path, pending));
        let _token = fake_treemap_job(&mut app, path.clone());
        let generation = app.treemap_job.as_ref().expect("job").generation;
        let epoch = app.treemap_cache.epoch();

        app.worker_tx
            .send(WorkerMessage::TreemapUpdated {
                generation,
                path,
                epoch,
                update: TreemapUpdate::Finished(Err("permission denied".into())),
            })
            .expect("send");
        app.poll_workers(&ctx);

        assert!(!app.treemap_state.is_scanning);
        assert!(
            !app.treemap_state.items.is_measuring(),
            "a stopped walk must not leave the header claiming a subtotal"
        );
        assert!(app.treemap_state.items.is_partial());
        assert_eq!(
            app.treemap_state.items[0].state,
            MeasurementState::Unavailable,
            "a pending row must settle instead of keeping `Measuring…` forever"
        );
        assert!(app.status().as_ref().is_some_and(|(_, is_error)| *is_error));
    }

    #[test]
    fn a_failed_refresh_drops_the_exact_listing_it_disproved() {
        // The session cached a directory it measured as empty. A refresh of that same directory
        // detects a child that appeared and fails, so the retained listing is no longer the
        // directory's answer and the canvas must stop painting it as one.
        let fixture = tempfile::tempdir().expect("fixture");
        let path = fixture.path().join("walked");
        let mut app = app_showing(path.clone());
        let ctx = egui::Context::default();
        let empty = TreemapListing::from_parts(Vec::new(), Vec::new(), true);
        let epoch = app.treemap_cache.epoch();
        assert_eq!(
            app.treemap_cache
                .store_walk(epoch, path.clone(), empty.clone()),
            TreemapStoreOutcome::Retained
        );
        assert!(app.treemap_state.adopt_listing(&path, empty));
        let _token = fake_treemap_job(&mut app, path.clone());
        let generation = app.treemap_job.as_ref().expect("job").generation;

        app.worker_tx
            .send(WorkerMessage::TreemapUpdated {
                generation,
                path: path.clone(),
                epoch,
                update: TreemapUpdate::Finished(Err(
                    "Directory changed while it was being measured".into(),
                )),
            })
            .expect("send");
        app.poll_workers(&ctx);

        assert!(
            app.treemap_cache.get(&path).is_none(),
            "a failed walk must evict the exact listing it disproved, so navigating back cannot \
             serve it again"
        );
        assert!(
            !app.treemap_state.items.is_measuring(),
            "the failed walk has stopped, so nothing is still being measured"
        );
        assert!(
            app.treemap_state.items.is_partial(),
            "an empty listing whose refresh failed is not an exact empty folder"
        );
        assert!(
            app.status().as_ref().is_some_and(|(_, is_error)| *is_error),
            "the failure is still reported"
        );
    }

    #[test]
    fn one_frame_drains_a_bounded_number_of_worker_messages() {
        let mut app = TuxMaidGuiApp::new();
        let ctx = egui::Context::default();
        let sent = MAX_WORKER_MESSAGES_PER_FRAME + 10;
        for _ in 0..sent {
            app.worker_tx
                .send(WorkerMessage::MemorySampled(Ok(Vec::new())))
                .expect("send");
        }

        app.poll_workers(&ctx);

        let mut remaining = 0usize;
        while app.worker_rx.try_recv().is_ok() {
            remaining += 1;
        }
        assert_eq!(
            remaining,
            sent - MAX_WORKER_MESSAGES_PER_FRAME,
            "one frame must not drain an unbounded burst"
        );
    }

    #[test]
    fn navigation_during_a_measurement_starts_only_the_latest_destination() {
        let fixture = tempfile::tempdir().expect("fixture");
        let first = fixture.path().join("first");
        let second = fixture.path().join("second");
        let third = fixture.path().join("third");
        let mut app = app_showing(first.clone());
        let ctx = egui::Context::default();
        let token = fake_treemap_job(&mut app, first.clone());
        let generation = app.treemap_job.as_ref().expect("job").generation;
        let epoch = app.treemap_cache.epoch();

        // Two navigations while the worker is still reading the first directory. Only the latest
        // destination survives, and the running walk is asked to stop.
        app.show_treemap_directory(second.clone(), TreemapListingPolicy::ReuseSession, &ctx);
        app.show_treemap_directory(third.clone(), TreemapListingPolicy::ReuseSession, &ctx);

        assert!(
            token.is_cancelled(),
            "the stale walk is cancelled at navigation"
        );
        assert_eq!(
            app.treemap_pending.as_deref(),
            Some(third.as_path()),
            "only the latest destination is pending"
        );
        assert_eq!(app.treemap_state.current_path, third);
        assert_eq!(
            app.treemap_job.as_ref().map(|job| job.generation),
            Some(generation),
            "no second worker starts beside the one that is still exiting"
        );

        // The cancelled worker reports its exit; the pending destination replaces it.
        app.worker_tx
            .send(WorkerMessage::TreemapUpdated {
                generation,
                path: first,
                epoch,
                update: TreemapUpdate::Finished(Err("operation cancelled".into())),
            })
            .expect("send");
        app.poll_workers(&ctx);

        assert!(app.treemap_pending.is_none());
        assert_eq!(
            app.treemap_job.as_ref().map(|job| job.path.clone()),
            Some(third.clone()),
            "the latest destination is the one that walks"
        );
        assert_ne!(
            app.treemap_job.as_ref().map(|job| job.generation),
            Some(generation),
            "the replacement walk has its own generation"
        );

        // A cache hit needs no replacement at all: it paints at once and drops the pending walk.
        let mut app = app_showing(fixture.path().join("elsewhere"));
        let cached = fixture.path().join("cached");
        let walked = walked_listing();
        let epoch = app.treemap_cache.epoch();
        let _ = app.treemap_cache.store_walk(epoch, cached.clone(), walked);
        let token = fake_treemap_job(&mut app, fixture.path().join("reading"));
        app.show_treemap_directory(cached.clone(), TreemapListingPolicy::ReuseSession, &ctx);

        assert!(token.is_cancelled());
        assert!(app.treemap_pending.is_none());
        assert!(!app.treemap_state.is_scanning, "a cache hit paints at once");
        assert_eq!(app.treemap_state.current_path, cached);
    }

    #[test]
    fn a_stale_walk_failure_on_another_tab_is_discarded_and_the_return_walks_once() {
        let fixture = tempfile::tempdir().expect("fixture");
        let removed = fixture.path().join("removed-by-the-operation");
        let mut app = app_showing(removed.clone());
        let ctx = egui::Context::default();
        let (stale_generation, stale_epoch) = interrupt_treemap_walk(&mut app);

        // The user left for History and a restore completed there.
        app.current_tab = NavTab::History;
        app.worker_tx
            .send(WorkerMessage::TreemapUpdated {
                generation: stale_generation,
                path: removed.clone(),
                epoch: stale_epoch,
                update: TreemapUpdate::Finished(Err(
                    "removed-by-the-operation: Permission denied".into()
                )),
            })
            .expect("send");
        app.poll_workers(&ctx);

        assert!(
            app.status().is_none(),
            "a failure from before the operation must not become the visible tab's status"
        );
        assert!(!app.treemap_state.is_scanning);
        assert!(app.treemap_state.items.is_empty());

        // Coming back to the tab walks the directory, and one entry starts one walk.
        app.current_tab = NavTab::StorageTreemap;
        app.resume_treemap_refresh(&ctx);
        let fresh_generation = app
            .scan_progress
            .active(ScanScope::Treemap)
            .expect("the entry must start a walk")
            .generation;
        app.resume_treemap_refresh(&ctx);
        assert_eq!(
            app.scan_progress
                .active(ScanScope::Treemap)
                .map(|active| active.generation),
            Some(fresh_generation),
            "one entry must start one walk, not one per frame"
        );
    }

    #[test]
    fn successful_analyzer_trash_patches_treemap_without_starting_a_new_walk() {
        let home = tuxmaid_core::safety::dirs_home().expect("home");
        let downloads = home.join("Downloads");
        let trash = home.join(".Trash");
        let removed = downloads.join("Stale.deb");
        let kept = downloads.join("Keep.txt");

        let mut app = app_showing(downloads.clone());
        let ctx = egui::Context::default();
        let epoch0 = app.treemap_cache.epoch();
        let home_listing = TreemapListing::from_parts(
            vec![
                DirectoryEntry {
                    name: "Downloads".into(),
                    path: downloads.clone(),
                    bytes: 10_000,
                    is_dir: true,
                    state: MeasurementState::Complete,
                },
                DirectoryEntry {
                    name: ".Trash".into(),
                    path: trash.clone(),
                    bytes: 200,
                    is_dir: true,
                    state: MeasurementState::Complete,
                },
            ],
            Vec::new(),
            true,
        );
        let downloads_listing = TreemapListing::from_parts(
            vec![
                DirectoryEntry {
                    name: "Stale.deb".into(),
                    path: removed.clone(),
                    bytes: 4_000,
                    is_dir: false,
                    state: MeasurementState::Complete,
                },
                DirectoryEntry {
                    name: "Keep.txt".into(),
                    path: kept.clone(),
                    bytes: 6_000,
                    is_dir: false,
                    state: MeasurementState::Complete,
                },
            ],
            Vec::new(),
            true,
        );
        assert_eq!(
            app.treemap_cache
                .store_walk(epoch0, home.clone(), home_listing),
            TreemapStoreOutcome::Retained
        );
        assert_eq!(
            app.treemap_cache
                .store_walk(epoch0, downloads.clone(), downloads_listing.clone()),
            TreemapStoreOutcome::Retained
        );
        assert!(app
            .treemap_state
            .adopt_listing(&downloads, downloads_listing));

        let report = OperationReport {
            scope: "analyzer".into(),
            title: "Move to Trash".into(),
            processed_bytes: 4_000,
            trashed_bytes: 4_000,
            removed_entries: vec![tuxmaid_core::operations::RemovedEntryRecord {
                path: removed,
                bytes: 4_000,
                moved_to_trash: true,
            }],
            ..OperationReport::default()
        };
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Ok(report)))
            .expect("send");
        app.poll_workers(&ctx);

        assert!(
            app.treemap_job.is_none(),
            "clean removal must patch in place instead of spawning a new disk walk"
        );
        assert!(!app.treemap_state.is_scanning);
        assert!(!app.treemap_state.pending_refresh);
        assert_eq!(app.treemap_state.items.len(), 1);
        assert_eq!(app.treemap_state.items[0].path, kept);

        let updated_home = app
            .treemap_cache
            .get(&home)
            .expect("ancestor remains cached");
        assert_eq!(
            updated_home
                .iter()
                .find(|entry| entry.path == downloads)
                .expect("Downloads")
                .bytes,
            6_000
        );
        assert_eq!(
            updated_home
                .iter()
                .find(|entry| entry.path == trash)
                .expect(".Trash")
                .bytes,
            4_200
        );
    }

    #[test]
    fn failed_analyzer_operation_falls_back_to_full_invalidation() {
        let fixture = tempfile::tempdir().expect("fixture");
        let missing = fixture.path().join("missing-dir");
        let mut app = app_showing(missing.clone());
        let ctx = egui::Context::default();
        let epoch0 = app.treemap_cache.epoch();
        let dir_listing = TreemapListing::from_parts(
            vec![DirectoryEntry {
                name: "Item".into(),
                path: missing.join("Item"),
                bytes: 1_000,
                is_dir: false,
                state: MeasurementState::Complete,
            }],
            Vec::new(),
            true,
        );
        assert_eq!(
            app.treemap_cache
                .store_walk(epoch0, missing.clone(), dir_listing.clone()),
            TreemapStoreOutcome::Retained
        );
        assert!(app.treemap_state.adopt_listing(&missing, dir_listing));

        let report = OperationReport {
            scope: "analyzer".into(),
            title: "Move to Trash".into(),
            failed: 1,
            ..OperationReport::default()
        };
        let scans_before = app.treemap_scans_started;
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Ok(report)))
            .expect("send");
        app.poll_workers(&ctx);

        assert!(app.treemap_cache.is_empty());
        assert!(app.treemap_state.items.is_empty());
        // The walk of the (deliberately missing) folder can fail and report back inside the same
        // drain, so "a rescan was requested" is observed through the start counter.
        assert!(
            app.treemap_scans_started > scans_before
                || app.treemap_state.is_scanning
                || app.treemap_state.pending_refresh,
            "a failed analyzer operation must request a full rescan"
        );
    }

    fn staged_process_review() -> StagedOperation {
        // Staging only builds a plan and a token; nothing is executed and no signal is sent.
        let process = ProcessInfo {
            pid: 4_000_000,
            ppid: 1,
            name: "fixture".into(),
            executable: "/usr/bin/fixture".into(),
            application: None,
            rss_bytes: 1024,
            cpu_percent: 0.0,
            category: "system".into(),
            is_protected: false,
            growth_bytes_per_sec: 0.0,
            start_time: 1,
            uid: Some(1000),
            bundle_path: None,
            command_line: "fixture".into(),
            state: 'S',
            threads: 1,
            growth_bytes: None,
            growing: false,
            history_ready: false,
            growth_window_seconds: 600,
            growth_elapsed_seconds: 0,
            growth_remaining_seconds: 600,
            memory_history: Vec::new(),
            cpu_history: Vec::new(),
        };
        OperationService::default()
            .stage_process(process, false)
            .expect("stage process review")
    }

    fn press_command_key(app: &mut TuxMaidGuiApp, ctx: &egui::Context, key: egui::Key) {
        let input = egui::RawInput {
            events: vec![
                egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
            ],
            ..Default::default()
        };
        let _ = {
            let mut frame_output = ctx.run_ui(input, |root| app.handle_shortcuts(root.ctx()));
            // Headless frames upload no textures; their deltas are dropped on purpose.
            frame_output.textures_delta.clear();
            frame_output
        };
    }

    #[test]
    fn shortcuts_cannot_change_anything_behind_an_open_review() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        app.current_tab = NavTab::History;
        app.review_modal.staged = Some(staged_process_review());

        press_command_key(&mut app, &ctx, egui::Key::Num1);
        assert_eq!(
            app.current_tab,
            NavTab::History,
            "a tab shortcut must not switch views under the review"
        );

        // Positive control: with the review closed the same shortcut works.
        app.review_modal.staged = None;
        press_command_key(&mut app, &ctx, egui::Key::Num1);
        assert_eq!(app.current_tab, NavTab::SmartClean);
    }

    #[test]
    fn the_real_rescan_paths_invalidate_their_scope() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let before = tuxmaid_core::review::AUTHORIZATION_MANAGER.generation("purge");
        // An empty search list scans nothing; only the invalidation is observed.
        app.start_purge_scan(Vec::new(), &ctx);
        assert!(
            tuxmaid_core::review::AUTHORIZATION_MANAGER.generation("purge") > before,
            "starting a Project Purge scan invalidates purge reviews"
        );
    }

    #[test]
    fn a_new_scan_closes_the_open_review_of_its_own_scope_only() {
        let mut app = TuxMaidGuiApp::new();
        app.review_modal.staged = Some(staged_process_review());
        app.invalidate_reviews_for("duplicates");
        assert!(
            app.review_modal.staged.is_some(),
            "another scope's scan leaves the review alone"
        );
        app.invalidate_reviews_for("memory");
        assert!(
            app.review_modal.staged.is_none(),
            "a rescan of the reviewed scope closes the review"
        );
    }

    #[test]
    fn a_finished_operation_clears_the_selection_of_its_scope() {
        let mut app = TuxMaidGuiApp::new();
        app.duplicates_state
            .selected_paths
            .insert("/home/fixture/Downloads/a.bin".into());
        app.downloads_state
            .selected_paths
            .insert("/home/fixture/Downloads/b.deb".into());
        app.clear_selection_for_scope("duplicates");
        assert!(app.duplicates_state.selected_paths.is_empty());
        assert_eq!(app.downloads_state.selected_paths.len(), 1);
    }

    #[test]
    fn a_run_that_changed_nothing_is_not_announced_as_completed() {
        let report = |failed: usize, skipped: usize, processed: u64| OperationReport {
            scope: "browser".into(),
            failed,
            skipped,
            processed_bytes: processed,
            ..OperationReport::default()
        };
        assert_eq!(
            operation_headline(&report(0, 0, 10)),
            "Operation completed."
        );
        assert_eq!(operation_headline(&report(0, 2, 0)), "Nothing was changed.");
        assert_eq!(
            operation_headline(&report(1, 0, 10)),
            "Operation finished with problems."
        );
    }

    /// Process worker messages until `done` holds (or fail after a while).
    fn pump_until(
        app: &mut TuxMaidGuiApp,
        ctx: &egui::Context,
        done: impl Fn(&TuxMaidGuiApp) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(app) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the worker"
            );
            app.poll_workers(ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A staging held on its worker until the test releases it, so the test controls when the
    /// prepared review arrives.
    fn held_preparation(
        app: &mut TuxMaidGuiApp,
        ctx: &egui::Context,
    ) -> (
        std::sync::mpsc::Sender<()>,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_finished = Arc::clone(&finished);
        app.prepare_review(ctx, "clean", move |_service| {
            let _ = wait.recv();
            let staged = staged_startup_add("tuxmaid-preparation-test");
            worker_finished.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(staged)
        });
        (release, finished)
    }

    /// One frame of the whole application at 960×640; returns every painted text with its rect.
    fn frame_texts(
        app: &mut TuxMaidGuiApp,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(960.0, 640.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |root| app.run_frame(root));
        // Headless frames upload no textures; their deltas are dropped on purpose.
        output.textures_delta.clear();
        fn flatten<'a>(shape: &'a egui::epaint::Shape, out: &mut Vec<&'a egui::epaint::Shape>) {
            match shape {
                egui::epaint::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
                other => out.push(other),
            }
        }
        let mut shapes = Vec::new();
        for clipped in &output.shapes {
            flatten(&clipped.shape, &mut shapes);
        }
        shapes
            .into_iter()
            .filter_map(|shape| match shape {
                egui::epaint::Shape::Text(text) => Some((
                    text.galley.text().to_string(),
                    text.galley.rect.translate(text.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    /// Keyboard only: Tab reaches the review's Cancel, which then shows a focus ring, and never
    /// gives focus to Authorize & Execute (Enter and Space can never authorize).
    #[test]
    fn an_error_banner_stays_on_the_page_where_it_arrived() {
        let mut app = TuxMaidGuiApp::new();
        app.language = Language::English;
        let ctx = egui::Context::default();
        let shows = |app: &mut TuxMaidGuiApp, needle: &str| {
            frame_texts(app, &ctx, Vec::new())
                .iter()
                .any(|(text, _)| text.contains(needle))
        };
        // A failure that arrives while Settings is open is shown there…
        app.current_tab = NavTab::Settings;
        app.set_error("fixture refusal");
        assert!(shows(&mut app, "fixture refusal"));
        // …not on the next page…
        app.current_tab = NavTab::Dashboard;
        assert!(!shows(&mut app, "fixture refusal"));
        // …and again on its own page until dismissed.
        app.current_tab = NavTab::Settings;
        assert!(shows(&mut app, "fixture refusal"));
    }

    #[test]
    fn tab_reaches_both_review_buttons_with_a_visible_ring_and_never_authorizes() {
        let mut app = TuxMaidGuiApp::new();
        app.language = Language::English;
        let ctx = egui::Context::default();
        app.open_review(Ok(staged_startup_add("Keyboard Check")), false);
        frame_texts(&mut app, &ctx, Vec::new());
        std::thread::sleep(
            crate::modals::review_modal::CONFIRM_ARM_DELAY + std::time::Duration::from_millis(100),
        );
        let tab = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: Some(egui::Key::Tab),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut ringed_buttons = std::collections::HashSet::new();
        // egui moves focus at the end of the pass that saw Tab; every other frame has no input
        // and shows the result.
        for frame in 0..60 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 640.0),
                )),
                events: if frame % 2 == 0 {
                    vec![tab.clone()]
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |root| app.run_frame(root));
            output.textures_delta.clear();
            let mut shapes = Vec::new();
            fn flatten<'a>(shape: &'a egui::epaint::Shape, out: &mut Vec<&'a egui::epaint::Shape>) {
                match shape {
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
                    other => out.push(other),
                }
            }
            for clipped in &output.shapes {
                flatten(&clipped.shape, &mut shapes);
            }
            let text_rect = |label: &str| {
                shapes.iter().find_map(|shape| match shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.galley.rect.translate(text.pos.to_vec2()))
                    }
                    _ => None,
                })
            };
            let focused = ctx
                .memory(|memory| memory.focused())
                .and_then(|id| ctx.read_response(id));
            for label in ["Cancel", "Authorize & Execute"] {
                let button = text_rect(label).expect("the review shows both buttons");
                let focused_here = focused
                    .as_ref()
                    .is_some_and(|f| f.rect.contains_rect(button));
                let ringed = shapes.iter().any(|shape| match shape {
                    // The dialog fades in, so the ring's colour is the focus colour at some
                    // opacity; its width is the focus ring's own.
                    egui::epaint::Shape::Rect(rect) => {
                        rect.stroke.width == 1.5 && rect.rect.contains_rect(button)
                    }
                    _ => false,
                });
                if focused_here && frame % 2 == 1 {
                    assert!(ringed, "the focused {label} shows no focus ring");
                    ringed_buttons.insert(label);
                }
            }
            assert!(
                !app.review_modal.is_executing,
                "moving the focus with Tab must never authorize"
            );
        }
        assert_eq!(
            ringed_buttons.len(),
            2,
            "Tab reached only {ringed_buttons:?}"
        );
    }

    /// A preparation that takes longer than the notice delay shows "Preparing the review…" over
    /// the window; its Cancel button and Escape both stop it, and no review opens afterwards.
    #[test]
    fn a_slow_preparation_shows_its_dialog_and_cancel_and_escape_stop_it() {
        for use_escape in [false, true] {
            let ctx = egui::Context::default();
            let mut app = TuxMaidGuiApp::new();
            app.language = Language::English;
            let (release, finished) = held_preparation(&mut app, &ctx);
            let painted = frame_texts(&mut app, &ctx, Vec::new());
            assert!(
                !painted.iter().any(|(t, _)| t == "Preparing the review…"),
                "no dialog before the notice delay"
            );
            std::thread::sleep(PREPARING_NOTICE_DELAY + Duration::from_millis(50));
            let mut painted = frame_texts(&mut app, &ctx, Vec::new());
            painted = if painted.iter().any(|(t, _)| t == "Preparing the review…") {
                painted
            } else {
                frame_texts(&mut app, &ctx, Vec::new())
            };
            assert!(
                painted.iter().any(|(t, _)| t == "Preparing the review…"),
                "the dialog is shown while the review is prepared"
            );
            if use_escape {
                let key = |pressed| egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: Some(egui::Key::Escape),
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                };
                frame_texts(&mut app, &ctx, vec![key(true)]);
                frame_texts(&mut app, &ctx, vec![key(false)]);
            } else {
                let cancel = painted
                    .iter()
                    .find(|(t, _)| t == "Cancel")
                    .map(|(_, rect)| rect.center())
                    .expect("the dialog's Cancel button");
                let button = |pressed| egui::Event::PointerButton {
                    pos: cancel,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                frame_texts(&mut app, &ctx, vec![egui::Event::PointerMoved(cancel)]);
                frame_texts(&mut app, &ctx, vec![button(true)]);
                frame_texts(&mut app, &ctx, vec![button(false)]);
            }
            assert!(
                app.preparing_review.is_none(),
                "the preparation was cancelled (escape: {use_escape})"
            );
            release.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            while !finished.load(std::sync::atomic::Ordering::SeqCst) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            for _ in 0..20 {
                frame_texts(&mut app, &ctx, Vec::new());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                app.review_modal.staged.is_none(),
                "no review opens after cancel"
            );
            assert!(
                !frame_texts(&mut app, &ctx, Vec::new())
                    .iter()
                    .any(|(t, _)| t == "Preparing the review…"),
                "the dialog is gone"
            );
        }
    }

    #[test]
    fn a_prepared_review_opens_when_its_worker_finishes() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let (release, _) = held_preparation(&mut app, &ctx);
        assert!(app.preparing_review.is_some());
        assert!(
            app.review_modal.staged.is_none(),
            "nothing opens before the worker finishes"
        );
        release.send(()).unwrap();
        pump_until(&mut app, &ctx, |app| app.preparing_review.is_none());
        assert!(app.review_modal.staged.is_some(), "the review opened");
    }

    #[test]
    fn a_cancelled_preparation_never_opens_its_review() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let (release, finished) = held_preparation(&mut app, &ctx);
        let cancel = app.preparing_review.as_ref().unwrap().cancel.clone();
        app.cancel_review_preparation();
        assert!(cancel.is_cancelled(), "the worker is told to stop");
        assert!(app.preparing_review.is_none());
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !finished.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..20 {
            app.poll_workers(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            app.review_modal.staged.is_none(),
            "a cancelled review never opens"
        );
    }

    #[test]
    fn a_second_click_while_a_review_is_prepared_starts_nothing() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let (release, _) = held_preparation(&mut app, &ctx);
        let first = app.preparing_review.as_ref().unwrap().id;
        app.prepare_review(&ctx, "clean", |_service| {
            panic!("a second preparation must not start")
        });
        assert_eq!(app.preparing_review.as_ref().unwrap().id, first);
        release.send(()).unwrap();
        pump_until(&mut app, &ctx, |app| app.preparing_review.is_none());
        assert!(app.review_modal.staged.is_some());
    }

    #[test]
    fn a_review_prepared_while_its_list_was_rescanned_is_dropped() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let (release, _) = held_preparation(&mut app, &ctx);
        // A rescan of the same list starts while the review is being prepared.
        app.smart_clean_state.is_scanning = true;
        release.send(()).unwrap();
        pump_until(&mut app, &ctx, |app| app.preparing_review.is_none());
        assert!(
            app.review_modal.staged.is_none(),
            "the stale review is dropped"
        );
        assert!(app.status().as_ref().is_some_and(|(_, error)| *error));
    }

    #[test]
    fn a_rescan_cancels_the_preparation_of_its_scope() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        let (release, _) = held_preparation(&mut app, &ctx);
        let cancel = app.preparing_review.as_ref().unwrap().cancel.clone();
        app.invalidate_reviews_for("clean");
        assert!(cancel.is_cancelled());
        assert!(app.preparing_review.is_none());
        release.send(()).unwrap();
        for _ in 0..40 {
            app.poll_workers(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.review_modal.staged.is_none());
    }

    #[test]
    fn staging_is_refused_while_the_list_is_being_rescanned() {
        let mut app = TuxMaidGuiApp::new();
        assert!(app.refuse_while_scanning(true));
        assert!(app.status().as_ref().is_some_and(|(_, error)| *error));
        assert!(app.review_modal.staged.is_none());
        assert!(!app.refuse_while_scanning(false));
    }

    #[test]
    fn a_hosts_change_that_did_not_complete_keeps_the_draft_for_a_new_review() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        app.language = Language::English;
        let file = "127.0.0.1 localhost\n";
        app.hosts_state.set_loaded(Ok(file.into()), Vec::new());
        let draft =
            tuxmaid_core::hosts::HostsFile::parse("127.0.0.1 localhost\n10.0.0.7 fixture.test\n");
        let edited = draft.render();
        app.hosts_state.draft = Some(draft);

        // The password dialog was cancelled: the operation ends in an error.
        app.active_operation_scope = Some("hosts".into());
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Err(
                "authorization was cancelled".into(),
            )))
            .expect("send");
        app.poll_workers(&ctx);
        assert!(app.hosts_state.keep_draft_on_reload);

        // The reload that follows reads the file as it is now, someone else having changed it
        // meanwhile; the draft is kept and the next review compares it with that file.
        let changed = "127.0.0.1 localhost\n192.168.1.9 nas.lan\n";
        app.hosts_state.set_loaded(Ok(changed.into()), Vec::new());
        assert!(app.hosts_state.draft_kept);
        assert_eq!(
            app.hosts_state.draft.as_ref().map(|d| d.render()),
            Some(edited)
        );
        assert_eq!(
            app.hosts_state.original.as_ref().map(|o| o.render()),
            Some(tuxmaid_core::hosts::HostsFile::parse(changed).render())
        );

        // After a change that completed, the reload shows the file and drops the draft.
        app.hosts_state.keep_draft_on_reload = false;
        app.hosts_state.set_loaded(Ok(changed.into()), Vec::new());
        assert!(!app.hosts_state.draft_kept);
        assert_eq!(
            app.hosts_state.draft.as_ref().map(|d| d.render()),
            app.hosts_state.original.as_ref().map(|o| o.render())
        );
    }

    #[test]
    fn history_reloads_after_an_operation_on_another_page() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        app.auto_started.insert(NavTab::History);
        // A page that does not rescan after a cleanup, so nothing reads the real home.
        app.current_tab = NavTab::Dashboard;
        let report = OperationReport {
            scope: "clean".into(),
            title: "Cleanup".into(),
            trashed_bytes: 4_096,
            ..OperationReport::default()
        };
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Ok(report)))
            .expect("send");
        app.poll_workers(&ctx);
        assert!(
            !app.auto_started.contains(&NavTab::History),
            "History reloads the next time it is shown"
        );
        assert!(
            !app.history_state.is_loading,
            "nothing loads in the background"
        );

        // Shown while an operation finishes, it reloads at once.
        app.current_tab = NavTab::History;
        app.auto_started.insert(NavTab::History);
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Err("refused".into())))
            .expect("send");
        app.poll_workers(&ctx);
        assert!(app.history_state.is_loading);
    }

    #[test]
    fn smart_clean_reports_a_trash_move_without_claiming_space_was_freed() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        app.language = Language::English;
        app.current_tab = NavTab::Dashboard;
        let report = OperationReport {
            scope: "clean".into(),
            title: "Cleanup".into(),
            processed_bytes: 4 << 20,
            trashed_bytes: 4 << 20,
            ..OperationReport::default()
        };
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Ok(report)))
            .expect("send");
        app.poll_workers(&ctx);
        let (line, problem) = app
            .smart_clean_state
            .last_result
            .clone()
            .expect("Smart Clean keeps the result");
        assert!(!problem);
        assert!(line.contains("moved to Trash"), "{line}");
        assert!(!line.contains("reclaimed"), "{line}");

        app.active_operation_scope = Some("clean".into());
        app.worker_tx
            .send(WorkerMessage::OperationFinished(Err(
                "the item changed after the review".into(),
            )))
            .expect("send");
        app.poll_workers(&ctx);
        let (line, problem) = app.smart_clean_state.last_result.clone().expect("result");
        assert!(problem);
        assert!(line.starts_with("Cleanup not completed"), "{line}");
    }

    #[test]
    fn a_banner_that_moves_the_page_holds_clicks_back_until_it_settles() {
        let ctx = egui::Context::default();
        let mut app = TuxMaidGuiApp::new();
        app.language = Language::English;
        app.current_tab = NavTab::SmartClean;
        // No scan of the real home: only the page's own buttons are used.
        app.auto_started.insert(NavTab::SmartClean);
        app.disk_stats_loaded = true;
        for _ in 0..3 {
            frame_texts(&mut app, &ctx, Vec::new());
        }
        let click = |app: &mut TuxMaidGuiApp, pos: egui::Pos2| {
            frame_texts(app, &ctx, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame_texts(
                    app,
                    &ctx,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };

        // A result arrives and its banner pushes the page down.
        app.set_error("fixture failure");
        let texts = frame_texts(&mut app, &ctx, Vec::new());
        let deep = texts
            .iter()
            .find(|(text, _)| text == "Deep")
            .map(|(_, rect)| rect.center())
            .expect("the Deep profile button");
        click(&mut app, deep);
        assert_eq!(
            app.smart_clean_state.profile,
            tuxmaid_core::models::CleanupProfile::Safe,
            "a click right after the page moved must not land on what is now under the pointer"
        );

        std::thread::sleep(crate::banners::BANNER_SETTLE + std::time::Duration::from_millis(50));
        frame_texts(&mut app, &ctx, Vec::new());
        click(&mut app, deep);
        assert_eq!(
            app.smart_clean_state.profile,
            tuxmaid_core::models::CleanupProfile::Deep,
            "once settled, the page takes clicks again"
        );
    }
}
