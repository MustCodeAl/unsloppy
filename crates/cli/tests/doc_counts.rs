//! Ensures documented D0 rule counts in `README.md` and `docs/ARCHITECTURE.md` match live catalogs.

use unsloppy_engine::pack::LanguagePack;
use unsloppy_lang_go::GoPack;
use unsloppy_lang_rust::RustPack;
use unsloppy_lang_ts::TypeScriptPack;
use unsloppy_lang_wire::WirePack;
use unsloppy_scan::rules::CORE_RULES;

#[test]
fn readme_and_architecture_rule_counts_match_catalogs() {
    let core = CORE_RULES
        .iter()
        .filter(|r| r.id.starts_with("CORE_"))
        .count();
    let ui = CORE_RULES
        .iter()
        .filter(|r| r.id.starts_with("UI_"))
        .count();
    let rust = RustPack.rules().len();
    let go = GoPack.rules().len();
    let ts = TypeScriptPack.rules().len();
    let wire = WirePack.rules().len();
    let total = CORE_RULES.len() + rust + go + ts + wire;

    let readme = include_str!("../../../README.md");
    for expected in [
        format!("{total} native deterministic rules"),
        format!("`CORE_*` ({core}"),
        format!("`UI_*` ({ui}"),
        format!("`RUST_*` ({rust})"),
        format!("`GO_*` ({go}"),
        format!("`TS_*` ({ts})"),
        format!("`WIRE_*` ({wire})"),
    ] {
        assert!(
            readme.contains(&expected),
            "README.md missing catalog-aligned count `{expected}`"
        );
    }

    let arch = include_str!("../../../docs/architecture.mdx");
    for expected in [
        format!("{rust}-rule static scanner"),
        format!("{go} static D0 rules"),
        format!("{ts} static D0 rules"),
        format!("{wire} cross-language contract rules"),
    ] {
        assert!(
            arch.contains(&expected),
            "docs/architecture.mdx missing catalog-aligned count `{expected}`"
        );
    }
}
