//! Path policy: lexical validation, protected roots, cleanup allow-roots, ownership and
//! symlink-ancestor checks.
//!
//! Every table in this module was written for Linux and the XDG base-directory layout. Allow-root
//! matching is exact; protection (deny) matching ignores letter case, so a differently cased
//! spelling can only ever be refused, never admitted.

use std::collections::HashSet;
use std::fmt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use tuxmaid_linux::xdg::{self, UserDir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSafetyError {
    EmptyOrSuspicious(String),
    ProtectedPath(PathBuf),
    OutsideCleanupRoots(PathBuf),
    SymlinkedAncestor(PathBuf),
    OutsideTrashRoots(PathBuf),
    ProtectedHomeAnchor(PathBuf),
    ProtectedApplicationData(PathBuf),
    ProtectedBundle(PathBuf),
    NotOwnedByCurrentUser(PathBuf),
    TargetUnavailable(PathBuf),
}

impl fmt::Display for PathSafetyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyOrSuspicious(msg) => write!(f, "empty or suspicious path: {msg}"),
            Self::ProtectedPath(p) => write!(f, "protected path: {}", p.display()),
            Self::OutsideCleanupRoots(p) => write!(f, "outside cleanup roots: {}", p.display()),
            Self::SymlinkedAncestor(p) => {
                write!(f, "symlinked ancestor is not allowed: {}", p.display())
            }
            Self::OutsideTrashRoots(p) => {
                write!(f, "outside Trash candidate roots: {}", p.display())
            }
            Self::ProtectedHomeAnchor(p) => write!(f, "protected home anchor: {}", p.display()),
            Self::ProtectedApplicationData(p) => {
                write!(f, "protected application data: {}", p.display())
            }
            Self::ProtectedBundle(p) => {
                write!(f, "protected credential or managed data: {}", p.display())
            }
            Self::NotOwnedByCurrentUser(p) => write!(
                f,
                "target is not owned by the current user: {}",
                p.display()
            ),
            Self::TargetUnavailable(p) => write!(f, "target is unavailable: {}", p.display()),
        }
    }
}

impl std::error::Error for PathSafetyError {}

/// System roots that are never a deletion target themselves.
pub const HARD_BLOCKED_ROOTS: &[&str] = &[
    "/",
    "/bin",
    "/boot",
    "/dev",
    "/efi",
    "/etc",
    "/home",
    "/lib",
    "/lib32",
    "/lib64",
    "/libx32",
    "/media",
    "/mnt",
    "/nix",
    "/opt",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/snap",
    "/srv",
    "/sys",
    "/tmp",
    "/usr",
    "/var",
    "/var/tmp",
    "/var/cache",
    "/var/lib",
    "/var/log",
];

/// Shared temporary roots. Only user-owned entries *below* them can be cleanup targets, and only
/// after the temporary-file scanner proved them old and not in use.
pub const SHARED_TEMP_ROOTS: &[&str] = &["/tmp", "/var/tmp"];

pub struct PathSafety {
    pub hard_blocked: HashSet<PathBuf>,
    pub allowed_roots: Vec<PathBuf>,
}

impl Default for PathSafety {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl PathSafety {
    pub fn new(extra_allowed_roots: Vec<PathBuf>) -> Self {
        let hard_blocked: HashSet<PathBuf> = HARD_BLOCKED_ROOTS.iter().map(PathBuf::from).collect();

        let mut allowed_roots = Vec::new();
        if let Some(cache) = xdg::cache_home() {
            // Regenerable per-user caches. The cache home itself is never a target (it is the
            // allow-root, and `remove_path` refuses allow-roots); its children are.
            allowed_roots.push(cache);
        }
        if let Some(trash) = crate::trash::home_trash_root() {
            // Items listed one by one in a reviewed "empty Trash" plan.
            allowed_roots.push(trash.join("files"));
        }
        if let Some(home) = dirs_home() {
            allowed_roots.extend(
                [
                    ".npm/_cacache",
                    ".npm/_npx",
                    ".npm/_logs",
                    ".gradle/caches",
                    ".cargo/registry/cache",
                    ".cargo/git/db",
                    ".bun/install/cache",
                    ".local/share/pnpm/store",
                    ".pub-cache/_temp",
                ]
                .iter()
                .map(|relative| home.join(relative)),
            );
        }
        allowed_roots.extend(extra_allowed_roots);

        Self {
            hard_blocked,
            allowed_roots,
        }
    }

    pub fn lexical(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = raw.as_ref();
        let raw_str = path.to_string_lossy();
        if raw_str.is_empty()
            || raw_str.contains('\0')
            || raw_str.contains('\n')
            || raw_str.contains('\r')
        {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "empty or null/newline characters".into(),
            ));
        }

        let expanded = if raw_str.starts_with('~') {
            if let Some(home) = dirs_home() {
                if raw_str == "~" {
                    home
                } else if let Some(stripped) = raw_str.strip_prefix("~/") {
                    home.join(stripped)
                } else {
                    return Err(PathSafetyError::EmptyOrSuspicious(format!(
                        "unsupported user tilde expansion: {raw_str}"
                    )));
                }
            } else {
                return Err(PathSafetyError::EmptyOrSuspicious(
                    "home directory unavailable".into(),
                ));
            }
        } else {
            path.to_path_buf()
        };

        if !expanded.is_absolute() {
            return Err(PathSafetyError::EmptyOrSuspicious(format!(
                "path must be absolute: {raw_str}"
            )));
        }

        // Normalize lexical components without following symlinks.
        let mut normalized = PathBuf::new();
        for component in expanded.components() {
            match component {
                Component::Prefix(p) => normalized.push(p.as_os_str()),
                Component::RootDir => normalized.push("/"),
                Component::CurDir => {}
                Component::ParentDir => {
                    return Err(PathSafetyError::EmptyOrSuspicious(format!(
                        "parent traversal '..' rejected: {raw_str}"
                    )));
                }
                Component::Normal(c) => normalized.push(c),
            }
        }

        Ok(normalized)
    }

    pub fn reject_symlink_ancestors(path: &Path) -> Result<(), PathSafetyError> {
        let mut current = path.parent();
        while let Some(parent) = current {
            if parent == Path::new("/") || parent.as_os_str().is_empty() {
                break;
            }
            match std::fs::symlink_metadata(parent) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(PathSafetyError::SymlinkedAncestor(parent.to_path_buf()));
                }
                Ok(_) => {}
                // A missing ancestor cannot redirect anything. Any other failure (for example a
                // permission error) means the ancestor could not be proven to be a real directory.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(PathSafetyError::TargetUnavailable(parent.to_path_buf())),
            }
            current = parent.parent();
        }
        Ok(())
    }

    /// Validate a path a cleanup rule wants to delete permanently.
    pub fn validate_deletion_path(
        &self,
        raw: impl AsRef<Path>,
    ) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        if self.hard_blocked.contains(&path) {
            return Err(PathSafetyError::ProtectedPath(path));
        }
        let in_allowed_root = self
            .allowed_roots
            .iter()
            .any(|root| path == *root || path.starts_with(root));
        let in_cache_leaf = Self::allowed_browser_or_electron_cache(&path);
        let allowed = in_allowed_root
            || in_cache_leaf
            || Self::allowed_shared_temp_entry(&path)
            || Self::allowed_crash_report(&path);
        if !allowed {
            return Err(PathSafetyError::OutsideCleanupRoots(path));
        }

        if let Some(home) = dirs_home() {
            if path == home {
                return Err(PathSafetyError::ProtectedPath(path));
            }
            // A protected root (credentials, application data) is refused unless the path is
            // inside an exact cleanup root or a recognized disposable cache leaf.
            if !in_allowed_root
                && !in_cache_leaf
                && protected_home_roots(&home)
                    .iter()
                    .any(|root| starts_with_ignoring_case(&path, root))
            {
                return Err(PathSafetyError::ProtectedPath(path));
            }
        }

        Self::reject_symlink_ancestors(&path)?;
        Ok(path)
    }

    /// A direct child of `/tmp` or `/var/tmp` (never the root itself, never a deeper path).
    /// The temporary-file rule only offers top-level entries; ownership and age are enforced by
    /// that rule and by the descriptor-anchored removal. Deeper paths stay outside the allow-list
    /// so that `/tmp` never becomes a general-purpose deletion root.
    fn allowed_shared_temp_entry(path: &Path) -> bool {
        SHARED_TEMP_ROOTS
            .iter()
            .any(|root| path.parent() == Some(Path::new(root)))
    }

    /// A file directly below `/var/crash` (Apport). Ownership is enforced by the removal.
    fn allowed_crash_report(path: &Path) -> bool {
        path.parent() == Some(Path::new(crate::scanner::CRASH_DIR))
    }

    /// Validate a Smart Clean item that moves to the Trash (installers, archives in Downloads or
    /// on the Desktop).
    pub fn validate_trash_candidate(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        let home = dirs_home()
            .ok_or_else(|| PathSafetyError::EmptyOrSuspicious("no home directory".into()))?;
        let roots: Vec<PathBuf> = [UserDir::Download, UserDir::Desktop]
            .into_iter()
            .filter_map(xdg::user_dir)
            .collect();
        let allowed = roots
            .iter()
            .any(|root| path.starts_with(root) && path != *root);
        if !allowed {
            return Err(PathSafetyError::OutsideTrashRoots(path));
        }
        if has_protected_component(&home, &path) {
            return Err(PathSafetyError::ProtectedBundle(path));
        }

        Self::reject_symlink_ancestors(&path)?;
        let _ = Self::require_user_owned_entry(&path)?;
        Ok(path)
    }

    pub fn validate_download_candidate(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        let home = dirs_home()
            .ok_or_else(|| PathSafetyError::EmptyOrSuspicious("no home directory".into()))?;
        let downloads = xdg::user_dir(UserDir::Download)
            .ok_or_else(|| PathSafetyError::EmptyOrSuspicious("no downloads directory".into()))?;
        if !path.starts_with(&downloads) || path == downloads {
            return Err(PathSafetyError::OutsideTrashRoots(path));
        }
        if has_protected_component(&home, &path) {
            return Err(PathSafetyError::ProtectedBundle(path));
        }
        Self::reject_symlink_ancestors(&path)?;
        let meta = Self::require_user_owned_entry(&path)?;
        if meta.is_dir() {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "download cleanup only accepts files".into(),
            ));
        }
        Ok(path)
    }

    pub fn validate_user_file_candidate(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::validate_analyzer_candidate(raw)?;
        let meta = Self::require_user_owned_entry(&path)?;
        if meta.is_dir() {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "file cleanup only accepts regular files".into(),
            ));
        }
        Ok(path)
    }

    /// A restore source must be a direct child of the `files` directory of a Trash of the current
    /// user (home Trash or a per-mount Trash).
    pub fn validate_restore_source(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        let parent = path
            .parent()
            .ok_or_else(|| PathSafetyError::OutsideTrashRoots(path.clone()))?;
        if !crate::trash::is_trash_files_dir(parent) {
            return Err(PathSafetyError::OutsideTrashRoots(path));
        }
        Self::reject_symlink_ancestors(&path)?;
        let _ = Self::require_user_owned_entry(&path)?;
        Ok(path)
    }

    pub fn validate_restore_destination(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        let home = dirs_home()
            .ok_or_else(|| PathSafetyError::EmptyOrSuspicious("no home directory".into()))?;
        if !path.starts_with(&home) || path == home {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "restore destination must be below the current user's home".into(),
            ));
        }
        Self::reject_symlink_ancestors(&path)?;
        let parent = path.parent().ok_or_else(|| {
            PathSafetyError::EmptyOrSuspicious("destination has no parent".into())
        })?;
        let meta = std::fs::symlink_metadata(parent)
            .map_err(|_| PathSafetyError::TargetUnavailable(parent.to_path_buf()))?;
        let uid = current_uid();
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
            return Err(PathSafetyError::NotOwnedByCurrentUser(parent.to_path_buf()));
        }
        Ok(path)
    }

    fn require_user_owned_entry(path: &Path) -> Result<std::fs::Metadata, PathSafetyError> {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|_| PathSafetyError::TargetUnavailable(path.to_path_buf()))?;
        if meta.file_type().is_symlink() {
            return Err(PathSafetyError::SymlinkedAncestor(path.to_path_buf()));
        }
        if meta.uid() != current_uid() {
            return Err(PathSafetyError::NotOwnedByCurrentUser(path.to_path_buf()));
        }
        Ok(meta)
    }

    /// Validate an item the user selected by hand in a storage view (treemap, large files,
    /// duplicates). It moves to the Trash, never to permanent deletion.
    pub fn validate_analyzer_candidate(raw: impl AsRef<Path>) -> Result<PathBuf, PathSafetyError> {
        let path = Self::lexical(raw)?;
        let home = dirs_home()
            .ok_or_else(|| PathSafetyError::EmptyOrSuspicious("no home directory".into()))?;

        if !path.starts_with(&home) || path == home {
            return Err(PathSafetyError::EmptyOrSuspicious(
                "analyzer target must be an item below the current user's home".into(),
            ));
        }

        // Each user directory is an anchor: its contents may be selected, the folder itself not.
        for anchor in protected_home_anchors(&home) {
            if same_path_ignoring_case(&path, &anchor) {
                return Err(PathSafetyError::ProtectedHomeAnchor(path));
            }
        }

        if protected_application_roots(&home)
            .iter()
            .any(|root| starts_with_ignoring_case(&path, root))
        {
            return Err(PathSafetyError::ProtectedApplicationData(path));
        }

        if protected_home_roots(&home)
            .iter()
            .any(|root| starts_with_ignoring_case(&path, root))
        {
            return Err(PathSafetyError::ProtectedPath(path));
        }

        if has_protected_component(&home, &path) {
            return Err(PathSafetyError::ProtectedBundle(path));
        }

        Self::reject_symlink_ancestors(&path)?;

        let meta = std::fs::symlink_metadata(&path)
            .map_err(|_| PathSafetyError::TargetUnavailable(path.clone()))?;
        if meta.file_type().is_symlink() {
            return Err(PathSafetyError::SymlinkedAncestor(path));
        }
        if meta.uid() != current_uid() {
            return Err(PathSafetyError::NotOwnedByCurrentUser(path));
        }

        Ok(path)
    }

    /// Disposable cache leaves of Chromium-family browsers and Electron applications that keep
    /// them below `$XDG_CONFIG_HOME` instead of the cache home.
    fn allowed_browser_or_electron_cache(path: &Path) -> bool {
        let Some(config) = xdg::config_home() else {
            return false;
        };
        let leaves = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
            "GrShaderCache",
            "GraphiteDawnCache",
            "ShaderCache",
            "Media Cache",
        ];

        for root in CHROMIUM_CONFIG_ROOTS.iter().map(|r| config.join(r)) {
            if let Ok(rel) = path.strip_prefix(&root) {
                let parts: Vec<_> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect();
                if parts.len() >= 2 {
                    let profile = &parts[0];
                    let leaf = &parts[1];
                    if is_chromium_profile_name(profile) && leaves.contains(&leaf.as_str()) {
                        return true;
                    }
                }
                // Browser-wide shader caches live next to the profiles.
                if !parts.is_empty()
                    && ["GrShaderCache", "ShaderCache", "GraphiteDawnCache"]
                        .contains(&parts[0].as_str())
                {
                    return true;
                }
            }
        }

        let app_leaves = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnCache",
            "DawnGraphiteCache",
            "GrShaderCache",
            "ShaderCache",
            "Media Cache",
            "CachedData",
            "CachedExtensionVSIXs",
            "CachedProfilesData",
            "logs",
        ];
        for name in ELECTRON_CONFIG_APPS {
            let app_root = config.join(name);
            for leaf in app_leaves {
                let allowed_root = app_root.join(leaf);
                if path == allowed_root || path.starts_with(&allowed_root) {
                    return true;
                }
            }
        }

        false
    }
}

/// Chromium-family browser roots below `$XDG_CONFIG_HOME`.
pub const CHROMIUM_CONFIG_ROOTS: &[&str] = &[
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "chromium",
    "BraveSoftware/Brave-Browser",
    "microsoft-edge",
    "microsoft-edge-beta",
    "vivaldi",
    "opera",
];

/// Electron applications whose cache leaves below `$XDG_CONFIG_HOME` are disposable.
pub const ELECTRON_CONFIG_APPS: &[&str] = &[
    "Code",
    "Code - OSS",
    "Code - Insiders",
    "VSCodium",
    "Cursor",
    "Slack",
    "discord",
    "Signal",
    "Element",
];

/// `Default`, `Guest Profile`, `System Profile` or `Profile <n>`.
pub fn is_chromium_profile_name(profile: &str) -> bool {
    profile == "Default"
        || profile == "Guest Profile"
        || profile == "System Profile"
        || profile
            .strip_prefix("Profile ")
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions.
    unsafe { libc::getuid() }
}

/// The current user's home folder, taken from `HOME`.
///
/// `HOME` is deliberately the source: the test harness and the sandboxed test runner isolate every
/// destructive test by pointing `HOME` (and every `XDG_*` base variable) at a disposable fixture,
/// so resolving the home folder from the account database instead would aim those tests at the
/// real home folder.
pub fn dirs_home() -> Option<PathBuf> {
    xdg::home()
}

/// The user directories (Desktop, Downloads, Documents, …) and the home directory's well-known
/// top-level folders. Each is an anchor: never a target as a whole.
pub fn protected_home_anchors(home: &Path) -> Vec<PathBuf> {
    let mut anchors: Vec<PathBuf> = UserDir::ALL.into_iter().filter_map(xdg::user_dir).collect();
    anchors.extend(
        [
            "Desktop",
            "Documents",
            "Downloads",
            "Music",
            "Pictures",
            "Videos",
            "Templates",
            "Public",
            "bin",
            ".local",
            ".local/bin",
            ".cache",
        ]
        .iter()
        .map(|relative| home.join(relative)),
    );
    anchors
}

/// Per-application data that holds settings, profiles or sandboxed app state. User-file cleanup
/// never selects anything inside it.
pub fn protected_application_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(config) = xdg::config_home() {
        roots.push(config);
    }
    if let Some(data) = xdg::data_home() {
        roots.push(data);
    }
    if let Some(state) = xdg::state_home() {
        roots.push(state);
    }
    roots.extend(
        [".var/app", "snap", ".mozilla", ".thunderbird", ".pki"]
            .iter()
            .map(|relative| home.join(relative)),
    );
    roots
}

/// Credential, key, history and wallet locations below the home folder that no user-file
/// cleanup may move, even when the user selects them by hand.
pub fn protected_home_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = [
        ".ssh",
        ".gnupg",
        ".aws",
        ".kube",
        ".docker",
        ".azure",
        ".gcloud",
        ".config",
        ".config/gcloud",
        ".terraform.d",
        ".password-store",
        ".local/share",
        ".local/state",
        ".local/share/keyrings",
        ".mozilla",
        ".thunderbird",
        ".pki",
        ".var/app",
        "snap",
        ".1password",
        ".bitwarden",
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".git-credentials",
        ".gitconfig",
        ".vault-token",
        ".zsh_history",
        ".bash_history",
        ".histfile",
        ".python_history",
        ".zshrc",
        ".zshenv",
        ".zprofile",
        ".bashrc",
        ".bash_profile",
        ".bash_logout",
        ".profile",
        ".xprofile",
        ".xinitrc",
        ".Xauthority",
        ".ICEauthority",
        ".android",
        ".cargo/credentials",
        ".cargo/credentials.toml",
        ".gradle/gradle.properties",
        ".m2/settings.xml",
        ".m2/settings-security.xml",
        ".electrum",
        ".bitcoin",
        ".ethereum",
        ".monero",
        ".lima",
        ".colima",
        ".minikube",
        ".ollama",
        ".vagrant.d",
        "VirtualBox VMs",
        ".wine",
    ]
    .iter()
    .map(|relative| home.join(relative))
    .collect();
    if let Some(config) = xdg::config_home() {
        roots.push(config.join("tuxmaid"));
    }
    if let Some(state) = xdg::state_home() {
        roots.push(state.join("tuxmaid"));
    }
    if let Some(trash) = crate::trash::home_trash_root() {
        roots.push(trash);
    }
    roots
}

/// File-name suffixes of credential stores and key material. Such a file is never a user-file
/// cleanup candidate, even as a duplicate or an old file.
pub const CREDENTIAL_SUFFIXES: &[&str] = &[
    ".kdbx",
    ".kdb",
    ".keystore",
    ".jks",
    ".p12",
    ".pfx",
    ".keychain",
    ".gpg-agent",
    ".ovpn",
    "wallet.dat",
];

/// Folder names whose contents are one managed unit (virtual machines, version-control
/// metadata). A file inside one is never offered on its own.
const PROTECTED_CONTAINER_NAMES: &[&str] = &[
    "virtualbox vms",
    ".git",
    ".hg",
    ".svn",
    ".vagrant",
    ".snapshots",
];

/// Suffixes of managed containers (VM disk bundles) that are never entered.
pub const PROTECTED_PACKAGE_SUFFIXES: &[&str] = &[".vmwarevm", ".vbox-prev"];

/// Whether one path component names a managed container (case-insensitive).
pub fn is_protected_package_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    PROTECTED_PACKAGE_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix))
        || PROTECTED_CONTAINER_NAMES.contains(&lower.as_str())
}

/// Component-wise prefix test that ignores letter case.
///
/// Use it only to *deny* (protect) a path. Allow-root matching stays exact, so a differently cased
/// spelling can only ever be refused, never admitted.
pub fn starts_with_ignoring_case(path: &Path, root: &Path) -> bool {
    let mut path_components = path.components();
    for root_component in root.components() {
        let Some(path_component) = path_components.next() else {
            return false;
        };
        if path_component.as_os_str().to_string_lossy().to_lowercase()
            != root_component.as_os_str().to_string_lossy().to_lowercase()
        {
            return false;
        }
    }
    true
}

/// Whole-path equality that ignores letter case. Deny-side only, like
/// [`starts_with_ignoring_case`].
pub fn same_path_ignoring_case(a: &Path, b: &Path) -> bool {
    a.components().count() == b.components().count() && starts_with_ignoring_case(a, b)
}

/// A path is refused when any folder above it is a managed container, or when it is itself a
/// credential store.
fn has_protected_component(home: &Path, path: &Path) -> bool {
    // A credential store is refused wherever it lives, including user directories that
    // `user-dirs.dirs` places outside the home folder.
    if is_credential_file_name(path) {
        return true;
    }
    let Ok(rel) = path.strip_prefix(home) else {
        return false;
    };
    let components: Vec<String> = rel
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect();
    let Some((last, ancestors)) = components.split_last() else {
        return false;
    };
    let last = last.to_lowercase();
    ancestors.iter().any(|name| is_protected_package_name(name))
        || CREDENTIAL_SUFFIXES
            .iter()
            .any(|suffix| last.ends_with(suffix))
}

/// Whether a file name is a credential store or key material ([`CREDENTIAL_SUFFIXES`]).
pub fn is_credential_file_name(path: &Path) -> bool {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .is_some_and(|name| {
            CREDENTIAL_SUFFIXES
                .iter()
                .any(|suffix| name.ends_with(suffix))
        })
}

/// Refuse a Trash target whose native path cannot be written back losslessly.
///
/// The review plan, the audit record and the History restore path all carry strings. A non-UTF-8
/// name would be flattened by `to_string_lossy` into a path that is not the one the user reviewed,
/// and a successful move could not be restored to its exact original name. Until review and
/// recovery can represent such a path, every Trash boundary fails closed instead of authorizing a
/// lossy move — before anything is moved and before any authorization is asked for.
pub fn require_utf8_trash_target(path: &Path) -> Result<(), String> {
    if path.to_str().is_none() {
        return Err(format!(
            "Trash requires a UTF-8 target path: {}",
            path.display()
        ));
    }
    Ok(())
}

/// Exact cache roots a reviewed manual fallback may empty when the owning tool's own clean
/// command is unavailable.
pub fn manual_cache_allowed(manager: &str, path: &Path) -> bool {
    let (Some(home), Some(cache)) = (dirs_home(), xdg::cache_home()) else {
        return false;
    };
    let norm = match PathSafety::lexical(path) {
        Ok(p) => p,
        Err(_) => return false,
    };

    let exact: Vec<PathBuf> = match manager.to_lowercase().as_str() {
        "npm" => vec![home.join(".npm/_cacache"), home.join(".npm/_npx")],
        "pip" => vec![cache.join("pip")],
        "pipx" => vec![cache.join("pipx"), home.join(".local/pipx/.cache")],
        "bun" => vec![home.join(".bun/install/cache")],
        "go" => vec![cache.join("go-build")],
        "gradle" => vec![home.join(".gradle/caches")],
        "cargo-registry" => vec![home.join(".cargo/registry/cache")],
        "cargo-git" => vec![home.join(".cargo/git/db")],
        "yarn" => vec![cache.join("yarn")],
        "pnpm" => vec![home.join(".local/share/pnpm/store"), cache.join("pnpm")],
        "composer" => vec![cache.join("composer")],
        "uv" => vec![cache.join("uv")],
        "pub" => vec![home.join(".pub-cache/_temp")],
        _ => return false,
    };
    exact.contains(&norm)
}
