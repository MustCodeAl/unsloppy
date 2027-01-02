//! Pure Cargo feature-flag, test-count parsing, and target-detection helpers for `build_gate`.

use std::path::Path;

use unsloppy_scan::dsm::workspace_member_dirs;
use unsloppy_scan::walker::{discover_files, read_file_text};
use unsloppy_schema::types::{RepoConfig, TestCounts};
use unsloppy_sys::{read_cargo_manifest, run_command_bounded};

/// Returns `true` if any discovered Rust file contains a `#[kani::proof]` harness attribute.
#[must_use]
pub fn repo_has_kani_proofs(root: &Path) -> bool {
    let files = discover_files(root, &RepoConfig::default());
    files.iter().any(|f| {
        crate::scan::source::is_rust_non_manifest(f)
            && read_file_text(f)
                .is_some_and(|src| src.contains("#[kani::proof]") || src.contains("kani::proof)"))
    })
}

fn has_workspace_library_member(root: &Path) -> bool {
    workspace_member_dirs(root).into_iter().any(|dir| {
        dir.join("src/lib.rs").is_file()
            || read_cargo_manifest(&dir).is_some_and(|raw| raw.contains("[lib]"))
    })
}

/// Returns the newest `v*` git tag sorted by semantic version descending.
#[must_use]
pub fn latest_semver_baseline_tag(root: &Path) -> Option<String> {
    let out = run_command_bounded(
        "git",
        &["tag", "--list", "v*", "--sort=-v:refname"],
        root,
        2_000,
    )
    .ok()?;
    if out.exit_code != Some(0) {
        return None;
    }
    out.stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToString::to_string)
}

/// Returns `true` if `root` exposes a root or workspace library target alongside at least one `v*` git tag.
///
/// Workspaces without a root `src/lib.rs` and `publish = false` crates with `v*` git tags are both
/// eligible because `cargo-semver-checks` can verify against `--baseline-rev <tag>`.
#[must_use]
pub fn repo_has_semver_target(root: &Path) -> bool {
    let root_is_lib = root.join("src/lib.rs").is_file()
        || read_cargo_manifest(root).is_some_and(|raw| raw.contains("[lib]"));
    if !root_is_lib && !has_workspace_library_member(root) {
        return false;
    }
    latest_semver_baseline_tag(root).is_some()
}

pub(crate) fn probe_deslopfy_subcommand_version(root: &Path) -> Option<String> {
    run_command_bounded("cargo", &["deslopfy", "--version"], root, 3_000)
        .ok()
        .filter(|o| o.exit_code == Some(0))
        .map(|o| o.stdout.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(super) fn feature_args(cfg: &RepoConfig) -> Vec<String> {
    unsloppy_engine::pack::rust_feature_cli_args(&cfg.rust_feature_selection)
}

pub(super) fn combine_test_counts(
    a: Option<TestCounts>,
    b: Option<TestCounts>,
) -> Option<TestCounts> {
    match (a, b) {
        (None, None) => None,
        (Some(x), None) | (None, Some(x)) => Some(x),
        (Some(x), Some(y)) => Some(TestCounts {
            passed: x.passed.saturating_add(y.passed),
            ignored: x.ignored.saturating_add(y.ignored),
        }),
    }
}

/// Parses passed and ignored test counts from `cargo test` or `cargo nextest` output.
#[must_use]
pub(crate) fn parse_cargo_test_counts(stdout: &str, stderr: &str) -> Option<TestCounts> {
    let mut totals = TestCounts::default();
    let mut found = false;
    for raw_line in stdout.lines().chain(stderr.lines()) {
        let line = raw_line.trim();
        if line.starts_with("test result:") {
            if let Some(p) = extract_count_before(line, "passed") {
                totals.passed = totals.passed.saturating_add(p);
                found = true;
            }
            if let Some(ig) = extract_count_before(line, "ignored") {
                totals.ignored = totals.ignored.saturating_add(ig);
                found = true;
            }
        } else if line.contains("tests run:") && line.contains("passed") {
            if let Some(p) = extract_count_before(line, "passed") {
                totals.passed = totals.passed.saturating_add(p);
                found = true;
            }
            if let Some(sk) = extract_count_before(line, "skipped") {
                totals.ignored = totals.ignored.saturating_add(sk);
                found = true;
            }
        }
    }
    if found { Some(totals) } else { None }
}

fn extract_count_before(line: &str, keyword: &str) -> Option<usize> {
    let words: Vec<&str> = line.split_whitespace().collect();
    for pair in words.windows(2) {
        let label = pair[1].trim_end_matches([';', ',', '.']);
        if label == keyword
            && let Ok(n) = pair[0].parse::<usize>()
        {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_test_and_nextest_counts() {
        let cargo_out = "\
test result: ok. 8 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 36 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
";
        assert_eq!(
            parse_cargo_test_counts(cargo_out, ""),
            Some(TestCounts {
                passed: 44,
                ignored: 1
            })
        );

        let nextest_err = "     Summary [   0.421s] 47 tests run: 45 passed, 2 skipped\n";
        assert_eq!(
            parse_cargo_test_counts("", nextest_err),
            Some(TestCounts {
                passed: 45,
                ignored: 2
            })
        );
    }

    fn init_tagged_git_repo(dir: &Path, tags: &[&str]) {
        let run = |args: &[&str]| {
            let out = run_command_bounded("git", args, dir, 5_000).expect("run git in test");
            assert_eq!(
                out.exit_code,
                Some(0),
                "git {:?} failed: {}",
                args,
                out.stderr
            );
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@example.com"]);
        run(&["config", "user.name", "Test"]);
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "init"]);
        for tag in tags {
            run(&["tag", tag]);
        }
    }

    #[test]
    fn repo_has_semver_target_detects_workspace_lib_and_publish_false_with_tags() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[workspace]\nresolver = \"3\"\nmembers = [\"crates/*\"]\n",
        )
        .expect("write root Cargo.toml");
        let member = tmp.path().join("crates/core");
        std::fs::create_dir_all(member.join("src")).expect("mkdir src");
        std::fs::write(
            member.join("Cargo.toml"),
            "[package]\nname = \"core\"\nversion = \"0.2.0\"\npublish = false\n",
        )
        .expect("write member Cargo.toml");
        std::fs::write(member.join("src/lib.rs"), "pub fn ping() {}\n").expect("write lib.rs");

        assert!(
            !repo_has_semver_target(tmp.path()),
            "untagged workspace should not report semver target"
        );
        init_tagged_git_repo(tmp.path(), &["v0.1.0", "v0.10.2", "v0.9.0"]);
        assert!(repo_has_semver_target(tmp.path()));
        assert_eq!(
            latest_semver_baseline_tag(tmp.path()).as_deref(),
            Some("v0.10.2")
        );
    }

    #[test]
    fn repo_has_semver_target_allows_single_publish_false_lib_with_tag() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(tmp.path().join("src")).expect("mkdir src");
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\npublish = false\n",
        )
        .expect("write Cargo.toml");
        std::fs::write(tmp.path().join("src/lib.rs"), "pub fn f() {}\n").expect("write lib.rs");
        init_tagged_git_repo(tmp.path(), &["v0.1.0"]);
        assert!(repo_has_semver_target(tmp.path()));
    }
}
