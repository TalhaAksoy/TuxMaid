//! Race-resistant process signalling.
//!
//! A PID alone does not name a process: once it exits, the kernel can hand the same number to an
//! unrelated program. TuxMaid therefore identifies a process by **PID + start time** (clock ticks
//! after boot from `/proc/<pid>/stat`) and signals it through a **pidfd**:
//!
//! 1. `pidfd_open(pid)` pins the process the PID names *now*;
//! 2. the start time and owner are read again and compared with the reviewed identity — if the
//!    PID was reused before step 1, the start time differs and nothing is sent;
//! 3. `pidfd_send_signal` delivers the signal to the pinned process. If it exited after step 1 the
//!    kernel reports `ESRCH` instead of signalling a newcomer that reused the number.
//!
//! The pidfd closes the window a `kill(pid)` would leave open between the check and the signal.

use std::io;

use crate::procfs;

/// What a reviewed process must still be at signal time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: i32,
    pub start_ticks: u64,
    pub uid: u32,
}

/// The signals TuxMaid may send. There is deliberately no generic signal number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopSignal {
    /// Graceful request (`SIGTERM`). Never escalates on its own.
    Terminate,
    /// Immediate stop (`SIGKILL`). Only after its own explicit review.
    Kill,
}

impl StopSignal {
    fn number(self) -> libc::c_int {
        match self {
            Self::Terminate => libc::SIGTERM,
            Self::Kill => libc::SIGKILL,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Terminate => "SIGTERM",
            Self::Kill => "SIGKILL",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SignalError {
    /// The PID now names another process (reused PID) or the process is gone.
    IdentityChanged,
    /// The process belongs to another user.
    NotOwned,
    /// PID 0/1, negative or the caller itself.
    Refused(&'static str),
    /// The kernel lacks pidfd support; signalling without it would reopen the reuse race.
    PidfdUnsupported,
    Os(i32),
}

impl std::fmt::Display for SignalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IdentityChanged => {
                write!(
                    f,
                    "the process exited or its PID now names a different process"
                )
            }
            Self::NotOwned => write!(f, "the process is not owned by the current user"),
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::PidfdUnsupported => write!(
                f,
                "this kernel does not support pidfd; signalling is refused to avoid PID reuse races"
            ),
            Self::Os(code) => write!(f, "{}", io::Error::from_raw_os_error(*code)),
        }
    }
}

impl std::error::Error for SignalError {}

/// Read the identity of a live process.
pub fn identity_of(pid: i32) -> io::Result<ProcessIdentity> {
    let stat = procfs::read_stat(pid)?;
    let status = procfs::read_status(pid)?;
    Ok(ProcessIdentity {
        pid,
        start_ticks: stat.start_ticks,
        uid: status.real_uid,
    })
}

struct Pidfd(libc::c_int);

impl Drop for Pidfd {
    fn drop(&mut self) {
        // SAFETY: closing a descriptor this guard owns.
        unsafe {
            libc::close(self.0);
        }
    }
}

fn pidfd_open(pid: i32) -> Result<Pidfd, SignalError> {
    // SAFETY: raw syscall with integer arguments; the result is a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        let errno = io::Error::last_os_error().raw_os_error().unwrap_or(0);
        return Err(match errno {
            libc::ESRCH => SignalError::IdentityChanged,
            libc::ENOSYS => SignalError::PidfdUnsupported,
            other => SignalError::Os(other),
        });
    }
    // pidfd_open sets O_CLOEXEC on the new descriptor by definition.
    Ok(Pidfd(fd as libc::c_int))
}

/// Send `signal` to the process `expected` describes, only if it is still that process and is
/// owned by the current user.
pub fn signal_verified(expected: &ProcessIdentity, signal: StopSignal) -> Result<(), SignalError> {
    if expected.pid <= 1 {
        return Err(SignalError::Refused(
            "PID 0/1 and negative PIDs are never signalled",
        ));
    }
    if expected.pid as u32 == std::process::id() {
        return Err(SignalError::Refused("TuxMaid does not signal itself"));
    }
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    if expected.uid != uid {
        return Err(SignalError::NotOwned);
    }

    let pidfd = pidfd_open(expected.pid)?;
    // The pidfd now pins whatever process holds this PID. Prove it is the reviewed one.
    let current = identity_of(expected.pid).map_err(|_| SignalError::IdentityChanged)?;
    if current.start_ticks != expected.start_ticks {
        return Err(SignalError::IdentityChanged);
    }
    if current.uid != uid {
        return Err(SignalError::NotOwned);
    }

    // SAFETY: raw syscall on a descriptor this function owns; info is NULL as documented.
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            pidfd.0,
            signal.number(),
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result != 0 {
        let errno = io::Error::last_os_error().raw_os_error().unwrap_or(0);
        return Err(match errno {
            libc::ESRCH => SignalError::IdentityChanged,
            libc::EPERM => SignalError::NotOwned,
            libc::ENOSYS => SignalError::PidfdUnsupported,
            other => SignalError::Os(other),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn spawn_sleeper() -> std::process::Child {
        Command::new("/bin/sleep").arg("30").spawn().expect("sleep")
    }

    #[test]
    fn a_verified_terminate_stops_the_reviewed_process() {
        let mut child = spawn_sleeper();
        let identity = identity_of(child.id() as i32).expect("identity");
        signal_verified(&identity, StopSignal::Terminate).expect("signal sent");
        let status = child.wait().expect("wait");
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(libc::SIGTERM));
    }

    #[test]
    fn a_changed_start_time_is_treated_as_pid_reuse_and_nothing_is_sent() {
        let mut child = spawn_sleeper();
        let mut identity = identity_of(child.id() as i32).expect("identity");
        identity.start_ticks += 1;
        assert_eq!(
            signal_verified(&identity, StopSignal::Kill),
            Err(SignalError::IdentityChanged)
        );
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "the process must still be running"
        );
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn an_exited_process_is_reported_as_gone() {
        let mut child = Command::new("/bin/true").spawn().expect("true");
        let identity = ProcessIdentity {
            pid: child.id() as i32,
            start_ticks: 1,
            uid: unsafe { libc::getuid() },
        };
        child.wait().expect("wait");
        assert_eq!(
            signal_verified(&identity, StopSignal::Terminate),
            Err(SignalError::IdentityChanged)
        );
    }

    #[test]
    fn another_users_identity_is_refused_before_any_lookup() {
        let identity = ProcessIdentity {
            pid: 2,
            start_ticks: 0,
            uid: unsafe { libc::getuid() }.wrapping_add(1),
        };
        assert_eq!(
            signal_verified(&identity, StopSignal::Kill),
            Err(SignalError::NotOwned)
        );
    }

    #[test]
    fn init_and_self_are_refused() {
        let uid = unsafe { libc::getuid() };
        for pid in [0, 1, -5] {
            let identity = ProcessIdentity {
                pid,
                start_ticks: 0,
                uid,
            };
            assert!(matches!(
                signal_verified(&identity, StopSignal::Kill),
                Err(SignalError::Refused(_))
            ));
        }
        let me = identity_of(std::process::id() as i32).expect("self");
        assert!(matches!(
            signal_verified(&me, StopSignal::Kill),
            Err(SignalError::Refused(_))
        ));
    }
}
