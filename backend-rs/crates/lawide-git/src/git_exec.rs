//! Guarded execution of `git` subprocesses on behalf of HTTP requests.
//!
//! Every git child started through [`run_guarded`] is subject to
//! - a process-wide concurrency limit (`LAWIDE_GIT_MAX_CONCURRENCY`), so a burst of expensive
//!   requests cannot fork an unbounded number of git processes, and
//! - a wall-clock timeout (`LAWIDE_GIT_TIMEOUT_SECS`, `0` disables), after which the child is
//!   killed instead of pinning a CPU core and a blocking thread indefinitely.
//!
//! Callers must also pass git's global `--literal-pathspecs` option (see
//! [`LITERAL_PATHSPECS`]) so request-derived paths can never act as glob patterns or
//! `:(magic)` pathspecs that match the whole repository.

use std::io::{Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

/// Global git option that disables glob / magic interpretation of pathspecs.
pub const LITERAL_PATHSPECS: &str = "--literal-pathspecs";

const DEFAULT_GIT_TIMEOUT_SECS: u64 = 120;
const MAX_STDERR_BYTES: u64 = 64 * 1024;

struct Semaphore {
    permits: Mutex<usize>,
    available: Condvar,
}

struct Permit<'a>(&'a Semaphore);

impl Semaphore {
    fn new(permits: usize) -> Self {
        Self {
            permits: Mutex::new(permits.max(1)),
            available: Condvar::new(),
        }
    }

    fn acquire(&self) -> Permit<'_> {
        let mut permits = self.permits.lock();
        while *permits == 0 {
            self.available.wait(&mut permits);
        }
        *permits -= 1;
        Permit(self)
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.permits.lock() += 1;
        self.0.available.notify_one();
    }
}

fn env_u64(key: &str) -> Option<u64> {
    std::env::var(key).ok()?.trim().parse::<u64>().ok()
}

fn git_semaphore() -> &'static Semaphore {
    static SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();
    SEMAPHORE.get_or_init(|| {
        let default_permits = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(4, 16);
        let permits = env_u64("LAWIDE_GIT_MAX_CONCURRENCY")
            .map(|n| n.clamp(1, 256) as usize)
            .unwrap_or(default_permits);
        Semaphore::new(permits)
    })
}

/// Configured wall-clock limit for one git child (`None` = unlimited).
pub fn git_timeout() -> Option<Duration> {
    static TIMEOUT: OnceLock<Option<Duration>> = OnceLock::new();
    *TIMEOUT.get_or_init(|| {
        match env_u64("LAWIDE_GIT_TIMEOUT_SECS").unwrap_or(DEFAULT_GIT_TIMEOUT_SECS) {
            0 => None,
            secs => Some(Duration::from_secs(secs)),
        }
    })
}

/// Run `cmd` (stdio is configured here) under the global concurrency limit and [`git_timeout`].
///
/// Returns `None` when the process cannot be spawned or is killed for exceeding the timeout.
pub fn run_guarded(cmd: Command, stdin_bytes: Option<&[u8]>) -> Option<Output> {
    run_guarded_with_timeout(cmd, stdin_bytes, git_timeout())
}

pub fn run_guarded_with_timeout(
    mut cmd: Command,
    stdin_bytes: Option<&[u8]>,
    timeout: Option<Duration>,
) -> Option<Output> {
    let _permit = git_semaphore().acquire();

    cmd.stdin(if stdin_bytes.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd.spawn().ok()?;
    let child_stdin = child.stdin.take();
    let mut child_stdout = child.stdout.take()?;
    let mut child_stderr = child.stderr.take()?;
    let (done_tx, done_rx) = mpsc::channel::<()>();

    std::thread::scope(|scope| {
        // Feed stdin, and drain stdout / stderr concurrently so no pipe can fill up and stall.
        let writer = scope.spawn(move || {
            if let (Some(mut stdin), Some(bytes)) = (child_stdin, stdin_bytes) {
                let _ = stdin.write_all(bytes);
                let _ = stdin.flush();
            }
        });
        let stdout_reader = scope.spawn(move || {
            let mut buf = Vec::new();
            let _ = child_stdout.read_to_end(&mut buf);
            let _ = done_tx.send(());
            buf
        });
        let stderr_reader = scope.spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut child_stderr)
                .take(MAX_STDERR_BYTES)
                .read_to_end(&mut buf);
            let _ = std::io::copy(&mut child_stderr, &mut std::io::sink());
            buf
        });

        // stdout reaching EOF means git is finishing; no EOF within the limit means it is stuck
        // in an expensive walk and gets killed (which also closes the pipes for the readers).
        let finished = match timeout {
            Some(limit) => done_rx.recv_timeout(limit).is_ok(),
            None => done_rx.recv().is_ok(),
        };
        if !finished {
            let _ = child.kill();
        }
        let status = child.wait();
        let _ = writer.join();
        let stdout = stdout_reader.join().unwrap_or_default();
        let stderr = stderr_reader.join().unwrap_or_default();

        if !finished {
            tracing_timeout(&cmd, timeout);
            return None;
        }
        status.ok().map(|status| Output {
            status,
            stdout,
            stderr,
        })
    })
}

fn tracing_timeout(cmd: &Command, timeout: Option<Duration>) {
    let args: Vec<String> = cmd
        .get_args()
        .take(8)
        .map(|a| a.to_string_lossy().chars().take(80).collect())
        .collect();
    tracing::warn!(
        timeout = ?timeout.unwrap_or_default(),
        ?args,
        "killed git subprocess that exceeded LAWIDE_GIT_TIMEOUT_SECS"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn captures_output_and_stdin() {
        let mut cmd = Command::new("git");
        cmd.arg("--version");
        let out = run_guarded(cmd, None).expect("git --version runs");
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("git version"));

        let mut cmd = Command::new("git");
        cmd.args(["hash-object", "--stdin"]);
        let out = run_guarded(cmd, Some(b"hello\n")).expect("git hash-object runs");
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
    }

    #[test]
    fn kills_children_that_exceed_the_timeout() {
        // `git hash-object --stdin` blocks until stdin is closed; hold it open via `sleep`.
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let started = Instant::now();
        let out = run_guarded_with_timeout(cmd, None, Some(Duration::from_millis(200)));
        assert!(out.is_none(), "timed-out child must not yield output");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "child must be killed promptly, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn semaphore_bounds_concurrency() {
        let sem = Semaphore::new(2);
        let p1 = sem.acquire();
        let _p2 = sem.acquire();
        assert_eq!(*sem.permits.lock(), 0);
        drop(p1);
        assert_eq!(*sem.permits.lock(), 1);
        let _p3 = sem.acquire();
        assert_eq!(*sem.permits.lock(), 0);
    }
}
