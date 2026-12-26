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

fn run_command_inner(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    remove_envs: &[&str],
    cwd: &Path,
    timeout_ms: u64,
) -> Result<CommandOutput, String> {
    let start = Instant::now();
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
    let mut child = cmd.spawn().map_err(|err| {
        format!(
            "Could not start '{program}': {err}. Check that '{program}' is installed and available on PATH."
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let (stdout_tx, stdout_rx) = mpsc::sync_channel(1);
    let (stderr_tx, stderr_rx) = mpsc::sync_channel(1);

    let stdout_shared = Arc::clone(&stdout_buf);
    let stdout_handle = std::thread::spawn(move || {
        read_pipe_bounded(stdout_pipe, &stdout_shared);
        if stdout_tx.send(()).is_err() {
            // Receiver was already dropped after parent timed out and detached the pipe reader.
        }
    });
    let stderr_shared = Arc::clone(&stderr_buf);
    let stderr_handle = std::thread::spawn(move || {
        read_pipe_bounded(stderr_pipe, &stderr_shared);
        if stderr_tx.send(()).is_err() {
            // Receiver was already dropped after parent timed out and detached the pipe reader.
        }
    });

    let deadline = Duration::from_millis(timeout_ms);
    let (status, timed_out) = match child.wait_timeout(deadline) {
        Ok(Some(st)) => (Some(st), false),
        Ok(None) => {
            let _ = child.kill();
            let _ = child.wait();
            (None, true)
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Failed while waiting for '{program}': {err}."));
        }
    };

    if timed_out {
        let _ = stdout_rx.recv_timeout(Duration::from_millis(500));
        let _ = stderr_rx.recv_timeout(Duration::from_millis(500));
    } else {
        let _ = stdout_rx.recv();
        let _ = stderr_rx.recv();
        let _ = stdout_handle.join();
        let _ = stderr_handle.join();
    }

    Ok(CommandOutput {
        exit_code: status.and_then(|s| s.code()),
        timed_out,
        stdout: snapshot_pipe_bytes(&stdout_buf),
        stderr: snapshot_pipe_bytes(&stderr_buf),
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

fn read_pipe_bounded<R: Read>(pipe: Option<R>, out: &Arc<Mutex<Vec<u8>>>) {
    let Some(mut reader) = pipe else {
        return;
    };
    let mut chunk = [0u8; 64 * 1024];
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

fn snapshot_pipe_bytes(out: &Arc<Mutex<Vec<u8>>>) -> String {
    match out.lock() {
        Ok(guard) => String::from_utf8_lossy(&guard).into_owned(),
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

static PROBE_CACHE: OnceLock<Mutex<HashMap<ProbeCacheKey, Option<String>>>> = OnceLock::new();

fn probe_cache() -> &'static Mutex<HashMap<ProbeCacheKey, Option<String>>> {
    PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Fast pure-Rust `PATH` (and `$CARGO_HOME/bin`) executable check that avoids spawning
/// failing subprocesses (or slow `cargo` shims) for uninstalled optional tools.
#[must_use]
pub fn binary_exists_on_path(program: &str) -> bool {
    let candidate = Path::new(program);
    if candidate.is_absolute() || program.contains(std::path::MAIN_SEPARATOR) {
        return is_executable_file(candidate);
    }
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for ext in exts {
                let p = if ext.is_empty() {
                    dir.join(program)
                } else {
                    dir.join(format!("{program}{ext}"))
                };
                if is_executable_file(&p) {
                    return true;
                }
            }
        }
    }
    if program.starts_with("cargo-") {
        let cargo_bin = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(|h| PathBuf::from(h).join(".cargo"))
            })
            .map(|home| home.join("bin"));
        if let Some(bin_dir) = cargo_bin {
            for ext in exts {
                let p = if ext.is_empty() {
                    bin_dir.join(program)
                } else {
                    bin_dir.join(format!("{program}{ext}"))
                };
                if is_executable_file(&p) {
                    return true;
                }
            }
        }
    }
    false
}

/// Checks whether an external binary is discoverable on `PATH` in `cwd` (cached in-process per `PATH`).
#[must_use]
pub fn probe_tool(program: &str, version_arg: &str, cwd: &Path) -> Option<String> {
    probe_tool_cached(program, version_arg, cwd, ProbeScope::Workspace)
}

/// Probes an external binary against the **system** default toolchain by removing
/// `RUSTUP_TOOLCHAIN` / `MISE_RUST_VERSION` and probing outside repo-local `rust-toolchain.toml`
/// overrides so `unsloppy doctor` inspects system-installed tools instead of an isolated pinned toolchain.
#[must_use]
pub fn probe_system_tool(program: &str, version_arg: &str, cwd: &Path) -> Option<String> {
    probe_tool_cached(program, version_arg, cwd, ProbeScope::System)
}

fn probe_tool_cached(
    program: &str,
    version_arg: &str,
    cwd: &Path,
    scope: ProbeScope,
) -> Option<String> {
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
            probe_tool_inner(program, version_arg, dir, SYSTEM_TOOLCHAIN_REMOVE_ENVS).or_else(
                || probe_tool_inner(program, version_arg, cwd, SYSTEM_TOOLCHAIN_REMOVE_ENVS),
            )
        }
        ProbeScope::Workspace => probe_tool_inner(program, version_arg, cwd, &[]),
    };
    if let Ok(mut guard) = probe_cache().lock() {
        guard.insert(key, result.clone());
    }
    result
}

fn probe_tool_inner(
    program: &str,
    version_arg: &str,
    cwd: &Path,
    remove_envs: &[&str],
) -> Option<String> {
    if !binary_exists_on_path(program) {
        return None;
    }
    if let Ok(output) = run_command_inner(program, &[version_arg], &[], remove_envs, cwd, 4_000)
        && let Some(line) = extract_probe_line(&output)
    {
        return Some(line);
    }
    if let Some(subcmd) = program.strip_prefix("cargo-") {
        for (bin, args) in [
            (program, [subcmd, version_arg].as_slice()),
            ("cargo", [subcmd, version_arg].as_slice()),
            (program, [subcmd, "--help"].as_slice()),
        ] {
            if let Ok(output) = run_command_inner(bin, args, &[], remove_envs, cwd, 4_000)
                && let Some(line) = extract_probe_line(&output)
            {
                return Some(line);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{binary_exists_on_path, probe_tool};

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
    }
}
