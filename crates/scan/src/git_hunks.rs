//! Git unified-zero diff hunk parser for `hunks_only` changed-line filtering.

use std::collections::BTreeMap;
use std::path::Path;

use unsloppy_sys::run_command_bounded;

use crate::walker::{git_head_sha, git_porcelain_z_status};

const DIFF_ARGS_HEAD: &[&str] = &[
    "-c",
    "core.quotePath=false",
    "diff",
    "--unified=0",
    "--no-color",
    "--no-ext-diff",
    "HEAD",
];
const DIFF_ARGS_WORKTREE: &[&str] = &[
    "-c",
    "core.quotePath=false",
    "diff",
    "--unified=0",
    "--no-color",
    "--no-ext-diff",
];
const DIFF_ARGS_CACHED: &[&str] = &[
    "-c",
    "core.quotePath=false",
    "diff",
    "--cached",
    "--unified=0",
    "--no-color",
    "--no-ext-diff",
];

/// Changed line coverage for one modified or untracked file in the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChangedLines {
    /// Untracked or newly created file where every line belongs to the change.
    AllLines,
    /// Inclusive 1-based `(start, end)` line ranges added or modified in the diff.
    Ranges(Vec<(usize, usize)>),
}

impl FileChangedLines {
    /// Returns `true` when 1-based `line` falls inside this file's changed lines.
    #[must_use]
    pub fn contains_line(&self, line: usize) -> bool {
        match self {
            Self::AllLines => true,
            Self::Ranges(ranges) => ranges
                .iter()
                .any(|&(start, end)| line >= start && line <= end),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffAnchor {
    Head,
    WorkingTreeAndCached,
}

pub(crate) fn collect_diff_hunks_into(
    root: &Path,
    anchor: DiffAnchor,
    out: &mut BTreeMap<String, FileChangedLines>,
) -> usize {
    let batches: &[&[&str]] = match anchor {
        DiffAnchor::Head => &[DIFF_ARGS_HEAD],
        DiffAnchor::WorkingTreeAndCached => &[DIFF_ARGS_WORKTREE, DIFF_ARGS_CACHED],
    };
    let mut commands = 0usize;
    for args in batches {
        commands += 1;
        if let Ok(diff) = run_command_bounded("git", args, root, 5_000)
            && diff.exit_code == Some(0)
        {
            parse_unified_zero_diff(&diff.stdout, out);
        }
    }
    commands
}

/// Computes changed/added line ranges per workspace-relative file from uncommitted git state.
///
/// Returns `None` outside a git worktree or when `git` is unavailable.
#[must_use]
pub fn git_changed_hunks(root: &Path) -> Option<BTreeMap<String, FileChangedLines>> {
    let status_stdout = git_porcelain_z_status(root)?;
    let mut map: BTreeMap<String, FileChangedLines> = BTreeMap::new();
    collect_untracked_from_porcelain_z(&status_stdout, &mut map);
    let anchor = if git_head_sha(root).is_some() {
        DiffAnchor::Head
    } else {
        DiffAnchor::WorkingTreeAndCached
    };
    let _ = collect_diff_hunks_into(root, anchor, &mut map);
    Some(map)
}

/// Parses `git diff --unified=0` output and appends inclusive `(start, end)` added/modified ranges.
pub fn parse_unified_zero_diff(diff_text: &str, out: &mut BTreeMap<String, FileChangedLines>) {
    let mut current_file: Option<String> = None;

    for line in diff_text.lines() {
        if let Some(raw_path) = line.strip_prefix("+++ ") {
            let trimmed = raw_path.trim();
            if trimmed == "/dev/null" {
                current_file = None;
            } else {
                let rel = trimmed
                    .strip_prefix("b/")
                    .unwrap_or(trimmed)
                    .replace('\\', "/");
                current_file = (!rel.is_empty()).then_some(rel);
            }
            continue;
        }
        if !line.starts_with("@@ ") {
            continue;
        }
        let Some(rel_path) = current_file.as_ref() else {
            continue;
        };
        if let Some(range) = parse_hunk_new_range(line) {
            match out.entry(rel_path.clone()) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    slot.insert(FileChangedLines::Ranges(vec![range]));
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    if let FileChangedLines::Ranges(ranges) = slot.get_mut() {
                        ranges.push(range);
                    }
                }
            }
        }
    }
}

fn parse_hunk_new_range(header: &str) -> Option<(usize, usize)> {
    let plus_idx = header.find('+')?;
    let after_plus = &header[plus_idx + 1..];
    let token_end = after_plus.find([' ', '@']).unwrap_or(after_plus.len());
    let spec = &after_plus[..token_end];
    let (start_str, count_str) = match spec.split_once(',') {
        Some((s, c)) => (s, Some(c)),
        None => (spec, None),
    };
    let start: usize = start_str.parse().ok()?;
    let count: usize = match count_str {
        Some(raw) => raw.parse().ok()?,
        None => 1,
    };
    if count == 0 || start == 0 {
        return None;
    }
    let end = start.saturating_add(count.saturating_sub(1));
    Some((start, end))
}

fn collect_untracked_from_porcelain_z(stdout: &str, out: &mut BTreeMap<String, FileChangedLines>) {
    let mut tokens = stdout.split('\0');
    while let Some(entry) = tokens.next() {
        if entry.len() < 4 || entry.as_bytes().get(2) != Some(&b' ') {
            continue;
        }
        let Some(xy) = entry.get(..2) else {
            continue;
        };
        let Some(path) = entry.get(3..) else {
            continue;
        };
        if xy.contains('R') || xy.contains('C') {
            let _ = tokens.next();
        }
        if xy == "??" && !path.is_empty() {
            out.insert(path.replace('\\', "/"), FileChangedLines::AllLines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_added_modified_and_deleted_hunks_accurately() {
        let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -10,0 +11,3 @@ fn a() {}
+line 11
+line 12
+line 13
@@ -20 +23 @@ fn b() {}
-old
+new
@@ -30,2 +32,0 @@ fn c() {}
-del1
-del2
diff --git a/src/removed.rs b/src/removed.rs
--- a/src/removed.rs
+++ /dev/null
@@ -1,2 +0,0 @@
-gone
";
        let mut map = BTreeMap::new();
        parse_unified_zero_diff(diff, &mut map);
        let entry = &map["src/lib.rs"];
        assert!(!entry.contains_line(10));
        assert!(entry.contains_line(11));
        assert!(entry.contains_line(13));
        assert!(!entry.contains_line(14));
        assert!(entry.contains_line(23));
        assert!(!entry.contains_line(32));
        assert!(!map.contains_key("src/removed.rs"));
    }

    #[test]
    fn collects_untracked_files_as_all_lines() {
        let mut map = BTreeMap::new();
        collect_untracked_from_porcelain_z(
            "?? src/new_mod.rs\0?? src/new_dir/nested.rs\0 M src/old.rs\0",
            &mut map,
        );
        assert_eq!(map.get("src/new_mod.rs"), Some(&FileChangedLines::AllLines));
        assert_eq!(
            map.get("src/new_dir/nested.rs"),
            Some(&FileChangedLines::AllLines)
        );
        assert!(!map.contains_key("src/old.rs"));
    }
}
