//! Turso companion-cache and run-history persistence helpers shared across `check` and `gate`.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use unsloppy_schema::config::env_flag;
use unsloppy_schema::types::{AuditSummary, Finding, VerificationReceipt};
use unsloppy_store::SyncStore;

use crate::pack::ScanScope;

fn resolve_store(root: &Path, shared: Option<&SyncStore>, op: &str) -> Option<SyncStore> {
    if let Some(store) = shared {
        return Some(store.clone());
    }
    match SyncStore::open_for_repo(root) {
        Ok(store) => Some(store),
        Err(err) => {
            debug_store_log(op, &err);
            None
        }
    }
}

/// Loads cached companion entries from the per-repository Turso SQL store (gracefully returning an
/// empty map if the store is unavailable in read-only sandboxes).
#[must_use]
pub(crate) fn load_companion_cache(
    root: &Path,
    shared_store: Option<&SyncStore>,
) -> BTreeMap<String, (String, Vec<Finding>)> {
    let Some(store) = resolve_store(root, shared_store, "open store for companion cache load")
    else {
        return BTreeMap::new();
    };
    match store.load_companion_cache() {
        Ok(entries) => entries,
        Err(err) => {
            debug_store_log("load companion cache", &err);
            BTreeMap::new()
        }
    }
}

/// Atomically persists a batch of companion tool findings inside a single Turso SQL transaction.
///
/// Failures (for example read-only cache directories) are logged when `UNSLOPPY_DEBUG_STORE` is set
/// so checks stay resilient.
pub(crate) fn save_companion_entries(
    root: &Path,
    shared_store: Option<&SyncStore>,
    entries: &[(&str, &str, &[Finding])],
) {
    if entries.is_empty() {
        return;
    }
    let Some(store) = resolve_store(root, shared_store, "open store for companion save") else {
        return;
    };
    if let Err(err) = store.upsert_companion_entries(entries) {
        debug_store_log("upsert companion entries", &err);
    }
}

/// Best-effort persistence of a completed `check` run and its findings into the Turso SQL store.
pub(crate) fn persist_check_run(
    root: &Path,
    shared_store: Option<&SyncStore>,
    scope: ScanScope,
    summary: &AuditSummary,
    findings: &[Finding],
) {
    let Some(store) = resolve_store(root, shared_store, "open store for check run") else {
        return;
    };
    let scope_label = match scope {
        ScanScope::FullRepo => "full",
        ScanScope::ChangedOnly => "changed",
    };
    let git_sha = read_git_head_fast(root);
    if let Err(err) = store.record_check_run(scope_label, summary, findings, git_sha.as_deref()) {
        debug_store_log("record check run", &err);
    }
}

/// Best-effort persistence of a completed `gate` receipt into the Turso SQL store.
pub(crate) fn persist_gate_receipt(
    root: &Path,
    shared_store: Option<&SyncStore>,
    receipt: &VerificationReceipt,
) {
    let Some(store) = resolve_store(root, shared_store, "open store for gate receipt") else {
        return;
    };
    if let Err(err) = store.record_gate_receipt(receipt) {
        debug_store_log("record gate receipt", &err);
    }
}

pub(crate) fn debug_store_log(context: &str, err: &dyn std::fmt::Display) {
    if env_flag("DEBUG_STORE")
        && unsloppy_sys::write_stream(
            unsloppy_sys::OutputStream::Stderr,
            &format!("unsloppy-store: {context}: {err}\n"),
        )
        .is_err()
    {
        // Ignore secondary stderr write failures while logging optional store diagnostics.
    }
}

fn read_optional_git_file(path: &Path) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            debug_store_log(&format!("read '{}'", path.display()), &err);
            None
        }
    }
}

fn read_git_head_fast(root: &Path) -> Option<String> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let raw = read_optional_git_file(&dot_git)?;
        let target = raw.trim().strip_prefix("gitdir:")?.trim();
        let path = PathBuf::from(target);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    } else {
        return None;
    };

    let head_raw = read_optional_git_file(&git_dir.join("HEAD"))?;
    let head = head_raw.trim();
    if let Some(rel_ref) = head.strip_prefix("ref:") {
        let rel_ref = rel_ref.trim();
        if let Some(sha) = read_optional_git_file(&git_dir.join(rel_ref)) {
            let trimmed = sha.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        let common_dir = match read_optional_git_file(&git_dir.join("commondir")) {
            Some(c) => {
                let rel = PathBuf::from(c.trim());
                if rel.is_absolute() {
                    rel
                } else {
                    git_dir.join(rel)
                }
            }
            None => git_dir,
        };
        if let Some(sha) = read_optional_git_file(&common_dir.join(rel_ref)) {
            let trimmed = sha.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        if let Some(packed) = read_optional_git_file(&common_dir.join("packed-refs")) {
            for line in packed.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
                    continue;
                }
                if let Some((sha, name)) = line.split_once(' ')
                    && name.trim() == rel_ref
                    && !sha.is_empty()
                {
                    return Some(sha.to_owned());
                }
            }
        }
        return None;
    }
    (!head.is_empty()).then(|| head.to_owned())
}
