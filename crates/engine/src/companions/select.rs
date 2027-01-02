//! Companion tool selection bitmask for `--tool` filtering and D0/D1 gate deduplication.

use unsloppy_schema::types::{Lang, Phase};

use crate::pack::LanguagePack;
use crate::step_exec::should_skip_step;

/// Compact bitmask selecting which external companion collectors are eligible to run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CompanionMask(u16);

impl CompanionMask {
    /// No external companions enabled.
    pub(crate) const NONE: Self = Self(0);
    /// `cargo-deslopfy` Rust AI-slop analyzer.
    pub(crate) const DESLOPFY: Self = Self(1 << 0);
    /// Fast Rust ecosystem security/dependency companions (`cargo-audit`, `cargo-outdated`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, `cargo-anneal`).
    pub(crate) const RUST_ECO: Self = Self(1 << 1);
    /// `deslop-please` architecture/complexity analyzer.
    pub(crate) const DESLOP_PLEASE: Self = Self(1 << 2);
    /// `tokensave` call-graph quality analyzer.
    pub(crate) const TOKENSAVE: Self = Self(1 << 3);
    /// `anti-slop` UI/a11y/copy analyzer.
    pub(crate) const ANTISLOP: Self = Self(1 << 4);
    /// Deep report-ingesting companions (`cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, `fast-anything`).
    pub(crate) const DEEP: Self = Self(1 << 5);
    /// Fast TS/JS linter (`oxlint` / `biome`).
    pub(crate) const TS_LINT: Self = Self(1 << 6);
    /// GitHub Actions security analyzer (`zizmor`).
    pub(crate) const ZIZMOR: Self = Self(1 << 7);
    /// Optional `auditmysite` SARIF report ingestion.
    pub(crate) const AUDITMYSITE: Self = Self(1 << 8);
    /// All external companion collectors enabled.
    pub(crate) const ALL: Self = Self(0b1_1111_1111);

    /// Returns `true` when zero companion collectors are selected.
    #[must_use]
    pub(crate) const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when all bits in `flag` are set in `self`.
    #[must_use]
    pub(crate) const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// Returns the union of two companion masks.
    #[must_use]
    pub(crate) const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` when any selected companion hashes workspace source-file metadata stamps.
    #[must_use]
    pub(crate) const fn needs_file_stamps(self) -> bool {
        (self.0
            & (Self::DESLOPFY.0
                | Self::RUST_ECO.0
                | Self::DESLOP_PLEASE.0
                | Self::ANTISLOP.0
                | Self::TS_LINT.0
                | Self::ZIZMOR.0))
            != 0
    }

    /// Maps an optional `--tool` / `tool` filter to the minimal companion subset that can emit matching findings.
    #[must_use]
    pub(crate) fn from_tool_filter(tool_filter: Option<&str>) -> Self {
        let Some(raw) = tool_filter.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::ALL;
        };
        match raw.to_ascii_lowercase().as_str() {
            "unsloppy" | "deslop" | "custom-rule" => Self::NONE,
            "deslopfy" | "cargo-deslopfy" => Self::DESLOPFY,
            "deslop-please" | "deslop_please" => Self::DESLOP_PLEASE,
            "tokensave" => Self::TOKENSAVE,
            "antislop" | "anti-slop" => Self::ANTISLOP,
            "oxlint" | "biome" | "ts-lint" | "ts_lint" => Self::TS_LINT,
            "zizmor" | "gha-zizmor" | "gha_zizmor" => Self::ZIZMOR,
            "auditmysite" => Self::AUDITMYSITE,
            "cargo-audit" | "audit" | "cargo-outdated" | "outdated" | "cargo-geiger" | "geiger"
            | "cargo-vet" | "vet" | "cargo-hakari" | "hakari" | "cargo-anneal" | "anneal"
            | "rust-eco" | "rust_eco" => Self::RUST_ECO,
            "cargo-llvm-cov" | "llvm-cov" | "llvm_cov" | "cargo-mutants" | "mutants"
            | "cargo-careful" | "careful" | "rust-anything" | "rust_anything" | "fast-anything"
            | "fast_anything" => Self::DEEP,
            _ => Self::NONE,
        }
    }

    /// Computes which D0 companions will already be executed by D1 build-gate steps in `phase`.
    #[must_use]
    pub(crate) fn d1_covered_companions(
        phase: Phase,
        skip_steps: &[String],
        enabled_packs: &[&dyn LanguagePack],
    ) -> Self {
        if phase == Phase::PreCommit {
            return Self::NONE;
        }
        let mut covered = Self::NONE;
        let has_rust = enabled_packs.iter().any(|p| p.lang() == Lang::Rust);
        if has_rust && !should_skip_step(skip_steps, "rust_deslopfy", "rust_deslopfy") {
            covered = covered.union(Self::DESLOPFY);
        }

        let mut dp_step_count = 0usize;
        let mut dp_steps_active = true;
        for pack in enabled_packs {
            let step_name = match pack.lang() {
                Lang::Rust => "rust_deslop_please",
                Lang::Go => "go_deslop_please",
                Lang::TypeScript => "ts_deslop_please",
                _ => continue,
            };
            dp_step_count += 1;
            if should_skip_step(skip_steps, step_name, step_name) {
                dp_steps_active = false;
            }
        }
        if dp_step_count > 0 && dp_steps_active {
            covered = covered.union(Self::DESLOP_PLEASE);
        }
        if enabled_packs.iter().any(|p| p.lang() == Lang::TypeScript)
            && !should_skip_step(skip_steps, "ts_lint", "ts_lint")
        {
            covered = covered.union(Self::TS_LINT);
        }
        if phase == Phase::PrePr && !should_skip_step(skip_steps, "gha_zizmor", "gha_zizmor") {
            covered = covered.union(Self::ZIZMOR);
        }
        covered
    }
}

#[cfg(test)]
mod tests {
    use super::CompanionMask;

    #[test]
    fn maps_tool_filters_to_minimal_companion_subsets() {
        assert_eq!(CompanionMask::from_tool_filter(None), CompanionMask::ALL);
        assert_eq!(
            CompanionMask::from_tool_filter(Some("unsloppy")),
            CompanionMask::NONE
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("deslop")),
            CompanionMask::NONE
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("custom-rule")),
            CompanionMask::NONE
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("deslopfy")),
            CompanionMask::DESLOPFY
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("deslop-please")),
            CompanionMask::DESLOP_PLEASE
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("tokensave")),
            CompanionMask::TOKENSAVE
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("antislop")),
            CompanionMask::ANTISLOP
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("cargo-audit")),
            CompanionMask::RUST_ECO
        );
        assert_eq!(
            CompanionMask::from_tool_filter(Some("cargo-llvm-cov")),
            CompanionMask::DEEP
        );
        assert!(!CompanionMask::TOKENSAVE.needs_file_stamps());
        assert!(CompanionMask::DESLOPFY.needs_file_stamps());
    }
}
