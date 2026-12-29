//! Flagship Rust verification pack: 53 native non-Clippy D0 static rules (+ Clippy lint delegation), lockfile/timing analysis, D1 build gate, doctor, and init.

mod ast;
pub mod build_gate;
pub mod crate_context;
mod crate_context_meta;
mod crate_guides;
pub mod deps;
mod doctor_cache;
pub mod doctor_init;
pub mod local_api;
pub mod rules_catalog;
pub mod scan;
pub mod strip;
pub mod timings;

pub use scan::{manifest as scan_manifest, source as scan_source};

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

thread_local! {
    static LAST_CFG_TEST_CACHE: RefCell<Option<(String, BTreeSet<String>)>> = const { RefCell::new(None) };
}

use unsloppy_engine::native_cache::{ToolProbeSpec, probe_tools_for_provenance};
use unsloppy_engine::pack::{
    DoctorCheck, GateContext, InitAction, LanguagePack, PackScan, ScanContext,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{CodeAssumptions, Lang, RuleProbe, RuleSpec, StepResult};

/// Rust verification pack.
#[derive(Debug, Clone, Copy, Default)]
pub struct RustPack;

impl LanguagePack for RustPack {
    fn lang(&self) -> Lang {
        Lang::Rust
    }

    fn rules(&self) -> &'static [RuleSpec] {
        rules_catalog::RUST_RULES
    }

    fn rule_probes(&self) -> &'static [RuleProbe] {
        rules_catalog::RUST_PROBES
    }

    fn detect(&self, root: &Path) -> bool {
        root.join("Cargo.toml").is_file()
            || !WorkspaceRoots::discover_on_disk(root)
                .rust_roots()
                .is_empty()
    }

    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan {
        let mut scan = scan::source::scan_rust_sources(ctx.root, ctx.files);
        scan.findings
            .extend(scan::manifest::scan_cargo_manifests(ctx.files));
        scan
    }

    fn supports_per_file_cache(&self) -> bool {
        true
    }

    fn extra_cache_salt(&self, ctx: &ScanContext<'_>) -> String {
        let mut buf = String::with_capacity(ctx.files.len().saturating_mul(16));
        let mut rust_files: Vec<&ScannedFile> = Vec::new();
        for file in ctx.files {
            if file.lang == Lang::Rust {
                let _ = writeln!(buf, "p={}", file.rel_path);
                if file.is_manifest {
                    let (is_tauri, has_lib) =
                        file.abs_path.parent().map_or((false, false), |dir| {
                            (
                                scan::checks::is_tauri_app_dir(dir),
                                dir.join("src/lib.rs").is_file(),
                            )
                        });
                    let _ = writeln!(buf, "m={}|{is_tauri}|{has_lib}", file.rel_path);
                } else {
                    rust_files.push(file);
                }
            }
        }
        let cfg_test_paths =
            scan::test_mods::collect_cfg_test_module_paths_cached(ctx.root, &rust_files);
        for cfg_test_path in &cfg_test_paths {
            let _ = writeln!(buf, "t={cfg_test_path}");
        }
        let salt = fnv1a_64_hex(buf.as_bytes());
        LAST_CFG_TEST_CACHE.with(|cell| {
            *cell.borrow_mut() = Some((salt.clone(), cfg_test_paths));
        });
        salt
    }

    fn scan_static_subset(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
    ) -> Vec<(String, PackScan)> {
        self.scan_static_subset_with_salt(ctx, target_indices, "")
    }

    fn scan_static_subset_with_salt(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
        salt: &str,
    ) -> Vec<(String, PackScan)> {
        let reused_cfg_test = if salt.is_empty() {
            None
        } else {
            LAST_CFG_TEST_CACHE.with(|cell| {
                let mut slot = cell.borrow_mut();
                if slot.as_ref().is_some_and(|(key, _)| key == salt) {
                    slot.take().map(|(_, paths)| paths)
                } else {
                    None
                }
            })
        };
        let cfg_test_paths = reused_cfg_test.unwrap_or_else(|| {
            let rust_files: Vec<&ScannedFile> = ctx
                .files
                .iter()
                .filter(|f| f.lang == Lang::Rust && !f.is_manifest)
                .collect();
            scan::test_mods::collect_cfg_test_module_paths_cached(ctx.root, &rust_files)
        });
        let mut results = scan::source::scan_rust_sources_subset_with_cfg_test_paths(
            ctx.root,
            ctx.files,
            target_indices,
            &cfg_test_paths,
        );
        for &idx in target_indices {
            let Some(file) = ctx.files.get(idx) else {
                continue;
            };
            if file.lang == Lang::Rust && file.is_manifest {
                results.push((
                    file.rel_path.clone(),
                    PackScan {
                        findings: scan::manifest::scan_cargo_manifest_file(file),
                        assumptions: CodeAssumptions::default(),
                    },
                ));
            }
        }
        results
    }

    fn collect_provenance(
        &self,
        root: &Path,
    ) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        const PROBE_SPECS: &[ToolProbeSpec<'static>] = &[
            ToolProbeSpec::Version {
                program: "rustc",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "deslop-please",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-deslopfy",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "mbx",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-audit",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-outdated",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-geiger",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-llvm-cov",
                version_arg: "--version",
            },
            ToolProbeSpec::PresenceOnly {
                program: "cargo-careful",
            },
            ToolProbeSpec::Version {
                program: "cargo-mutants",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-anneal",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-hakari",
                version_arg: "--version",
            },
            ToolProbeSpec::Version {
                program: "cargo-vet",
                version_arg: "--version",
            },
        ];
        let tools = probe_tools_for_provenance(root, PROBE_SPECS);
        let mut locks = BTreeMap::new();
        for sub in WorkspaceRoots::discover_on_disk(root).rust_roots() {
            let lock_path = if sub.is_empty() {
                root.join("Cargo.lock")
            } else {
                root.join(sub).join("Cargo.lock")
            };
            if let Ok(bytes) = fs::read(&lock_path) {
                let key = if sub.is_empty() {
                    "Cargo.lock".to_string()
                } else {
                    format!("{sub}/Cargo.lock")
                };
                locks.insert(key, fnv1a_64_hex(&bytes));
            }
        }
        (tools, locks)
    }

    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult> {
        build_gate::run_rust_build_steps(ctx)
    }

    fn doctor_probes(&self, root: &Path) -> Vec<DoctorCheck> {
        doctor_init::probe_rust_environment(root)
    }

    fn init_actions(&self, root: &Path) -> Vec<InitAction> {
        doctor_init::plan_rust_init(root)
    }
}
