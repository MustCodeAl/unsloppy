//! Symlink-safe atomic file writes, path normalization, and terminal control stripping.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use tempfile::NamedTempFile;

fn ensure_not_symlink(path: &Path, role: &str) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Refusing to access symlink {role} '{}': replace it with a regular path first.",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn persist_temp_file(parent: &Path, target: &Path, contents: &[u8]) -> io::Result<()> {
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(contents)?;
    tmp.as_file().sync_all()?;
    tmp.persist(target).map_err(|err| err.error)?;
    Ok(())
}

/// Returns `true` when `byte` is an ASCII identifier byte (`[A-Za-z0-9_]`).
#[must_use]
pub const fn is_ascii_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Reads `Cargo.toml` under `root`, returning `None` if absent or unreadable.
#[must_use]
pub fn read_cargo_manifest(root: &Path) -> Option<String> {
    let manifest_path = root.join("Cargo.toml");
    match fs::read_to_string(&manifest_path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => {
            eprintln!(
                "unsloppy: could not read '{}': {err}",
                manifest_path.display()
            );
            None
        }
    }
}

/// Serializes `value` into JSON, falling back to `Value::Null` if serialization fails.
#[must_use]
pub fn serialize_json_or_null<T: serde::Serialize + ?Sized>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or(serde_json::Value::Null)
}

/// Atomically writes `contents` to `target`, refusing symlinks on `target` or its parent directory.
///
/// # Errors
/// Returns an `io::Error` if the target is a symlink or filesystem writes/renames fail.
pub fn atomic_write(target: &Path, contents: &[u8]) -> io::Result<()> {
    ensure_not_symlink(target, "target")?;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    ensure_not_symlink(parent, "directory")?;
    persist_temp_file(parent, target, contents)
}

const fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn push_sanitized_char(out: &mut String, ch: char) {
    if is_bidi_control(ch) {
        return;
    }
    if ch.is_control() && ch != '\t' {
        out.push(' ');
    } else {
        out.push(ch);
    }
}

/// Strips ANSI CSI/OSC/DCS escape sequences (via `anstream`) and Unicode bidirectional control characters from untrusted text.
#[must_use]
pub fn sanitize_terminal_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for chunk in anstream::adapter::strip_str(raw) {
        for ch in chunk.chars() {
            push_sanitized_char(&mut out, ch);
        }
    }
    out
}

fn push_rel_component(out: &mut String, comp: std::path::Component<'_>) -> Option<()> {
    match comp {
        std::path::Component::Normal(seg) => {
            let part = seg.to_str()?;
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(part);
            Some(())
        }
        std::path::Component::CurDir => Some(()),
        std::path::Component::ParentDir
        | std::path::Component::RootDir
        | std::path::Component::Prefix(_) => None,
    }
}

/// Converts `path` under `root` to a normalized POSIX relative path, rejecting `..` traversals.
#[must_use]
pub fn normalize_rel_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok().unwrap_or(path);
    let mut out = String::with_capacity(rel.as_os_str().len());
    for comp in rel.components() {
        push_rel_component(&mut out, comp)?;
    }
    if out.is_empty() {
        Some(".".to_string())
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_ansi_and_bidi() {
        let dirty = "\x1b[31merror\x1b[0m \u{202E}txt.rs";
        assert_eq!(sanitize_terminal_text(dirty), "error txt.rs");
    }

    #[test]
    fn sanitize_strips_osc_hyperlinks_and_titles() {
        let osc_link = "\x1b]8;;https://example.com\x07click\x1b]8;;\x07";
        assert_eq!(sanitize_terminal_text(osc_link), "click");
        let osc_title = "\x1b]0;malicious title\x07clean";
        assert_eq!(sanitize_terminal_text(osc_title), "clean");
    }

    #[test]
    fn atomic_write_writes_and_refuses_symlinks() {
        let dir = std::env::temp_dir().join(format!("deslop-fs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test directory");
        let file = dir.join("ok.txt");
        atomic_write(&file, b"hello").expect("atomic_write test file");
        assert_eq!(fs::read_to_string(&file).expect("read test file"), "hello");

        #[cfg(unix)]
        {
            let link = dir.join("sym.txt");
            std::os::unix::fs::symlink(&file, &link).expect("create test symlink");
            let err =
                atomic_write(&link, b"bad").expect_err("atomic_write should refuse symlink target");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_rejects_parent_traversal() {
        let root = Path::new("/tmp/repo");
        assert_eq!(
            normalize_rel_path(root, Path::new("/tmp/repo/src/lib.rs")),
            Some("src/lib.rs".to_string())
        );
        assert_eq!(normalize_rel_path(root, Path::new("../etc/passwd")), None);
    }
}
