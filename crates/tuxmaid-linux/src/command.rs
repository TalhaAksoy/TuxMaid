//! A narrow, shell-free external command runner.
//!
//! Every command TuxMaid runs goes through [`run`]:
//!
//! - the program is an absolute path found in a fixed list of system directories, never through a
//!   user-controlled `PATH`, so a planted `~/.local/bin/pacman` cannot be executed in its place;
//! - arguments are passed as an argument vector, never through a shell, so no value is ever
//!   interpolated into a command line;
//! - the environment is cleared and rebuilt with a fixed `PATH` and the `C` locale, so parsers read
//!   stable, untranslated output;
//! - output is capped, the child runs in its own process group, and the whole group is killed on
//!   timeout or cancellation.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Directories searched for system tools, in order: the package manager's own directories only.
/// `/usr/local` is absent because it is often handed to an ordinary user (Homebrew on Linux,
/// `make install` without sudo), and every tool TuxMaid runs ships in the distribution's packages.
pub const SYSTEM_BIN_DIRS: &[&str] = &["/usr/bin", "/bin", "/usr/sbin", "/sbin"];

/// Default cap for captured stdout/stderr per stream.
pub const DEFAULT_OUTPUT_LIMIT: usize = 32 * 1024 * 1024;

/// The fixed `PATH` given to child processes.
const CHILD_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// Locate a system tool by its bare name in [`SYSTEM_BIN_DIRS`].
///
/// A name containing `/` is refused, so a caller can never smuggle a relative path through here.
pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        return None;
    }
    SYSTEM_BIN_DIRS
        .iter()
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| is_executable_file(candidate))
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Shared cancellation flag a long-running command observes.
#[derive(Clone, Debug, Default)]
pub struct CommandCancel(Arc<AtomicBool>);

impl CommandCancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// One command to run.
#[derive(Clone, Debug)]
pub struct CommandSpec {
    program: PathBuf,
    args: Vec<OsString>,
    timeout: Duration,
    output_limit: usize,
    extra_env: Vec<(OsString, OsString)>,
    stdin: Option<Vec<u8>>,
}

impl CommandSpec {
    /// A command for an absolute program path. Relative paths are refused by [`run`].
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            timeout: Duration::from_secs(30),
            output_limit: DEFAULT_OUTPUT_LIMIT,
            extra_env: Vec::new(),
            stdin: None,
        }
    }

    /// A command for a system tool found by [`find_program`].
    pub fn system(name: &str) -> Option<Self> {
        find_program(name).map(Self::new)
    }

    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.args.push(arg.as_ref().to_os_string());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|a| a.as_ref().to_os_string()));
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn output_limit(mut self, limit: usize) -> Self {
        self.output_limit = limit;
        self
    }

    /// Add one environment variable on top of the fixed minimal environment.
    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.extra_env
            .push((key.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    pub fn stdin(mut self, bytes: Vec<u8>) -> Self {
        self.stdin = Some(bytes);
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    pub fn arguments(&self) -> &[OsString] {
        &self.args
    }
}

/// Captured result of a finished command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit code, or `128 + signal` when the child was killed by a signal.
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    RelativeProgram(PathBuf),
    Spawn(String),
    TimedOut(Duration),
    Cancelled,
    Io(String),
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RelativeProgram(p) => {
                write!(f, "program must be an absolute path: {}", p.display())
            }
            Self::Spawn(e) => write!(f, "could not start command: {e}"),
            Self::TimedOut(d) => write!(f, "command timed out after {}s", d.as_secs()),
            Self::Cancelled => write!(f, "command cancelled"),
            Self::Io(e) => write!(f, "command I/O error: {e}"),
        }
    }
}

impl std::error::Error for CommandError {}

/// Run a command to completion.
pub fn run(spec: &CommandSpec) -> Result<CommandOutput, CommandError> {
    run_cancellable(spec, None)
}

/// Run a command, killing its process group when `cancel` is set.
pub fn run_cancellable(
    spec: &CommandSpec,
    cancel: Option<&CommandCancel>,
) -> Result<CommandOutput, CommandError> {
    if !spec.program.is_absolute() {
        return Err(CommandError::RelativeProgram(spec.program.clone()));
    }
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .env_clear()
        .env("PATH", CHILD_PATH)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    for (key, value) in &spec.extra_env {
        command.env(key, value);
    }
    // A fresh process group lets a timeout or cancellation terminate every descendant.
    command.process_group(0);

    let mut child = command
        .spawn()
        .map_err(|error| CommandError::Spawn(error.to_string()))?;
    let pgid = child.id() as libc::pid_t;

    if let Some(bytes) = spec.stdin.clone() {
        if let Some(mut stdin) = child.stdin.take() {
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(&bytes);
            });
        }
    }

    let limit = spec.output_limit;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_reader = std::thread::spawn(move || read_capped(stdout, limit));
    let err_reader = std::thread::spawn(move || read_capped(stderr, limit.min(1024 * 1024)));

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                kill_group(pgid);
                let _ = child.wait();
                return Err(CommandError::Io(error.to_string()));
            }
        }
        if cancel.is_some_and(CommandCancel::is_cancelled) {
            kill_group(pgid);
            let _ = child.wait();
            return Err(CommandError::Cancelled);
        }
        if started.elapsed() >= spec.timeout {
            kill_group(pgid);
            let _ = child.wait();
            return Err(CommandError::TimedOut(spec.timeout));
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    let (stdout, stdout_truncated) = out_reader.join().unwrap_or_default();
    let (stderr, _) = err_reader.join().unwrap_or_default();
    use std::os::unix::process::ExitStatusExt;
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
    Ok(CommandOutput {
        status: code,
        stdout,
        stderr,
        stdout_truncated,
    })
}

fn kill_group(pgid: libc::pid_t) {
    if pgid > 0 {
        // SAFETY: killpg only sends a signal; a stale group id fails with ESRCH.
        unsafe {
            libc::killpg(pgid, libc::SIGKILL);
        }
    }
}

fn read_capped<R: Read>(stream: Option<R>, limit: usize) -> (String, bool) {
    let Some(mut stream) = stream else {
        return (String::new(), false);
    };
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let mut truncated = false;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buffer.len() < limit {
                    let take = n.min(limit - buffer.len());
                    buffer.extend_from_slice(&chunk[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    // Keep draining so the child never blocks on a full pipe.
                    truncated = true;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&buffer).into_owned(), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_program_is_refused_before_spawning() {
        let spec = CommandSpec::new("true");
        assert_eq!(
            run(&spec),
            Err(CommandError::RelativeProgram(PathBuf::from("true")))
        );
    }

    #[test]
    fn find_program_refuses_paths_and_finds_system_tools() {
        assert_eq!(find_program("../bin/sh"), None);
        assert_eq!(find_program("/bin/sh"), None);
        assert_eq!(find_program(""), None);
        assert!(find_program("sh").is_some(), "sh exists in a system dir");
    }

    #[test]
    fn arguments_are_never_interpreted_by_a_shell() {
        let spec = CommandSpec::system("echo")
            .expect("echo")
            .arg("$(touch /tmp/tuxmaid-should-not-exist); `id`");
        let output = run(&spec).expect("echo runs");
        assert_eq!(
            output.stdout.trim(),
            "$(touch /tmp/tuxmaid-should-not-exist); `id`"
        );
        assert!(!Path::new("/tmp/tuxmaid-should-not-exist").exists());
    }

    #[test]
    fn the_environment_is_minimal_and_in_the_c_locale() {
        let spec = CommandSpec::system("env").expect("env");
        let output = run(&spec).expect("env runs");
        let mut keys: Vec<&str> = output
            .stdout
            .lines()
            .filter_map(|line| line.split('=').next())
            .collect();
        keys.sort();
        assert_eq!(keys, vec!["LANG", "LC_ALL", "PATH"]);
    }

    #[test]
    fn a_timeout_kills_the_child_and_reports_failure() {
        let spec = CommandSpec::system("sleep")
            .expect("sleep")
            .arg("5")
            .timeout(Duration::from_millis(100));
        let started = Instant::now();
        assert_eq!(
            run(&spec),
            Err(CommandError::TimedOut(Duration::from_millis(100)))
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn cancellation_is_an_error_not_a_partial_success() {
        let cancel = CommandCancel::new();
        cancel.cancel();
        let spec = CommandSpec::system("sleep").expect("sleep").arg("5");
        assert_eq!(
            run_cancellable(&spec, Some(&cancel)),
            Err(CommandError::Cancelled)
        );
    }

    #[test]
    fn output_is_capped() {
        let spec = CommandSpec::system("head")
            .expect("head")
            .args(["-c", "100000", "/dev/zero"])
            .output_limit(1000);
        let output = run(&spec).expect("head runs");
        assert_eq!(output.stdout.len(), 1000);
        assert!(output.stdout_truncated);
    }

    #[test]
    fn exit_codes_are_reported() {
        let spec = CommandSpec::system("false").expect("false");
        let output = run(&spec).expect("false runs");
        assert!(!output.success());
        assert_eq!(output.status, 1);
    }
}
