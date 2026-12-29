//! Orchestration engine dispatching check, gate, doctor, and init across language packs.

mod check_helpers;
mod companion_antislop;
mod companion_cache;
pub mod companion_deslop_please;
mod companion_findings;
mod companions;
mod doctor_companions;
mod gate_runner;
pub mod native_cache;
pub mod pack;
pub mod runner;
pub mod selftest;
mod selftest_fixtures;
pub mod step_exec;

pub(crate) use companions::{
    deep_tools as companion_deep_tools, rust_ecosystem as companion_rust_ecosystem,
    select as companion_select, tokensave as companion_tokensave, util as companion_util,
};
