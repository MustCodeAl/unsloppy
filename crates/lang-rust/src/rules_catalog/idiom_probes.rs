//! Able-to-fail planted-defect probes covering all 18 native Rust idiom and BeautifulRust D0 rules.

use unsloppy_schema::types::RuleProbe;

/// Able-to-fail probes covering all 18 native Rust idiom and BeautifulRust D0 rules.
pub(super) const IDIOM_PROBES: [RuleProbe; 18] = [
    RuleProbe {
        rule_id: "RUST_STATIC_MUT",
        bad_files: &[("src/lib.rs", "static mut COUNT: usize = 0;\n")],
        good_files: &[(
            "src/lib.rs",
            "use std::sync::atomic::AtomicUsize;\nstatic COUNT: AtomicUsize = AtomicUsize::new(0);\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_PUBLIC_GET_PREFIX",
        bad_files: &[
            (
                "src/lib.rs",
                "pub struct Config { port: u16 }\nimpl Config { pub fn get_port(&self) -> u16 { self.port } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "pub struct Config { port: u16 }\nimpl Config { pub fn port(&self) -> u16 { self.port } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_PUBLIC_WEAK_ERROR",
        bad_files: &[
            (
                "src/lib.rs",
                "pub fn parse_port(raw: &str) -> Result<u16, ()> { raw.parse().map_err(|_e| ()) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "pub struct BadPort(pub std::num::ParseIntError);\npub fn parse_port(raw: &str) -> Result<u16, BadPort> { raw.parse().map_err(BadPort) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_RC_IN_PUBLIC_API",
        bad_files: &[
            (
                "src/lib.rs",
                "use std::rc::Rc;\npub fn share(v: Rc<String>) -> usize { v.len() }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            ("src/lib.rs", "pub fn share(v: &str) -> usize { v.len() }\n"),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_BOX_DYN_ANY",
        bad_files: &[(
            "src/lib.rs",
            "use std::any::Any;\npub fn store(item: Box<dyn Any>) { let _ = item; }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "pub enum Payload { Text(String), Count(u64) }\npub fn store(item: Payload) { let _ = item; }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_PROCESS_EXIT_IN_LIB",
        bad_files: &[
            (
                "src/lib.rs",
                "pub fn abort_now() { std::process::exit(1); }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "/// Signals failure cleanly.\n///\n/// # Errors\n/// Returns `Err` on invalid input.\npub fn abort_now() -> Result<(), std::io::Error> { Err(std::io::Error::other(\"bad state\")) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_PUBLIC_STRING_ERROR",
        bad_files: &[
            (
                "src/lib.rs",
                "/// Parses input.\n///\n/// # Errors\n/// Returns `Err` on invalid input.\npub fn parse(s: &str) -> Result<u32, String> { s.parse().map_err(|e| e.to_string()) }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "/// Parses input.\n///\n/// # Errors\n/// Returns `Err` on invalid integer.\npub fn parse(s: &str) -> Result<u32, std::num::ParseIntError> { s.parse() }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_BUILDER_WITH_PREFIX",
        bad_files: &[
            (
                "src/lib.rs",
                "pub struct ClientBuilder { retries: u8 }\nimpl ClientBuilder { pub fn with_retries(mut self, n: u8) -> Self { self.retries = n; self } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "pub struct ClientBuilder { retries: u8 }\nimpl ClientBuilder { pub fn retries(mut self, n: u8) -> Self { self.retries = n; self } }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_CATCH_UNWIND_IN_LIB",
        bad_files: &[
            (
                "src/lib.rs",
                "pub fn run() -> bool { std::panic::catch_unwind(|| 1).is_ok() }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            ("src/lib.rs", "pub fn run() -> u32 { 1 }\n"),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_SILENT_RESULT_OK",
        bad_files: &[(
            "src/main.rs",
            "fn cleanup(p: &std::path::Path) { std::fs::remove_file(p).ok(); }\n",
        )],
        good_files: &[(
            "src/main.rs",
            "fn cleanup(p: &std::path::Path) -> std::io::Result<()> { std::fs::remove_file(p) }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_DERIVABLE_STRUCT_BOUNDS",
        bad_files: &[(
            "src/lib.rs",
            "#[derive(Debug)]\npub struct Holder<T: Clone>(pub T);\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "#[derive(Debug)]\npub struct Holder<T>(pub T);\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_CUSTOM_ORD_DERIVED_EQ",
        bad_files: &[(
            "src/lib.rs",
            "#[derive(Debug, PartialEq, Eq)]\npub struct Key(u32);\nimpl Ord for Key { fn cmp(&self, other: &Self) -> std::cmp::Ordering { self.0.cmp(&other.0) } }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]\npub struct Key(u32);\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_ERROR_ENUM_NO_ERROR_IMPL",
        bad_files: &[
            (
                "src/lib.rs",
                "#[derive(Debug)]\npub enum ConfigError { Missing }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "#[derive(Debug, thiserror::Error)]\npub enum ConfigError { #[error(\"missing\")] Missing }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_DOC_EXAMPLE_UNWRAP",
        bad_files: &[
            (
                "src/lib.rs",
                "/// Parse example.\n/// ```\n/// let _n: u32 = \"7\".parse().unwrap();\n/// ```\npub fn demo() -> u32 { 7 }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
        good_files: &[
            (
                "src/lib.rs",
                "/// Parse example.\n/// ```\n/// # fn main() -> Result<(), std::num::ParseIntError> {\n/// let _n: u32 = \"7\".parse()?;\n/// # Ok(()) }\n/// ```\npub fn demo() -> u32 { 7 }\n",
            ),
            ("Cargo.toml", "[package]\nname = \"mylib\"\n"),
        ],
    },
    RuleProbe {
        rule_id: "RUST_DROP_BLOCKING",
        bad_files: &[(
            "src/lib.rs",
            "#[derive(Debug)]\npub struct Guard;\nimpl Drop for Guard { fn drop(&mut self) { std::thread::sleep(std::time::Duration::from_millis(1)); } }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "#[derive(Debug)]\npub struct Guard;\nimpl Drop for Guard { fn drop(&mut self) {} }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_SENSITIVE_FIELD_DEBUG",
        bad_files: &[(
            "src/lib.rs",
            "#[derive(Debug)]\npub struct Credentials { pub api_key: String }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "pub struct Credentials { pub api_key: String }\nimpl std::fmt::Debug for Credentials { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct(\"Credentials\").field(\"api_key\", &\"[REDACTED]\").finish() } }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_ENV_MUTATION_IN_PROD",
        bad_files: &[(
            "src/lib.rs",
            "pub fn configure() { std::env::set_var(\"APP_MODE\", \"prod\"); }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "pub fn configure() -> std::process::Command { let mut cmd = std::process::Command::new(\"tool\"); cmd.env(\"APP_MODE\", \"prod\"); cmd }\n",
        )],
    },
    RuleProbe {
        rule_id: "RUST_MISMATCHED_SMART_PTR",
        bad_files: &[(
            "src/lib.rs",
            "use std::cell::RefCell;\nuse std::sync::Arc;\n#[derive(Debug)]\npub struct Shared { pub data: Arc<RefCell<Vec<u32>>> }\n",
        )],
        good_files: &[(
            "src/lib.rs",
            "use std::sync::{Arc, Mutex};\n#[derive(Debug)]\npub struct Shared { pub data: Arc<Mutex<Vec<u32>>> }\n",
        )],
    },
];
