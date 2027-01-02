//! TypeScript verification pack: 11 fast D0 static rules, D1 tooling gate, doctor, and init.

pub mod arch_boundary;
pub(crate) mod ast;
pub mod build_gate;
pub mod doctor_init;
pub mod rules_catalog;
pub mod scan_source;
pub mod strip;
pub mod tla;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rayon::prelude::*;
use unsloppy_engine::native_cache::{ToolProbeSpec, probe_tools_for_provenance};
use unsloppy_engine::pack::{
    DoctorCheck, GateContext, InitAction, LanguagePack, PackScan, ScanContext,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{Lang, RuleProbe, RuleSpec, StepResult};

/// TypeScript verification pack.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypeScriptPack;

impl LanguagePack for TypeScriptPack {
    fn lang(&self) -> Lang {
        Lang::TypeScript
    }

    fn rules(&self) -> &'static [RuleSpec] {
        rules_catalog::TS_RULES
    }

    fn rule_probes(&self) -> &'static [RuleProbe] {
        rules_catalog::TS_PROBES
    }

    fn detect(&self, root: &Path) -> bool {
        !WorkspaceRoots::discover_on_disk(root).ts_roots().is_empty()
    }

    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan {
        let ts_files = unsloppy_scan::walker::prod_files_for_lang(ctx.files, Lang::TypeScript);
        let mut scan = scan_source::scan_ts_prod_sources(&ts_files);
        scan.findings
            .extend(arch_boundary::check_ts_arch_boundaries_for(
                &ts_files,
                &ctx.config.ts_layer_order,
            ));
        scan
    }

    fn supports_per_file_cache(&self) -> bool {
        true
    }

    fn scan_static_subset(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
    ) -> Vec<(String, PackScan)> {
        let mut targets = unsloppy_engine::pack::select_pack_files(ctx.files, target_indices);
        targets.retain(|f| f.lang == Lang::TypeScript);
        let scan_one = |file: &&ScannedFile| {
            if !file.is_prod_source() {
                return (file.rel_path.clone(), PackScan::default());
            }
            let single = std::slice::from_ref(file);
            let mut scan = scan_source::scan_ts_prod_sources(single);
            scan.findings
                .extend(arch_boundary::check_ts_arch_boundaries_for(
                    single,
                    &ctx.config.ts_layer_order,
                ));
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
                program: "bun",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "node",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "deslop-please",
                version_arg: "--version",
            },
        ];
        let mut tools = probe_tools_for_provenance(root, PROBE_SPECS);
        let roots = WorkspaceRoots::discover_on_disk(root);
        if tla::repo_has_tla_specs_in_roots(root, &roots)
            && let Some((_bin, ver)) = tla::resolve_tla_binary_in_roots(root, &roots)
        {
            tools.insert("tla".to_string(), ver);
        }
        let mut locks = BTreeMap::new();
        for sub in roots.ts_roots() {
            let sub_root = if sub.is_empty() {
                root.to_path_buf()
            } else {
                root.join(sub)
            };
            for lock_name in ["bun.lock", "package-lock.json", "pnpm-lock.yaml"] {
                if let Ok(bytes) = fs::read(sub_root.join(lock_name)) {
                    let key = if sub.is_empty() {
                        lock_name.to_string()
                    } else {
                        format!("{sub}/{lock_name}")
                    };
                    locks.insert(key, fnv1a_64_hex(&bytes));
                }
            }
        }
        (tools, locks)
    }

    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult> {
        build_gate::run_ts_build_steps(ctx)
    }

    fn doctor_probes(&self, root: &Path) -> Vec<DoctorCheck> {
        doctor_init::probe_ts_environment(root)
    }

    fn init_actions(&self, root: &Path) -> Vec<InitAction> {
        doctor_init::plan_ts_init(root)
    }
}
