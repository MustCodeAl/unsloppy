//! Shared slash-separated path glob and scoped-exception matching backed by `globset`.

use globset::GlobBuilder;

/// Returns `true` if `rel_path` matches a slash-separated glob (`*`, `**`, `?`, `{a,b}`, `[...]`).
#[must_use]
pub fn path_glob_matches(pattern: &str, rel_path: &str) -> bool {
    let pat = normalize_glob(pattern);
    let cand = normalize_glob(rel_path);
    if pat == cand {
        return true;
    }
    if pat.is_empty() {
        return false;
    }
    let Ok(glob) = GlobBuilder::new(pat).literal_separator(true).build() else {
        return false;
    };
    glob.compile_matcher().is_match(cand)
}

/// Returns `true` if `rel_path` matches a waiver or `[[exceptions]]` path selector.
///
/// Supports exact relative paths (`src/foo.rs`), directory prefixes (`tests/support` or
/// `tests/support/`), and full `globset` globs (`crates/*/tests/**`, `**/*.generated.ts`).
#[must_use]
pub fn waiver_path_matches(pattern: &str, rel_path: &str) -> bool {
    let pat = normalize_glob(pattern);
    let cand = normalize_glob(rel_path);
    if pat.is_empty() {
        return false;
    }
    if pat == cand {
        return true;
    }
    if !pat.contains(['*', '?', '[', '{']) {
        return cand
            .strip_prefix(pat)
            .is_some_and(|rest| rest.starts_with('/'));
    }
    path_glob_matches(pat, cand)
}

fn normalize_glob(raw: &str) -> &str {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed == "." { "" } else { trimmed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_dir_prefix_and_globset_patterns() {
        assert!(waiver_path_matches("src/lib.rs", "src/lib.rs"));
        assert!(!waiver_path_matches("src/lib.rs", "src/lib.rs.bak"));
        assert!(waiver_path_matches("tests/support", "tests/support/mod.rs"));
        assert!(waiver_path_matches(
            "tests/support/",
            "tests/support/deep/a.rs"
        ));
        assert!(waiver_path_matches(
            "crates/*/tests/**",
            "crates/cli/tests/support/sbrs.rs"
        ));
        assert!(!waiver_path_matches(
            "crates/*/tests/**",
            "crates/cli/src/lib.rs"
        ));
        assert!(path_glob_matches(
            "**/*.{ts,tsx}",
            "web/src/components/App.tsx"
        ));
    }
}
