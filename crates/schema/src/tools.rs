//! Single-source-of-truth declarative registry for external verification tools.
//!
//! Adding or upgrading an external tool (`cargo-audit`, `cargo-outdated`, `cargo-nextest`,
//! `deslop-please`, `cargo-deslopfy`, `tokensave`, etc.) updates ONE entry here — `config`,
//! `doctor`, `gate --with`, finding classification, and programmatic SDK introspection all read
//! from [`TOOL_SPECS`].

/// Declarative metadata describing one external verification tool integrated by `unsloppy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolSpec {
    /// Canonical tool identifier used in `rust_deep_checks` / `--with` (or companion label).
    pub key: &'static str,
    /// Executable binary name probed on `PATH`.
    pub binary: &'static str,
    /// Accepted CLI / config aliases mapping to [`Self::key`].
    pub aliases: &'static [&'static str],
    /// Rule-ID prefix emitted for findings ingested from this tool (empty if none).
    pub finding_prefix: &'static str,
    /// Human-readable tool label in reports and facets.
    pub tool_label: &'static str,
    /// Finding facet category (`security`, `dependencies`, `coverage`, `testing`, etc.).
    pub facet_category: &'static str,
    /// Recommended installation command shown in `unsloppy doctor` and degraded gate steps.
    pub install_cmd: &'static str,
    /// Minimum required semver version, if enforced.
    pub min_version: Option<&'static str>,
    /// Whether this tool can be toggled via `rust_deep_checks` / `unsloppy gate --with`.
    pub deep_check: bool,
}

/// Complete declarative registry of external companion and deep-check tools supported by `unsloppy`.
pub const TOOL_SPECS: &[ToolSpec] = &[
    ToolSpec {
        key: "audit",
        binary: "cargo-audit",
        aliases: &["audit", "cargo-audit", "rust_audit"],
        finding_prefix: "CARGO_AUDIT_",
        tool_label: "cargo-audit",
        facet_category: "security",
        install_cmd: "cargo install cargo-audit --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "outdated",
        binary: "cargo-outdated",
        aliases: &["outdated", "cargo-outdated", "rust_outdated"],
        finding_prefix: "CARGO_OUTDATED_",
        tool_label: "cargo-outdated",
        facet_category: "dependencies",
        install_cmd: "cargo install cargo-outdated --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "geiger",
        binary: "cargo-geiger",
        aliases: &["geiger", "cargo-geiger", "rust_geiger"],
        finding_prefix: "CARGO_GEIGER_",
        tool_label: "cargo-geiger",
        facet_category: "security",
        install_cmd: "cargo install cargo-geiger --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "llvm-cov",
        binary: "cargo-llvm-cov",
        aliases: &[
            "llvm-cov",
            "llvm_cov",
            "cargo-llvm-cov",
            "rust_llvm_cov",
            "cov",
            "coverage",
        ],
        finding_prefix: "CARGO_LLVM_COV_",
        tool_label: "cargo-llvm-cov",
        facet_category: "coverage",
        install_cmd: "cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "careful",
        binary: "cargo-careful",
        aliases: &["careful", "cargo-careful", "rust_careful"],
        finding_prefix: "CARGO_CAREFUL_",
        tool_label: "cargo-careful",
        facet_category: "security",
        install_cmd: "cargo install cargo-careful --locked && rustup component add rust-src --toolchain nightly",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "mutants",
        binary: "cargo-mutants",
        aliases: &["mutants", "cargo-mutants", "rust_mutants"],
        finding_prefix: "CARGO_MUTANTS_",
        tool_label: "cargo-mutants",
        facet_category: "testing",
        install_cmd: "cargo install cargo-mutants --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "anneal",
        binary: "cargo-anneal",
        aliases: &["anneal", "cargo-anneal", "rust_anneal"],
        finding_prefix: "CARGO_ANNEAL_",
        tool_label: "cargo-anneal",
        facet_category: "verification",
        install_cmd: "cargo install --locked cargo-anneal && cargo anneal setup",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "hakari",
        binary: "cargo-hakari",
        aliases: &["hakari", "cargo-hakari", "cargo_hakari", "rust_hakari"],
        finding_prefix: "CARGO_HAKARI_",
        tool_label: "cargo-hakari",
        facet_category: "build",
        install_cmd: "cargo install cargo-hakari --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "vet",
        binary: "cargo-vet",
        aliases: &["vet", "cargo-vet", "rust_vet"],
        finding_prefix: "CARGO_VET_",
        tool_label: "cargo-vet",
        facet_category: "security",
        install_cmd: "cargo install cargo-vet --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "rust-anything",
        binary: "rust-anything",
        aliases: &["rust-anything", "rust_anything"],
        finding_prefix: "RUST_ANYTHING_",
        tool_label: "rust-anything",
        facet_category: "verification",
        install_cmd: "cargo install rust-anything --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "fast-anything",
        binary: "fast-anything",
        aliases: &["fast-anything", "fast_anything"],
        finding_prefix: "FAST_ANYTHING_",
        tool_label: "fast-anything",
        facet_category: "performance",
        install_cmd: "cargo install fast-anything --locked",
        min_version: None,
        deep_check: true,
    },
    ToolSpec {
        key: "nextest",
        binary: "cargo-nextest",
        aliases: &["nextest", "cargo-nextest"],
        finding_prefix: "",
        tool_label: "cargo-nextest",
        facet_category: "testing",
        install_cmd: "cargo install cargo-nextest --locked",
        min_version: None,
        deep_check: false,
    },
    ToolSpec {
        key: "deslop-please",
        binary: "deslop-please",
        aliases: &["deslop-please", "deslop_please"],
        finding_prefix: "DESLOP_PLEASE_",
        tool_label: "deslop-please",
        facet_category: "architecture",
        install_cmd: "cargo install deslop-please --locked",
        min_version: Some("0.3.0"),
        deep_check: false,
    },
    ToolSpec {
        key: "deslopfy",
        binary: "cargo-deslopfy",
        aliases: &["deslopfy", "cargo-deslopfy"],
        finding_prefix: "DESLOPFY_",
        tool_label: "deslopfy",
        facet_category: "reliability",
        install_cmd: "cargo install cargo-deslopfy --locked",
        min_version: None,
        deep_check: false,
    },
    ToolSpec {
        key: "tokensave",
        binary: "tokensave",
        aliases: &["tokensave"],
        finding_prefix: "TOKENSAVE_",
        tool_label: "tokensave",
        facet_category: "architecture",
        install_cmd: "cargo install tokensave-cli --locked",
        min_version: None,
        deep_check: false,
    },
    ToolSpec {
        key: "antislop",
        binary: "antislop",
        aliases: &["antislop", "anti-slop"],
        finding_prefix: "ANTISLOP_",
        tool_label: "antislop",
        facet_category: "ui-a11y",
        install_cmd: "Enable the antislop plugin in Antigravity or add DESIGN.md",
        min_version: None,
        deep_check: false,
    },
];

/// Resolves a user-supplied `rust_deep_checks` or `--with` alias to its canonical key.
#[must_use]
pub fn resolve_deep_check_key(raw: &str) -> Option<&'static str> {
    let norm = raw.trim().to_ascii_lowercase();
    TOOL_SPECS
        .iter()
        .find(|spec| spec.deep_check && spec.aliases.contains(&norm.as_str()))
        .map(|spec| spec.key)
}

/// Returns all canonical `rust_deep_checks` / `--with` keys in deterministic registry order.
#[must_use]
pub fn all_deep_check_keys() -> Vec<&'static str> {
    TOOL_SPECS
        .iter()
        .filter(|spec| spec.deep_check)
        .map(|spec| spec.key)
        .collect()
}

/// Looks up the [`ToolSpec`] whose `finding_prefix` matches a rule ID (e.g. `CARGO_OUTDATED_COMPAT`).
#[must_use]
pub fn tool_for_finding_id(rule_id: &str) -> Option<&'static ToolSpec> {
    TOOL_SPECS
        .iter()
        .find(|spec| !spec.finding_prefix.is_empty() && rule_id.starts_with(spec.finding_prefix))
}

/// Looks up a [`ToolSpec`] by canonical key (e.g. `"audit"`, `"outdated"`, `"nextest"`).
#[must_use]
pub fn tool_by_key(key: &str) -> Option<&'static ToolSpec> {
    TOOL_SPECS.iter().find(|spec| spec.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_aliases_and_finding_prefixes_from_single_registry() {
        assert_eq!(resolve_deep_check_key("cargo-outdated"), Some("outdated"));
        assert_eq!(resolve_deep_check_key("rust_audit"), Some("audit"));
        assert_eq!(resolve_deep_check_key("coverage"), Some("llvm-cov"));
        assert_eq!(resolve_deep_check_key("unknown"), None);
        assert_eq!(
            tool_for_finding_id("CARGO_OUTDATED_COMPAT").map(|t| (t.tool_label, t.facet_category)),
            Some(("cargo-outdated", "dependencies"))
        );
        assert_eq!(
            tool_for_finding_id("CARGO_AUDIT_RUSTSEC_2026_0001").map(|t| t.tool_label),
            Some("cargo-audit")
        );
        assert!(all_deep_check_keys().contains(&"outdated"));
    }
}
