#![cfg(test)]

use std::collections::BTreeSet;

use unsloppy_scan::walker::new_scanned_file;
use unsloppy_schema::types::{FileScope, Lang};

use super::collect_beautiful_rust_findings;
use crate::ast::common::TargetKind;
use crate::ast::regions::strip_rust_with_parsed_ast;

fn scan_lib(src: &str) -> Vec<(String, usize)> {
    let file = new_scanned_file(
        "src/lib.rs".to_string(),
        "src/lib.rs".into(),
        Lang::Rust,
        FileScope::Production,
    );
    let raw_lines: Vec<&str> = src.lines().collect();
    let parsed = syn::parse_file(src).unwrap();
    let stripped = strip_rust_with_parsed_ast(src, Some(&parsed));
    let mut findings = Vec::new();
    collect_beautiful_rust_findings(
        &file,
        &raw_lines,
        &stripped,
        &parsed,
        TargetKind::Library,
        &mut findings,
    );
    findings.into_iter().map(|f| (f.rule_id, f.line)).collect()
}

#[test]
fn catches_all_twelve_beautiful_rust_rules_and_passes_idiomatic_code() {
    let bad = r#"
use std::cell::RefCell;
use std::sync::Arc;

/// Example
/// ```
/// let x = "1".parse::<u32>().unwrap();
/// ```
pub struct Wrapper<T: Clone + Debug>(T);

#[derive(Debug, PartialEq, Eq)]
pub struct Score(u32);
impl Ord for Score {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering { self.0.cmp(&other.0) }
}

pub enum ParseError { Bad }

impl Into<u32> for Score {
    fn into(self) -> u32 { self.0 }
}

impl Score {
    pub fn from_str(s: &str) -> Option<Self> { s.parse().ok().map(Self) }
}

impl Drop for Score {
    fn drop(&mut self) { std::thread::sleep(std::time::Duration::from_millis(1)); }
}

#[derive(Debug)]
pub struct AuthConfig {
    pub api_key: String,
}

pub fn set_global() {
    std::env::set_var("APP_MODE", "prod");
}

pub fn inspect_opt(val: &Option<String>) -> usize {
    val.as_ref().map_or(0, String::len)
}

#[derive(Debug)]
pub struct BadShared {
    pub items: Arc<RefCell<Vec<u32>>>,
}
"#;
    let hits = scan_lib(bad);
    let rules: BTreeSet<&str> = hits.iter().map(|(r, _)| r.as_str()).collect();
    for expected in [
        "RUST_DOC_EXAMPLE_UNWRAP",
        "RUST_DERIVABLE_STRUCT_BOUNDS",
        "RUST_PUBLIC_MISSING_DEBUG",
        "RUST_CUSTOM_ORD_DERIVED_EQ",
        "RUST_ERROR_ENUM_NO_ERROR_IMPL",
        "RUST_PUB_STD_INTO_IMPL",
        "RUST_AD_HOC_FROM_STR",
        "RUST_DROP_BLOCKING",
        "RUST_SENSITIVE_FIELD_DEBUG",
        "RUST_ENV_MUTATION_IN_PROD",
        "RUST_PUB_REF_OPTION_PARAM",
        "RUST_MISMATCHED_SMART_PTR",
    ] {
        assert!(rules.contains(expected), "missing {expected} in {hits:?}");
    }

    let good = r#"
use std::sync::{Arc, Mutex};

/// Example
/// ```no_run
/// // Never call .unwrap() directly in examples
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let _x: u32 = "1".parse()?;
/// # Ok(()) }
/// ```
#[derive(Debug)]
pub struct Wrapper<T>(T);

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("bad input")]
    Bad,
}

impl From<Wrapper<u32>> for u32 {
    fn from(w: Wrapper<u32>) -> Self { w.0 }
}

pub struct AuthConfig {
    pub api_key: String,
    pub has_secret: bool,
}

impl std::fmt::Debug for AuthConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthConfig")
            .field("api_key", &"[REDACTED]")
            .field("has_secret", &self.has_secret)
            .finish()
    }
}

#[derive(Debug)]
pub struct RedactedConfig {
    pub api_key: SecretString,
    pub require_password: bool,
}

pub fn inspect_opt(val: Option<&str>) -> usize {
    val.map_or(0, str::len)
}

pub fn mutate_opt(val: &mut Option<String>) {
    *val = None;
}

#[derive(Debug)]
pub struct GoodShared {
    pub items: Arc<Mutex<Vec<u32>>>,
}
"#;
    let clean = scan_lib(good);
    assert!(clean.is_empty(), "expected clean code, got {clean:?}");
}

#[test]
fn respects_expect_cfg_test_const_from_str_and_custom_into_traits() {
    let edge_cases = r#"
#[derive(Debug)]
#[expect(dead_code, reason = "Internal debug struct redacted by caller")]
pub struct SuppressedSecret {
    pub password: String,
}

#[derive(Debug)]
pub struct ConstParser;
impl ConstParser {
    pub const fn from_str(_s: &str) -> Self { Self }
}

impl custom_mod::Into<u32> for ConstParser {
    fn into(self) -> u32 { 0 }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    #[derive(Debug)]
    pub struct TestSecret {
        pub access_token: String,
        pub bad: Arc<RefCell<u32>>,
    }

    pub fn test_env() {
        std::env::set_var("TEST_VAR", "1");
    }
}
"#;
    let clean = scan_lib(edge_cases);
    assert!(
        clean.is_empty(),
        "expected edge cases to stay clean, got {clean:?}"
    );
}
