//! Single-pass git working-tree snapshot shared across file discovery, hunk filtering, companions, and receipts.

use std::collections::BTreeMap;
use std::path::Path;

use crate::git_hunks::{DiffAnchor, FileChangedLines, collect_diff_hunks_into};
use crate::walker::{
    GitChangedFiles, git_head_sha, git_porcelain_z_status, parse_porcelain_z_detailed,
};

/// Controls whether [`GitSnapshot::capture`] also collects unified-zero line diff hunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitDiffMode {
    /// Capture only `HEAD` SHA and NUL-delimited `git status` changed/untracked paths.
    StatusOnly,
    /// Also capture added/modified line ranges via `git diff --unified=0`.
    WithHunks,
}

/// Immutable per-run snapshot of uncommitted git working-tree state.
///
/// Capturing this once per `check` or `gate` run avoids spawning duplicate `git status`,
/// `git rev-parse`, and `git diff` subprocesses across `walker`, `git_hunks`, companions,
/// and verification receipts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSnapshot {
    /// Commit SHA at `HEAD`, or `None` on an unborn branch.
    pub head: Option<String>,
    /// True when any tracked modification, staged change, or untracked file exists.
    pub is_dirty: bool,
    /// All dirty paths split into tracked+untracked (`all`) and newly created (`untracked`).
    pub changed_files: GitChangedFiles,
    /// Per-file changed line ranges when captured with [`GitDiffMode::WithHunks`].
    pub changed_hunks: Option<BTreeMap<String, FileChangedLines>>,
    /// Number of `git` subprocesses spawned to produce this snapshot.
    pub git_commands_run: usize,
}

impl GitSnapshot {
    /// Captures uncommitted git state under `root` in a single pass.
    ///
    /// Returns `None` outside a git worktree or when `git` is unavailable.
    #[must_use]
    pub fn capture(root: &Path, diff_mode: GitDiffMode) -> Option<Self> {
        let mut commands_run = 1usize;
        let status_stdout = git_porcelain_z_status(root)?;
        let changed_files = parse_porcelain_z_detailed(&status_stdout);
        let is_dirty = !changed_files.all.is_empty();

        let head = git_head_sha(root);
        commands_run += 1;

        let changed_hunks = match diff_mode {
            GitDiffMode::StatusOnly => None,
            GitDiffMode::WithHunks => {
                let mut hunks: BTreeMap<String, FileChangedLines> = changed_files
                    .untracked
                    .iter()
                    .map(|path| (path.clone(), FileChangedLines::AllLines))
                    .collect();
                let anchor = if head.is_some() {
                    DiffAnchor::Head
                } else {
                    DiffAnchor::WorkingTreeAndCached
                };
                commands_run += collect_diff_hunks_into(root, anchor, &mut hunks);
                Some(hunks)
            }
        };

        Some(Self {
            head,
            is_dirty,
            changed_files,
            changed_hunks,
            git_commands_run: commands_run,
        })
    }

    /// Constructs a snapshot directly from precomputed parts (useful for deterministic tests).
    #[must_use]
    pub fn from_parts(
        head: Option<String>,
        changed_files: GitChangedFiles,
        changed_hunks: Option<BTreeMap<String, FileChangedLines>>,
    ) -> Self {
        let is_dirty = !changed_files.all.is_empty();
        Self {
            head,
            is_dirty,
            changed_files,
            changed_hunks,
            git_commands_run: 0,
        }
    }

    /// Returns `(head_sha, is_dirty)` matching [`crate::walker::git_head_and_dirty`] semantics.
    #[must_use]
    pub fn head_and_dirty(&self) -> (Option<String>, bool) {
        (self.head.clone(), self.head.is_some() && self.is_dirty)
    }

    /// Returns the captured changed and untracked file sets.
    #[must_use]
    pub fn changed_files(&self) -> &GitChangedFiles {
        &self.changed_files
    }

    /// Returns captured unified-zero diff hunks when requested with [`GitDiffMode::WithHunks`].
    #[must_use]
    pub fn changed_hunks(&self) -> Option<&BTreeMap<String, FileChangedLines>> {
        self.changed_hunks.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn git_ok(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("spawn git subprocess");
        assert!(status.success(), "git {args:?} failed with {status}");
    }

    #[test]
    fn captures_head_status_and_hunks_in_a_single_pass() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let root = temp.path();

        git_ok(root, &["init", "-q"]);
        git_ok(root, &["config", "user.email", "test@example.com"]);
        git_ok(root, &["config", "user.name", "Test User"]);

        fs::create_dir_all(root.join("src")).expect("create src dir");
        fs::write(root.join("src/lib.rs"), "pub fn one() -> i32 {\n    1\n}\n")
            .expect("write initial lib.rs");
        git_ok(root, &["add", "."]);
        git_ok(root, &["commit", "-q", "-m", "initial"]);

        let clean =
            GitSnapshot::capture(root, GitDiffMode::StatusOnly).expect("snapshot clean repo");
        assert!(clean.head.is_some());
        assert!(!clean.is_dirty);
        assert!(clean.changed_files.all.is_empty());
        assert_eq!(clean.git_commands_run, 2);

        fs::write(
            root.join("src/lib.rs"),
            "pub fn one() -> i32 {\n    2\n}\npub fn two() -> i32 {\n    3\n}\n",
        )
        .expect("modify lib.rs");
        fs::write(root.join("src/new.rs"), "pub fn extra() {}\n").expect("write untracked file");

        let snap = GitSnapshot::capture(root, GitDiffMode::WithHunks)
            .expect("snapshot dirty repo with hunks");
        assert!(snap.head.is_some());
        assert!(snap.is_dirty);
        assert_eq!(snap.git_commands_run, 3);
        assert!(snap.changed_files.all.contains("src/lib.rs"));
        assert!(snap.changed_files.all.contains("src/new.rs"));
        assert!(snap.changed_files.untracked.contains("src/new.rs"));
        assert!(!snap.changed_files.untracked.contains("src/lib.rs"));

        let hunks = snap.changed_hunks().expect("hunks populated");
        assert_eq!(hunks.get("src/new.rs"), Some(&FileChangedLines::AllLines));
        let lib_hunks = hunks.get("src/lib.rs").expect("lib.rs hunks present");
        assert!(lib_hunks.contains_line(2));
        assert!(lib_hunks.contains_line(4));
        assert!(!lib_hunks.contains_line(1));

        let (head, dirty) = snap.head_and_dirty();
        assert_eq!(head, snap.head);
        assert!(dirty);
    }

    #[test]
    fn returns_none_outside_git_worktree() {
        let temp = tempfile::tempdir().expect("create tempdir");
        assert!(GitSnapshot::capture(temp.path(), GitDiffMode::StatusOnly).is_none());
    }
}
