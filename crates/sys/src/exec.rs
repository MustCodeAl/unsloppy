//! Bounded subprocess execution with simultaneous dual-pipe draining and timeouts.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use wait_timeout::ChildExt;

use crate::fs::sanitize_terminal_text;

const MAX_PIPE_BYTES: usize = 8 * 1024 * 1024;
const SYSTEM_TOOLCHAIN_REMOVE_ENVS: &[&str] = &["RUSTUP_TOOLCHAIN", "MISE_RUST_VERSION"];

/// Result of running an external command within strict time and memory bounds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Exit status code (`None` when killed by timeout or signal).
    pub exit_code: Option<i32>,
    /// True if execution exceeded the configured timeout.
    pub timed_out: bool,
    /// Bounded UTF-8 stdout capture.
    pub stdout: String,
    /// Bounded UTF-8 stderr capture.
    pub stderr: String,
    /// Execution time in milliseconds.
    pub duration_ms: u64,
}

impl CommandOutput {
    /// Iterates over trimmed stdout lines followed by trimmed stderr lines.
    pub fn trimmed_output_lines(&self) -> impl Iterator<Item = &str> {
        self.stdout
            .lines()
            .chain(self.stderr.lines())
            .map(str::trim)
    }
}

/// Executes `program` with `args` in `cwd`, draining pipes up to `8 MiB` and enforcing `timeout_ms`.
///
/// # Errors
/// Returns a clear diagnostic string when spawning or waiting fails.
pub fn run_command_bounded(
    program: &str,
    args: &[&str],
    cwd: &Path,
    timeout_ms: u64,
) -> Result<CommandOutput, String> {
    run_command_inner(program, args, &[], &[], cwd, timeout_ms)
}

/// Executes `program` with `args` and extra `envs` in `cwd`, draining pipes up to `8 MiB` and enforcing `timeout_ms`.
///
/// # Errors
/// Returns a clear diagnostic string when spawning or waiting fails.
pub fn run_command_bounded_env(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    cwd: &Path,
    timeout_ms: u64,
) -> Result<CommandOutput, String> {
    run_command_inner(program, args, envs, &[], cwd, timeout_ms)
}

fn build_command(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    remove_envs: &[&str],
    cwd: &Path,
) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in remove_envs {
        cmd.env_remove(key);
    }
    for &(k, v) in envs {
        cmd.env(k, v);
    }
    cmd
}

fn spawn_pipe_drainer<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> (
    Arc<Mutex<Vec<u8>>>,
    mpsc::Receiver<()>,
    std::thread::JoinHandle<()>,
) {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::sync_channel(1);
    let shared = Arc::clone(&buf);
    let handle = std::thread::spawn(move || {
        read_pipe_bounded(pipe, &shared);
        if tx.send(()).is_err() {
            // Receiver was already dropped after parent timed out and detached the pipe reader.
        }
    });
    (buf, rx, handle)
}

#[derive(Clone, Copy)]
enum ChildOutcome {
    Exited(Option<i32>),
    TimedOut,
}

fn wait_child_bounded(
    child: &mut std::process::Child,
    program: &str,
    timeout_ms: u64,
) -> Result<ChildOutcome, String> {
    let deadline = Duration::from_millis(timeout_ms);
    match child.wait_timeout(deadline) {
        Ok(Some(st)) => Ok(ChildOutcome::Exited(st.code())),
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            Ok(ChildOutcome::TimedOut)
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(format!("Failed while waiting for '{program}': {err}."))
        }
    }
}

fn drain_pipe_reader(
    rx: &mpsc::Receiver<()>,
    handle: std::thread::JoinHandle<()>,
    outcome: ChildOutcome,
) {
    match outcome {
        ChildOutcome::TimedOut => {
            let _ = rx.recv_timeout(Duration::from_millis(500));
        }
        ChildOutcome::Exited(_) => {
            let _ = rx.recv();
            let _ = handle.join();
        }
    }
}

fn run_command_inner(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    remove_envs: &[&str],
    cwd: &Path,
    timeout_ms: u64,
) -> Result<CommandOutput, String> {
    let start = Instant::now();
    let mut cmd = build_command(program, args, envs, remove_envs, cwd);
    let mut child = cmd.spawn().map_err(|err| {
        format!(
            "Could not start '{program}': {err}. Check that '{program}' is installed and available on PATH."
        )
    })?;

    let (stdout_buf, stdout_rx, stdout_handle) = spawn_pipe_drainer(child.stdout.take());
    let (stderr_buf, stderr_rx, stderr_handle) = spawn_pipe_drainer(child.stderr.take());
    let outcome = wait_child_bounded(&mut child, program, timeout_ms)?;

    drain_pipe_reader(&stdout_rx, stdout_handle, outcome);
    drain_pipe_reader(&stderr_rx, stderr_handle, outcome);

    let (exit_code, timed_out) = match outcome {
        ChildOutcome::Exited(code) => (code, false),
        ChildOutcome::TimedOut => (None, true),
    };
    Ok(CommandOutput {
        exit_code,
        timed_out,
        stdout: take_pipe_string(&stdout_buf),
        stderr: take_pipe_string(&stderr_buf),
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

fn read_pipe_bounded<R: Read>(pipe: Option<R>, out: &Arc<Mutex<Vec<u8>>>) {
    let Some(mut reader) = pipe else {
        return;
    };
    let mut chunk = vec![0u8; 64 * 1024];
    let mut skip_lock = false;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if skip_lock {
                    continue;
                }
                if let Ok(mut buf) = out.lock() {
                    if buf.len() < MAX_PIPE_BYTES {
                        let room = MAX_PIPE_BYTES - buf.len();
                        buf.extend_from_slice(&chunk[..n.min(room)]);
                    }
                } else {
                    skip_lock = true;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

fn take_pipe_string(out: &Arc<Mutex<Vec<u8>>>) -> String {
    match out.lock() {
        Ok(mut guard) => {
            let bytes = std::mem::take(&mut *guard);
            match String::from_utf8(bytes) {
                Ok(s) => s,
                Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
            }
        }
        Err(_) => String::new(),
    }
}

fn extract_probe_line(output: &CommandOutput) -> Option<String> {
    if output.exit_code != Some(0) || output.timed_out {
        return None;
    }
    let first_line = output
        .stdout
        .lines()
        .chain(output.stderr.lines())
        .find(|line| !line.trim().is_empty())?
        .trim()
        .to_string();
    Some(sanitize_terminal_text(&first_line))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ProbeScope {
    Workspace,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ProbeCacheKey {
    program: String,
    version_arg: String,
    cwd: PathBuf,
    scope: ProbeScope,
    path_env: Option<OsString>,
}

/// Result of probing an external executable on `PATH`, distinguishing missing tools from broken installs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolProbe {
    /// Binary executed cleanly (`exit_code == 0`) and returned a diagnostic version/help line.
    Available(String),
    /// Binary exists on `PATH`, but executing its probe command aborted or returned non-zero.
    Broken {
        /// Resolved executable path on disk.
        path: PathBuf,
        /// Process exit code, if exited normally (e.g. `134` on dyld abort).
        exit_code: Option<i32>,
        /// First meaningful diagnostic line captured from stderr or stdout.
        reason: String,
    },
    /// Binary was not found on `PATH` (or `$CARGO_HOME/bin`).
    Missing,
}

impl ToolProbe {
    /// Converts `self` into `Some(version)` when `Available`, or `None` for `Broken` / `Missing`.
    #[must_use]
    pub fn into_available(self) -> Option<String> {
        match self {
            Self::Available(ver) => Some(ver),
            Self::Broken { .. } | Self::Missing => None,
        }
    }
}

static PROBE_CACHE: OnceLock<Mutex<HashMap<ProbeCacheKey, ToolProbe>>> = OnceLock::new();

fn probe_cache() -> &'static Mutex<HashMap<ProbeCacheKey, ToolProbe>> {
    PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Resolves the full executable path for `program` on `PATH` (or `$CARGO_HOME/bin` for `cargo-*` tools).
#[must_use]
pub fn resolve_binary_on_path(program: &str) -> Option<PathBuf> {
    if let Ok(found) = which::which(program) {
        return Some(found);
    }
    if program.starts_with("cargo-") {
        let cargo_bin = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))
            .map(|home| home.join("bin"));
        if let Some(bin_dir) = cargo_bin
            && let Ok(found) = which::which_in(program, Some(bin_dir), ".")
        {
            return Some(found);
        }
    }
    None
}

/// Fast pure-Rust `PATH` (and `$CARGO_HOME/bin`) executable check powered by `which`,
/// avoiding failing subprocesses or slow `cargo` shims for uninstalled optional tools.
#[must_use]
pub fn binary_exists_on_path(program: &str) -> bool {
    resolve_binary_on_path(program).is_some()
}

/// Checks whether an external binary is discoverable on `PATH` in `cwd` (cached in-process per `PATH`).
#[must_use]
pub fn probe_tool(program: &str, version_arg: &str, cwd: &Path) -> Option<String> {
    probe_tool_status(program, version_arg, cwd).into_available()
}

/// Probes an external binary in `cwd` and distinguishes `Missing` from `Broken` installs.
#[must_use]
pub fn probe_tool_status(program: &str, version_arg: &str, cwd: &Path) -> ToolProbe {
    probe_tool_cached(program, version_arg, cwd, ProbeScope::Workspace)
}

/// Probes an external binary against the **system** default toolchain by removing
/// `RUSTUP_TOOLCHAIN` / `MISE_RUST_VERSION` and probing outside repo-local `rust-toolchain.toml`
/// overrides so `unsloppy doctor` inspects system-installed tools instead of an isolated pinned toolchain.
#[must_use]
pub fn probe_system_tool(program: &str, version_arg: &str, cwd: &Path) -> Option<String> {
    probe_system_tool_status(program, version_arg, cwd).into_available()
}

/// Probes an external binary against the system toolchain and distinguishes `Missing` from `Broken`.
#[must_use]
pub fn probe_system_tool_status(program: &str, version_arg: &str, cwd: &Path) -> ToolProbe {
    probe_tool_cached(program, version_arg, cwd, ProbeScope::System)
}

fn probe_tool_cached(program: &str, version_arg: &str, cwd: &Path, scope: ProbeScope) -> ToolProbe {
    let key = ProbeCacheKey {
        program: program.to_string(),
        version_arg: version_arg.to_string(),
        cwd: cwd.to_path_buf(),
        scope,
        path_env: std::env::var_os("PATH"),
    };
    if let Ok(guard) = probe_cache().lock()
        && let Some(hit) = guard.get(&key)
    {
        return hit.clone();
    }
    let result = match scope {
        ProbeScope::System => {
            let probe_dir = std::env::temp_dir();
            let dir = if probe_dir.is_dir() {
                probe_dir.as_path()
            } else {
                cwd
            };
            let first = probe_tool_inner(program, version_arg, dir, SYSTEM_TOOLCHAIN_REMOVE_ENVS);
            match first {
                ToolProbe::Available(_) => first,
                ToolProbe::Broken { .. } | ToolProbe::Missing => {
                    let second =
                        probe_tool_inner(program, version_arg, cwd, SYSTEM_TOOLCHAIN_REMOVE_ENVS);
                    if matches!(second, ToolProbe::Available(_)) {
                        second
                    } else {
                        first
                    }
                }
            }
        }
        ProbeScope::Workspace => probe_tool_inner(program, version_arg, cwd, &[]),
    };
    if let Ok(mut guard) = probe_cache().lock() {
        guard.insert(key, result.clone());
    }
    result
}

fn extract_probe_failure(output: &CommandOutput) -> (Option<i32>, String) {
    if output.timed_out {
        return (
            output.exit_code,
            "timed out while probing tool version".to_string(),
        );
    }
    let diag = output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || "failed to execute with no diagnostic output".to_string(),
            sanitize_terminal_text,
        );
    (output.exit_code, diag)
}

fn probe_tool_inner(
    program: &str,
    version_arg: &str,
    cwd: &Path,
    remove_envs: &[&str],
) -> ToolProbe {
    let Some(bin_path) = resolve_binary_on_path(program) else {
        return ToolProbe::Missing;
    };
    let (exit_code, reason) =
        match run_command_inner(program, &[version_arg], &[], remove_envs, cwd, 4_000) {
            Ok(output) => {
                if let Some(line) = extract_probe_line(&output) {
                    return ToolProbe::Available(line);
                }
                extract_probe_failure(&output)
            }
            Err(err) => (None, sanitize_terminal_text(&err)),
        };
    if let Some(subcmd) = program.strip_prefix("cargo-") {
        for (bin, args) in [
            (program, [subcmd, version_arg].as_slice()),
            ("cargo", [subcmd, version_arg].as_slice()),
            (program, [subcmd, "--help"].as_slice()),
        ] {
            if let Ok(output) = run_command_inner(bin, args, &[], remove_envs, cwd, 4_000)
                && let Some(line) = extract_probe_line(&output)
            {
                return ToolProbe::Available(line);
            }
        }
    }
    ToolProbe::Broken {
        path: bin_path,
        exit_code,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{ToolProbe, binary_exists_on_path, probe_tool, probe_tool_status};

    #[test]
    fn nonexistent_binary_short_circuits_without_false_positive() {
        assert!(!binary_exists_on_path(
            "unsloppy_definitely_missing_binary_9f8e7d"
        ));
        assert!(
            probe_tool(
                "unsloppy_definitely_missing_binary_9f8e7d",
                "--version",
                Path::new("."),
            )
            .is_none()
        );
        assert_eq!(
            probe_tool_status(
                "unsloppy_definitely_missing_binary_9f8e7d",
                "--version",
                Path::new("."),
            ),
            ToolProbe::Missing
        );
    }

    #[cfg(unix)]
    #[test]
    fn probe_tool_status_distinguishes_available_and_broken_binaries() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().expect("tempdir");
        let ok_bin = tmp.path().join("fake-ok-tool");
        std::fs::write(&ok_bin, "#!/bin/sh\necho 'fake-ok-tool 1.2.3'\n").expect("write ok bin");
        let mut perms = std::fs::metadata(&ok_bin).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&ok_bin, perms).expect("chmod ok");
        assert_eq!(
            probe_tool_status(&ok_bin.to_string_lossy(), "--version", tmp.path()),
            ToolProbe::Available("fake-ok-tool 1.2.3".to_string())
        );

        let broken_bin = tmp.path().join("fake-broken-tool");
        std::fs::write(
            &broken_bin,
            "#!/bin/sh\necho 'dyld: Library not loaded: libmissing.1.dylib' >&2\nexit 134\n",
        )
        .expect("write broken bin");
        let mut perms = std::fs::metadata(&broken_bin).expect("meta").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&broken_bin, perms).expect("chmod broken");
        let probe = probe_tool_status(&broken_bin.to_string_lossy(), "--version", tmp.path());
        assert!(
            matches!(probe, ToolProbe::Broken { .. }),
            "expected ToolProbe::Broken, got {probe:?}"
        );
        if let ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } = probe
        {
            assert_eq!(path, broken_bin);
            assert_eq!(exit_code, Some(134));
            assert!(reason.contains("libmissing.1.dylib"), "reason={reason}");
        }
    }
}
