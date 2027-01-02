//! Static D0 scanner for all Rust `.rs` source rules and production escape-hatch metrics.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::OnceLock;

use rayon::prelude::*;
use unsloppy_engine::pack::PackScan;
use unsloppy_scan::alloc_util::{collect_lines_in_bump, with_scan_arena};
use unsloppy_scan::walker::{ScannedFile, read_file_text};
use unsloppy_schema::types::{CodeAssumptions, FileScope, Lang};

use super::assumptions::{count_stripped_assumptions, merge_assumptions};
use super::checks::{
    FileScanHints, check_unsafe_and_lint_attrs, collect_library_crate_dirs, is_library_source,
};
use super::idioms::{collect_lexical_signature_findings, has_unjustified_ignore_test};
use super::line_scan::{
    FileScanAccum, FileScanMeta, ParseMode, append_file_level_findings, scan_idiom_and_panic_line,
    scan_resource_and_module_line,
};
use super::test_mods::{collect_cfg_test_module_paths, is_cfg_test_or_support_file};
use crate::ast::api_guidelines::collect_api_guidelines_findings;
use crate::ast::async_rules::collect_async_findings;
use crate::ast::beautiful_rust::collect_beautiful_rust_findings;
use crate::ast::regex_cache::collect_uncached_regex_findings;
use crate::ast::regions::strip_rust_with_parsed_ast;
use crate::ast::rules::collect_ast_signature_findings;
use crate::ast::rust_idioms::{TargetKind, collect_rust_idiom_findings};
use crate::ast::utf8_slice::collect_utf8_byte_slice_findings;
use crate::rules_catalog::make_finding;

/// Scans all discovered `.rs` files in `files` in a single pass, returning both
/// D0 rule findings and production escape-hatch metrics (`PackScan`).
pub(crate) const fn is_rust_non_manifest(file: &ScannedFile) -> bool {
    matches!(file.lang, Lang::Rust) && !file.is_manifest
}

#[must_use]
pub fn scan_rust_sources(root: &Path, files: &[ScannedFile]) -> PackScan {
    let path_index: BTreeSet<&str> = files
        .iter()
        .filter(|f| f.lang == Lang::Rust)
        .map(|f| f.rel_path.as_str())
        .collect();
    let rust_files: Vec<&ScannedFile> = files.iter().filter(|f| is_rust_non_manifest(f)).collect();
    let library_crate_dirs = collect_library_crate_dirs(root, &path_index);
    let cfg_test_paths = collect_cfg_test_module_paths(&rust_files);

    rust_files
        .par_iter()
        .map(|file| {
            scan_single_rust_file(
                root,
                file,
                &path_index,
                &library_crate_dirs,
                &cfg_test_paths,
            )
        })
        .reduce(PackScan::default, merge_pack_scans)
}

/// Scans only the Rust source files at `target_indices` inside `all_files`, reusing precomputed
/// `cfg_test_paths` and Rust-only `path_index` for per-file cache soundness without duplicate disk reads.
#[must_use]
pub(crate) fn scan_rust_sources_subset_with_cfg_test_paths(
    root: &Path,
    all_files: &[ScannedFile],
    target_indices: &[usize],
    cfg_test_paths: &BTreeSet<String>,
) -> Vec<(String, PackScan)> {
    let path_index: BTreeSet<&str> = all_files
        .iter()
        .filter(|f| f.lang == Lang::Rust)
        .map(|f| f.rel_path.as_str())
        .collect();
    let library_crate_dirs = collect_library_crate_dirs(root, &path_index);
    let targets: Vec<&ScannedFile> = target_indices
        .iter()
        .filter_map(|&idx| all_files.get(idx))
        .filter(|f| is_rust_non_manifest(f))
        .collect();
    targets
        .par_iter()
        .map(|file| {
            (
                file.rel_path.clone(),
                scan_single_rust_file(root, file, &path_index, &library_crate_dirs, cfg_test_paths),
            )
        })
        .collect()
}

fn merge_pack_scans(mut a: PackScan, b: PackScan) -> PackScan {
    a.findings.extend(b.findings);
    a.assumptions = merge_assumptions(a.assumptions, b.assumptions);
    a
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceRole {
    ProductionLib,
    ProductionOther,
    NonProduction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TestFileKind {
    Regular,
    CfgTestSupport,
}

fn scan_single_rust_file(
    root: &Path,
    file: &ScannedFile,
    path_index: &BTreeSet<&str>,
    library_crate_dirs: &BTreeSet<&str>,
    cfg_test_paths: &BTreeSet<String>,
) -> PackScan {
    let Some(raw) = read_file_text(file) else {
        return PackScan::default();
    };
    with_scan_arena(|bump| {
        let test_kind = if is_cfg_test_or_support_file(&file.rel_path, cfg_test_paths) {
            TestFileKind::CfgTestSupport
        } else {
            TestFileKind::Regular
        };
        let is_prod = file.scope == FileScope::Production && test_kind == TestFileKind::Regular;
        let needs_ast = file.scope.is_production_code() && test_kind == TestFileKind::Regular;
        let raw_lines = collect_lines_in_bump(raw, bump);
        let parsed = needs_ast.then(|| syn::parse_file(raw).ok()).flatten();
        let stripped = strip_rust_with_parsed_ast(raw, parsed.as_ref());
        let mut findings = Vec::new();
        let assumptions = if is_prod {
            count_stripped_assumptions(&stripped)
        } else {
            CodeAssumptions::default()
        };
        let role = if !is_prod {
            SourceRole::NonProduction
        } else if is_library_source(root, file, path_index, library_crate_dirs) {
            SourceRole::ProductionLib
        } else {
            SourceRole::ProductionOther
        };
        let meta = FileScanMeta {
            file,
            path_index,
            parse_mode: if parsed.is_some() {
                ParseMode::Ast
            } else {
                ParseMode::Lexical
            },
            hints: FileScanHints::from_source(raw),
            stripped: &stripped,
            bump,
            full_code_cell: OnceLock::new(),
        };

        if let Some(ast_file) = &parsed {
            run_ast_file_checks(
                &meta,
                &raw_lines,
                ast_file,
                raw,
                role,
                test_kind,
                &mut findings,
            );
        } else if test_kind == TestFileKind::Regular && file.scope.is_production_code() {
            collect_lexical_signature_findings(file, &raw_lines, &stripped, &mut findings);
        }

        let accum = scan_stripped_lines(&meta, &raw_lines, role, test_kind, &mut findings);
        append_file_level_findings(&meta, &accum, &mut findings);
        PackScan {
            findings,
            assumptions,
        }
    })
}

fn run_ast_file_checks(
    meta: &FileScanMeta<'_, '_>,
    raw_lines: &[&str],
    ast_file: &syn::File,
    raw: &str,
    role: SourceRole,
    test_kind: TestFileKind,
    findings: &mut Vec<unsloppy_schema::types::Finding>,
) {
    if test_kind == TestFileKind::Regular {
        collect_ast_signature_findings(meta.file, raw_lines, meta.stripped, ast_file, findings);
        let target_kind = if role == SourceRole::ProductionLib {
            TargetKind::Library
        } else {
            TargetKind::Other
        };
        collect_rust_idiom_findings(
            meta.file,
            raw_lines,
            meta.stripped,
            ast_file,
            target_kind,
            findings,
        );
        collect_api_guidelines_findings(
            meta.file,
            raw_lines,
            meta.stripped,
            ast_file,
            target_kind,
            findings,
        );
        collect_beautiful_rust_findings(
            meta.file,
            raw_lines,
            meta.stripped,
            ast_file,
            target_kind,
            findings,
        );
    }
    if raw.contains("async") || raw.contains("std::sync::") {
        let async_hint = if raw.contains("std::sync::") || raw.contains("use std::") {
            meta.full_code()
        } else {
            ""
        };
        collect_async_findings(
            meta.file,
            raw_lines,
            meta.stripped,
            ast_file,
            async_hint,
            findings,
        );
    }
    if raw.contains("Regex::new(") {
        collect_uncached_regex_findings(meta.file, raw_lines, meta.stripped, ast_file, findings);
    }
    if raw.contains("[..") || raw.contains("..]") || raw.contains("..=") {
        collect_utf8_byte_slice_findings(meta.file, raw_lines, meta.stripped, ast_file, findings);
    }
}

fn scan_stripped_lines(
    meta: &FileScanMeta<'_, '_>,
    raw_lines: &[&str],
    role: SourceRole,
    test_kind: TestFileKind,
    findings: &mut Vec<unsloppy_schema::types::Finding>,
) -> FileScanAccum {
    let mut accum = FileScanAccum::default();
    let is_prod = role != SourceRole::NonProduction;
    let check_unsafe_or_lint = meta
        .hints
        .has(FileScanHints::UNSAFE | FileScanHints::ALLOW_OR_EXPECT);
    let check_ignore = meta.hints.has(FileScanHints::IGNORE_ATTR);
    let check_clones = is_prod && meta.hints.has(FileScanHints::CLONE_CALL);
    let can_scan_prod = meta.file.scope.is_production_code() && test_kind == TestFileKind::Regular;

    for (idx, line) in meta.stripped.iter().enumerate() {
        let raw_line = raw_lines.get(idx).copied().unwrap_or("").trim();
        if check_unsafe_or_lint {
            check_unsafe_and_lint_attrs(
                meta.file,
                raw_lines,
                meta.stripped,
                idx,
                meta.hints,
                findings,
            );
        }
        if check_ignore && has_unjustified_ignore_test(raw_line, line.code.as_str()) {
            findings.push(make_finding(
                "RUST_UNJUSTIFIED_IGNORE_TEST",
                meta.file,
                idx + 1,
                raw_line,
            ));
        }
        if line.in_test || !can_scan_prod {
            continue;
        }
        scan_idiom_and_panic_line(meta, raw_lines, meta.stripped, idx, raw_line, findings);
        scan_resource_and_module_line(meta, meta.stripped, idx, raw_line, &mut accum, findings);
        if is_prod {
            accum.prod_lines += 1;
            if check_clones
                && !line.code.contains("Arc::clone(")
                && !line.code.contains("Rc::clone(")
            {
                accum.clone_count += line.code.matches(".clone()").count();
            }
        }
    }
    accum
}

#[cfg(test)]
mod tests {
    use super::*;
    use unsloppy_scan::walker::new_scanned_file;

    #[test]
    fn falls_back_to_lexical_signature_rules_when_syntax_is_invalid() {
        let broken = "pub fn broken(s: &String, force: bool) -> Result<(), Box<dyn Error>> {\n    let unfinished = (\n";
        let file = new_scanned_file(
            "src/lib.rs".to_string(),
            "src/lib.rs".into(),
            Lang::Rust,
            FileScope::Production,
        );
        let raw_lines: Vec<&str> = broken.lines().collect();
        let stripped = strip_rust_with_parsed_ast(broken, None);
        let mut findings = Vec::new();
        collect_lexical_signature_findings(&file, &raw_lines, &stripped, &mut findings);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "RUST_BOX_DYN_ERROR_API");
        assert!(findings.iter().all(|f| f.line == 1));
    }

    #[test]
    fn scan_single_rust_file_skips_cfg_test_support_modules() {
        let tmp = tempfile::tempdir().expect("create temp directory");
        let support_path = tmp.path().join("src/helpers_mod.rs");
        std::fs::create_dir_all(tmp.path().join("src")).expect("create src directory");
        let fixture = format!("pub fn helper() -> usize {{ Some(1).{}() }}\n", "unwrap");
        std::fs::write(&support_path, fixture).expect("write test support fixture");
        let file = new_scanned_file(
            "src/helpers_mod.rs".to_string(),
            support_path,
            Lang::Rust,
            FileScope::Production,
        );
        let path_index: BTreeSet<&str> = ["src/helpers_mod.rs"].into_iter().collect();
        let lib_dirs = BTreeSet::new();
        let cfg_test_paths: BTreeSet<String> =
            ["src/helpers_mod.rs".to_string()].into_iter().collect();
        let support_scan =
            scan_single_rust_file(tmp.path(), &file, &path_index, &lib_dirs, &cfg_test_paths);
        assert!(
            support_scan.findings.is_empty(),
            "cfg(test) support module should not emit production findings: {:?}",
            support_scan.findings
        );

        let prod_scan =
            scan_single_rust_file(tmp.path(), &file, &path_index, &lib_dirs, &BTreeSet::new());
        assert!(
            prod_scan
                .findings
                .iter()
                .any(|f| f.rule_id == "RUST_PROD_UNWRAP"),
            "production file should still emit RUST_PROD_UNWRAP: {:?}",
            prod_scan.findings
        );
    }
}
