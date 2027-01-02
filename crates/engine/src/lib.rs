//! Orchestration engine dispatching check, gate, doctor, and init across language packs.

mod companion_antislop;
mod companion_cache;
pub mod companion_deslop_please;
mod companion_findings;
mod companions;
mod doctor_companions;
pub mod native_cache;
pub mod pack;
pub mod runner;
pub(crate) mod scheduler;
pub mod selftest;
mod selftest_fixtures;
pub mod step_exec;

pub(crate) use companions::{
    auditmysite as companion_auditmysite, deep_tools as companion_deep_tools,
    filters as companion_filters, gate_steps as companion_gate_steps,
    rust_ecosystem as companion_rust_ecosystem, select as companion_select,
    tokensave as companion_tokensave, ts_zizmor as companion_ts_zizmor, util as companion_util,
};
