//! Symlink-safe parallel file walker and git repository state helpers.

use std::alloc::Global;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ignore::{ParallelVisitor, ParallelVisitorBuilder, WalkBuilder, WalkState};
use unsloppy_schema::types::{FileScope, Lang, RepoConfig};
use unsloppy_sys::{normalize_rel_path, run_command_bounded};

/// Discovered source or manifest file in the workspace.
#[derive(Debug, Clone)]
pub struct ScannedFile {
    /// Workspace-relative POSIX path.
    pub rel_path: String,
    /// Absolute filesystem path.
    pub abs_path: PathBuf,
    /// Detected language family (or `Agnostic` for generic configs).
    pub lang: Lang,
    /// Production, test, bench, example, or build script scope.
    pub scope: FileScope,
    /// True if filename is `Cargo.toml`, `go.mod`, `package.json`, etc.
    pub is_manifest: bool,
    /// Lazy shared UTF-8 source cache populated on first `read_text` call.
    pub cached_text: Arc<OnceLock<Option<String>>>,
    /// Lazy shared `len:mtime_ns` metadata stamp populated on first cache/fingerprint lookup.
    pub cached_meta_stamp: Arc<OnceLock<String>>,
}

impl PartialEq for ScannedFile {
    fn eq(&self, other: &Self) -> bool {
        self.rel_path == other.rel_path
            && self.abs_path == other.abs_path
            && self.lang == other.lang
            && self.scope == other.scope
            && self.is_manifest == other.is_manifest
    }
}

impl Eq for ScannedFile {}

impl ScannedFile {
    /// Returns `true` for non-manifest production source files.
    #[must_use]
    pub const fn is_prod_source(&self) -> bool {
        matches!(self.scope, FileScope::Production) && !self.is_manifest
    }
}

/// Returns all non-manifest production files matching `lang`.
#[must_use]
pub fn prod_files_for_lang(files: &[ScannedFile], lang: Lang) -> Vec<&ScannedFile> {
    files
        .iter()
        .filter(|f| f.lang == lang && f.is_prod_source())
        .collect()
}

/// Creates a source file descriptor with an empty lazy UTF-8 text cache.
#[must_use]
pub fn new_scanned_file(
    rel_path: String,
    abs_path: PathBuf,
    lang: Lang,
    scope: FileScope,
) -> ScannedFile {
    ScannedFile {
        rel_path,
        abs_path,
        lang,
        scope,
        is_manifest: false,
        cached_text: Arc::new(OnceLock::new()),
        cached_meta_stamp: Arc::new(OnceLock::new()),
    }
}

/// Normalizes a user-supplied relative path into clean POSIX forward-slash form.
#[must_use]
pub fn normalize_slash_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_string()
}

/// Creates a virtual in-memory [`ScannedFile`] pre-populated with `content` so D0 and AST
/// analyzers evaluate unsaved draft buffers directly without reading or writing disk.
#[must_use]
pub fn new_in_memory_file(root: &Path, rel_path: &str, content: String) -> ScannedFile {
    let normalized = normalize_slash_path(rel_path);
    let file_name = normalized.rsplit('/').next().unwrap_or(normalized.as_str());
    let (lang, is_manifest) = classify_file(file_name);
    let scope = classify_scope(&normalized, file_name);
    let text_cell = OnceLock::new();
    let _ = text_cell.set(Some(content));
    ScannedFile {
        abs_path: root.join(&normalized),
        rel_path: normalized,
        lang,
        scope,
        is_manifest,
        cached_text: Arc::new(text_cell),
        cached_meta_stamp: Arc::new(OnceLock::new()),
    }
}

const MAX_SOURCE_READ_BYTES: usize = 16 * 1024 * 1024;
const MAX_AGNOSTIC_READ_BYTES: usize = 2 * 1024 * 1024;

/// Reads and caches UTF-8 source text once per file across all core and pack scanners.
#[must_use]
pub fn read_file_text(file: &ScannedFile) -> Option<&str> {
    file.cached_text
        .get_or_init(|| {
            let cap = if file.lang == Lang::Agnostic {
                MAX_AGNOSTIC_READ_BYTES
            } else {
                MAX_SOURCE_READ_BYTES
            };
            let buf = crate::alloc_util::read_bounded_bytes_in(&file.abs_path, cap, Global)?;
            String::from_utf8(buf).ok()
        })
        .as_deref()
}

const DEFAULT_SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    ".unsloppy",
    ".ohmyrust",
    ".tokensave",
];

struct CollectorBuilder<'a> {
    root: &'a Path,
    collected: &'a Mutex<Vec<ScannedFile>>,
}

impl<'s> ParallelVisitorBuilder<'s> for CollectorBuilder<'s> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 's> {
        Box::new(CollectorWorker {
            root: self.root,
            local: Vec::with_capacity(64),
            collected: self.collected,
        })
    }
}

struct CollectorWorker<'a> {
    root: &'a Path,
    local: Vec<ScannedFile>,
    collected: &'a Mutex<Vec<ScannedFile>>,
}

impl ParallelVisitor for CollectorWorker<'_> {
    fn visit(&mut self, entry: Result<ignore::DirEntry, ignore::Error>) -> WalkState {
        let Ok(entry) = entry else {
            return WalkState::Continue;
        };
        if entry.depth() == 0 || entry.path_is_symlink() {
            return WalkState::Continue;
        }
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            return WalkState::Continue;
        }
        let Some(name_str) = entry.file_name().to_str() else {
            return WalkState::Continue;
        };
        let Some(rel) = normalize_rel_path(self.root, entry.path()) else {
            return WalkState::Continue;
        };
        let (lang, is_manifest) = classify_file(name_str);
        let scope = classify_scope(&rel, name_str);
        let path = entry.into_path();
        let mut sf = new_scanned_file(rel, path, lang, scope);
        sf.is_manifest = is_manifest;
        self.local.push(sf);
        WalkState::Continue
    }
}

impl Drop for CollectorWorker<'_> {
    fn drop(&mut self) {
        if self.local.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.collected.lock() {
            guard.append(&mut self.local);
        }
    }
}

/// Walks `root` safely in parallel (skipping symlinks, `.gitignore` rules, build outputs, and configured excluded directories).
#[must_use]
pub fn discover_files(root: &Path, config: &RepoConfig) -> Vec<ScannedFile> {
    let root_owned = root.to_path_buf();
    let exclude_dirs = config.exclude_dirs.clone();

    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .parents(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.path_is_symlink() {
                return false;
            }
            let Some(name_str) = entry.file_name().to_str() else {
                return false;
            };
            let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
            if is_dir {
                let Some(rel) = normalize_rel_path(&root_owned, entry.path()) else {
                    return false;
                };
                return !should_skip_dir(name_str, &rel, &exclude_dirs);
            }
            true
        });

    let collected = Mutex::new(Vec::new());
    let mut visitor_builder = CollectorBuilder {
        root,
        collected: &collected,
    };
    builder.build_parallel().visit(&mut visitor_builder);

    let mut out = collected.into_inner().unwrap_or_default();
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

pub(crate) fn git_head_sha(root: &Path) -> Option<String> {
    run_command_bounded("git", &["rev-parse", "HEAD"], root, 3_000)
        .ok()
        .filter(|out| out.exit_code == Some(0))
        .map(|out| out.stdout.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) fn git_porcelain_z_status(root: &Path) -> Option<String> {
    let out = run_command_bounded(
        "git",
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        root,
        3_000,
    )
    .ok()?;
    (out.exit_code == Some(0)).then_some(out.stdout)
}

/// Returns `(git_head_sha, is_dirty)` for `root`, or `(None, false)` outside a git repo.
#[must_use]
pub fn git_head_and_dirty(root: &Path) -> (Option<String>, bool) {
    let head = git_head_sha(root);

    let dirty = head.is_some()
        && run_command_bounded("git", &["status", "--porcelain"], root, 3_000)
            .ok()
            .filter(|out| out.exit_code == Some(0))
            .is_some_and(|out| !out.stdout.trim().is_empty());

    (head, dirty)
}

/// Workspace-relative changed paths split into all dirty paths and newly created untracked paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitChangedFiles {
    /// All modified, staged, renamed, copied, and untracked non-gitignored file paths.
    pub all: BTreeSet<String>,
    /// Subset of [`Self::all`] corresponding to untracked (`??`) files absent from `git diff HEAD`.
    pub untracked: BTreeSet<String>,
}

/// Returns workspace-relative paths modified or untracked (including files inside new untracked
/// directories) according to `git status --porcelain=v1 -z --untracked-files=all`.
#[must_use]
pub fn git_changed_files(root: &Path) -> Option<BTreeSet<String>> {
    git_changed_files_detailed(root).map(|changed| changed.all)
}

/// Returns modified and untracked workspace-relative paths split by tracked vs. untracked status,
/// expanding newly created untracked directories via `--untracked-files=all`.
#[must_use]
pub fn git_changed_files_detailed(root: &Path) -> Option<GitChangedFiles> {
    let stdout = git_porcelain_z_status(root)?;
    Some(parse_porcelain_z_detailed(&stdout))
}

/// Parses NUL-delimited `git status --porcelain=v1 -z` output into normalized POSIX paths.
#[must_use]
pub fn parse_porcelain_z(stdout: &str) -> BTreeSet<String> {
    parse_porcelain_z_detailed(stdout).all
}

/// Parses NUL-delimited `git status --porcelain=v1 -z` output, separating untracked (`??`) files.
#[must_use]
pub fn parse_porcelain_z_detailed(stdout: &str) -> GitChangedFiles {
    let mut out = GitChangedFiles::default();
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
        if !path.is_empty() {
            let normalized = path.replace('\\', "/");
            if xy == "??" {
                out.untracked.insert(normalized.clone());
            }
            out.all.insert(normalized);
        }
    }
    out
}

fn should_skip_dir(name: &str, rel: &str, exclude_dirs: &[String]) -> bool {
    if DEFAULT_SKIP_DIRS.contains(&name) {
        return true;
    }
    exclude_dirs.iter().any(|ex| {
        let trimmed = ex.trim_end_matches('/');
        rel == trimmed
            || name == ex
            || (rel.starts_with(trimmed) && rel.as_bytes().get(trimmed.len()) == Some(&b'/'))
    })
}

fn classify_file(name: &str) -> (Lang, bool) {
    match name {
        "Cargo.toml" => (Lang::Rust, true),
        "go.mod" | "go.work" | ".go-arch-lint.yml" => (Lang::Go, true),
        "package.json" | "tsconfig.json" => (Lang::TypeScript, true),
        _ => {
            if name.ends_with(".rs") {
                (Lang::Rust, false)
            } else if name.ends_with(".go") {
                (Lang::Go, false)
            } else if name.ends_with(".ts") || name.ends_with(".tsx") {
                (Lang::TypeScript, false)
            } else {
                (Lang::Agnostic, false)
            }
        }
    }
}

/// Public scope classification reusable by tests and scanners.
#[must_use]
pub fn classify_scope(rel: &str, name: &str) -> FileScope {
    let mut is_example = false;
    let mut is_test_dir = false;
    for seg in rel.split('/') {
        match seg {
            "benches" | "bench" => return FileScope::Bench,
            "examples" | "example" => is_example = true,
            "tests" | "test" | "__tests__" | "testdata" => is_test_dir = true,
            _ => {}
        }
    }
    if name.ends_with("_bench.rs") {
        return FileScope::Bench;
    }
    if is_example {
        return FileScope::Example;
    }
    if name == "build.rs" && !rel.contains("/src/") && rel != "src/build.rs" {
        return FileScope::BuildScript;
    }
    if is_test_dir
        || name == "tests.rs"
        || name.ends_with("_test.rs")
        || name.ends_with("_tests.rs")
        || name.ends_with("_test.go")
        || name.ends_with(".test.ts")
        || name.ends_with(".test.tsx")
        || name.ends_with(".test.js")
        || name.ends_with(".test.mjs")
        || name.ends_with(".spec.ts")
        || name.ends_with(".spec.tsx")
        || name.ends_with(".spec.js")
        || name.ends_with(".spec.mjs")
        || (name.starts_with("test_") && name.ends_with(".py"))
        || name.ends_with("_test.py")
    {
        return FileScope::Test;
    }
    FileScope::Production
}

/// Counts occurrences of `needle` byte in `line` as a signed offset.
#[must_use]
pub fn count_byte(line: &str, needle: u8) -> isize {
    isize::try_from(line.bytes().filter(|&b| b == needle).count()).unwrap_or(0)
}

/// Returns `true` if `trimmed` begins a Rust `#[cfg(test)]` / `#[cfg(all(test, ...))]` item.
#[must_use]
pub fn is_rust_test_attr(trimmed: &str) -> bool {
    trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with("#[cfg(all(test")
}

/// Advances Rust `#[cfg(test)]` module skipping state across `trimmed`, returning `true` if inside tests.
pub fn step_rust_test_mod(trimmed: &str, in_test_mod: &mut bool, depth: &mut isize) -> bool {
    if is_rust_test_attr(trimmed) {
        *in_test_mod = true;
        *depth = 0;
    }
    if *in_test_mod {
        *depth += count_byte(trimmed, b'{') - count_byte(trimmed, b'}');
        if (*depth <= 0 && trimmed.contains('}')) || (*depth == 0 && trimmed.ends_with(';')) {
            *in_test_mod = false;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests;
