//! Go verification pack: 13 fast D0 static rules, `.go-arch-lint.yml` v3 boundary enforcement (root & nested monorepo modules), and D1 Go toolchain gate.

pub mod arch_boundary;
pub(crate) mod ast;
pub mod build_gate;
pub mod doctor_init;
pub mod rules_catalog;
pub mod scan_source;
pub mod strip;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use rayon::prelude::*;
use unsloppy_engine::native_cache::{
    ToolProbeSpec, file_metadata_stamp, probe_tools_for_provenance,
};
use unsloppy_engine::pack::{
    DoctorCheck, GateContext, InitAction, LanguagePack, PackScan, ScanContext,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{Finding, Lang, RuleProbe, RuleSpec, StepResult};

/// Go verification pack.
#[derive(Debug, Clone, Copy, Default)]
pub struct GoPack;

impl LanguagePack for GoPack {
    fn lang(&self) -> Lang {
        Lang::Go
    }

    fn rules(&self) -> &'static [RuleSpec] {
        rules_catalog::GO_RULES
    }

    fn rule_probes(&self) -> &'static [RuleProbe] {
        rules_catalog::GO_PROBES
    }

    fn detect(&self, root: &Path) -> bool {
        root.join("go.mod").is_file()
            || root.join("go.work").is_file()
            || !WorkspaceRoots::discover_on_disk(root).go_roots().is_empty()
    }

    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan {
        let mut scan = scan_source::scan_go_sources(ctx.files);
        scan.findings
            .extend(arch_boundary::check_go_arch_boundaries(ctx.root, ctx.files));
        scan
    }

    fn supports_per_file_cache(&self) -> bool {
        true
    }

    fn extra_cache_salt(&self, ctx: &ScanContext<'_>) -> String {
        let mut buf = String::with_capacity(256);
        let mut mod_prefixes = BTreeSet::new();
        if ctx.root.join("go.mod").is_file() {
            mod_prefixes.insert(String::new());
        }
        for file in ctx.files {
            if file.lang == Lang::Go {
                let _ = writeln!(buf, "g={}", file.rel_path);
            }
            if file.rel_path == "go.mod" {
                mod_prefixes.insert(String::new());
            } else if let Some(prefix) = file.rel_path.strip_suffix("/go.mod") {
                mod_prefixes.insert(prefix.to_owned());
            }
        }
        for prefix in mod_prefixes {
            let mod_dir = if prefix.is_empty() {
                ctx.root.to_path_buf()
            } else {
                ctx.root.join(&prefix)
            };
            let _ = writeln!(
                buf,
                "m={prefix}|{}|{}",
                file_metadata_stamp(&mod_dir.join("go.mod")),
                file_metadata_stamp(&mod_dir.join(".go-arch-lint.yml"))
            );
        }
        fnv1a_64_hex(buf.as_bytes())
    }

    fn scan_static_subset(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
    ) -> Vec<(String, PackScan)> {
        let targets: Vec<&ScannedFile> = target_indices
            .iter()
            .filter_map(|&idx| ctx.files.get(idx))
            .filter(|f| f.lang == Lang::Go)
            .collect();
        let mut by_file: BTreeMap<String, Vec<Finding>> = BTreeMap::new();
        for finding in arch_boundary::check_go_arch_boundaries(ctx.root, ctx.files) {
            by_file
                .entry(finding.file.clone())
                .or_default()
                .push(finding);
        }
        let scan_one = |file: &&ScannedFile| {
            let mut scan = scan_source::scan_go_sources(std::slice::from_ref(*file));
            if let Some(extra) = by_file.get(&file.rel_path) {
                scan.findings.extend(extra.iter().cloned());
            }
            (file.rel_path.clone(), scan)
        };
        if targets.len() >= 8 {
            targets.par_iter().map(scan_one).collect()
        } else {
            targets.iter().map(scan_one).collect()
        }
    }

    fn collect_provenance(
        &self,
        root: &Path,
    ) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        const PROBE_SPECS: &[ToolProbeSpec<'static>] = &[
            ToolProbeSpec::Version {
                program: "go",
                version_arg: "version",
            },
            ToolProbeSpec::Version {
                program: "deslop-please",
                version_arg: "--version",
            },
        ];
        let tools = probe_tools_for_provenance(root, PROBE_SPECS);
        let mut locks = BTreeMap::new();
        for sub in WorkspaceRoots::discover_on_disk(root).go_roots() {
            let sum_path = if sub.is_empty() {
                root.join("go.sum")
            } else {
                root.join(sub).join("go.sum")
            };
            if let Ok(bytes) = fs::read(sum_path) {
                let key = if sub.is_empty() {
                    "go.sum".to_string()
                } else {
                    format!("{sub}/go.sum")
                };
                locks.insert(key, fnv1a_64_hex(&bytes));
            }
        }
        (tools, locks)
    }

    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult> {
        build_gate::run_go_build_steps(ctx)
    }

    fn doctor_probes(&self, root: &Path) -> Vec<DoctorCheck> {
        doctor_init::probe_go_environment(root)
    }

    fn init_actions(&self, root: &Path) -> Vec<InitAction> {
        doctor_init::plan_go_init(root)
    }
}
