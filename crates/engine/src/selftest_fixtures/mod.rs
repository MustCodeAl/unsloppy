//! Built-in core planted broken+clean fixture catalog for `deslop selftest`.

use std::collections::BTreeMap;

use unsloppy_report::diff::diff_receipts;
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Lang, Status, TestCounts, VerificationReceipt,
};

use serde::Serialize;

/// Outcome for a single planted broken+clean verification probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SelftestOutcome {
    /// Broken variant was caught by its exact expected check AND clean variant passed.
    #[serde(rename = "caught")]
    Caught,
    /// Broken variant failed to trigger the expected check.
    #[serde(rename = "missed")]
    Missed,
    /// Broken variant was caught, but the clean counterpart falsely triggered the check.
    #[serde(rename = "false-positive")]
    FalsePositive,
}

impl SelftestOutcome {
    /// Stable lowercase label for JSON and human output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Caught => "caught",
            Self::Missed => "missed",
            Self::FalsePositive => "false-positive",
        }
    }
}

/// Single row in an `unsloppy selftest` report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SelftestRow {
    /// Stable test identifier.
    pub id: &'static str,
    /// Target language or subsystem.
    pub lang: &'static str,
    /// Expected rule ID or check name that must reject the broken fixture.
    pub expected_check: &'static str,
    /// Probe outcome.
    pub outcome: SelftestOutcome,
    /// Concise explanation of what happened.
    pub detail: String,
}

pub(crate) struct PlantedFixture {
    pub(crate) id: &'static str,
    pub(crate) lang: Lang,
    pub(crate) expected_rule: &'static str,
    pub(crate) bad_files: &'static [(&'static str, &'static str)],
    pub(crate) good_files: &'static [(&'static str, &'static str)],
}

const DEMO_CARGO: &str = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lints.clippy]\nunwrap_used = \"warn\"\n";

pub(crate) const PLANTED_FIXTURES: &[PlantedFixture] = &[
    PlantedFixture {
        id: "core-hardcoded-secret",
        lang: Lang::Agnostic,
        expected_rule: "CORE_HARDCODED_SECRET",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/config.rs", "__DYNAMIC_SECRET__"),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/config.rs",
                "fn token() -> Option<String> { std::env::var(\"API_TOKEN\").ok() }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-large-file",
        lang: Lang::Agnostic,
        expected_rule: "CORE_LARGE_FILE",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_prod_file_lines = 4\n"),
            (
                "src/lib.rs",
                "pub fn f1() {}\npub fn f2() {}\npub fn f3() {}\npub fn f4() {}\npub fn f5() {}\npub fn f6() {}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_prod_file_lines = 4\n"),
            ("src/lib.rs", "pub fn f1() {}\npub fn f2() {}\n"),
        ],
    },
    PlantedFixture {
        id: "core-function-too-long",
        lang: Lang::Agnostic,
        expected_rule: "CORE_FUNCTION_TOO_LONG",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_fn_lines = 3\n"),
            (
                "src/lib.rs",
                "pub fn verbose() {\n    let a = 1;\n    let b = 2;\n    let c = a + b;\n    let _ = c;\n}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_fn_lines = 3\n"),
            ("src/lib.rs", "pub fn concise() -> u32 {\n    42\n}\n"),
        ],
    },
    PlantedFixture {
        id: "core-wide-directory",
        lang: Lang::Agnostic,
        expected_rule: "CORE_WIDE_DIRECTORY",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_dir_files = 2\n"),
            ("src/lib.rs", "pub mod a; pub mod b;\n"),
            ("src/a.rs", "pub fn a() {}\n"),
            ("src/b.rs", "pub fn b() {}\n"),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("unsloppy.toml", "max_dir_files = 2\n"),
            ("src/lib.rs", "pub mod a;\n"),
            ("src/a.rs", "pub fn a() {}\n"),
        ],
    },
    PlantedFixture {
        id: "core-trivial-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_TRIVIAL_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/main.rs",
                "// unsloppy:allow RUST_PROD_UNWRAP reason=\"fix\"\nfn main() {}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/main.rs",
                "// unsloppy:allow RUST_CLONE_DENSITY reason=\"Immutable config strings shared across CLI help builders\"\nfn main() {}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-non-atomic-secret-write",
        lang: Lang::Agnostic,
        expected_rule: "CORE_NON_ATOMIC_SECRET_WRITE",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "__DYNAMIC_SECRET_WRITE__"),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn save() { let _ = std::fs::write(\"notes.txt\", b\"x\"); }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-cryptic-error-copy",
        lang: Lang::Agnostic,
        expected_rule: "CORE_CRYPTIC_ERROR_COPY",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn load() -> Result<(), String> { Err(\"error\".into()) }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "pub fn load() -> Result<(), String> { Err(\"Failed reading config file '/etc/app.toml': permission denied.\".into()) }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-boundary-dag",
        lang: Lang::Agnostic,
        expected_rule: "CORE_BOUNDARY_DAG",
        bad_files: &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
            ),
            ("unsloppy.toml", "layer_order = [\"core\", \"pack\"]\n"),
            (
                "crates/core-a/Cargo.toml",
                "[package]\nname = \"core-a\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\npack-b = { path = \"../pack-b\" }\n",
            ),
            ("crates/core-a/src/lib.rs", "pub fn a() -> i32 { 1 }\n"),
            (
                "crates/pack-b/Cargo.toml",
                "[package]\nname = \"pack-b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            ("crates/pack-b/src/lib.rs", "pub fn b() -> i32 { 2 }\n"),
        ],
        good_files: &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"3\"\n",
            ),
            ("unsloppy.toml", "layer_order = [\"core\", \"pack\"]\n"),
            (
                "crates/core-a/Cargo.toml",
                "[package]\nname = \"core-a\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            ),
            ("crates/core-a/src/lib.rs", "pub fn a() -> i32 { 1 }\n"),
            (
                "crates/pack-b/Cargo.toml",
                "[package]\nname = \"pack-b\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ncore-a = { path = \"../core-a\" }\n",
            ),
            ("crates/pack-b/src/lib.rs", "pub fn b() -> i32 { 2 }\n"),
        ],
    },
    PlantedFixture {
        id: "core-expired-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_EXPIRED_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".unsloppy/waivers.json",
                "{\n  \"schema_version\": 1,\n  \"waivers\": [\n    {\n      \"rule\": \"RUST_PROD_UNWRAP\",\n      \"reason\": \"Temporary CLI arg migration exception waiting removal\",\n      \"file\": \"src/lib.rs\",\n      \"added_at\": \"2020-01-01T00:00:00Z\",\n      \"expires_on\": \"2020-01-02\"\n    }\n  ]\n}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".unsloppy/waivers.json",
                "{\"schema_version\": 1, \"waivers\": []}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-stale-waiver",
        lang: Lang::Agnostic,
        expected_rule: "CORE_STALE_WAIVER",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".unsloppy/waivers.json",
                "{\n  \"schema_version\": 1,\n  \"waivers\": [\n    {\n      \"rule\": \"RUST_PROD_UNWRAP\",\n      \"reason\": \"Legacy parser migration completed and unwrap removed\",\n      \"file\": \"src/lib.rs\",\n      \"added_at\": \"2026-01-01T00:00:00Z\",\n      \"expires_on\": null\n    }\n  ]\n}\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/lib.rs", "pub fn ok() -> i32 { 1 }\n"),
            (
                ".unsloppy/waivers.json",
                "{\"schema_version\": 1, \"waivers\": []}\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-gha-template-injection",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_TEMPLATE_INJECTION",
        bad_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo \"${{ github.event.pull_request.title }}\"\n",
        )],
        good_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\njobs:\n  lint:\n    runs-on: ubuntu-latest\n    steps:\n      - env:\n          PR_TITLE: ${{ github.event.pull_request.title }}\n        run: printf '%s\\n' \"$PR_TITLE\"\n",
        )],
    },
    PlantedFixture {
        id: "core-gha-unsafe-trigger-or-perms",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_UNSAFE_TRIGGER_OR_PERMS",
        bad_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\npermissions: write-all\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n",
        )],
        good_files: &[(
            ".github/workflows/ci.yml",
            "on: pull_request\npermissions:\n  contents: read\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n",
        )],
    },
    PlantedFixture {
        id: "core-gha-tar-macos-metadata",
        lang: Lang::Agnostic,
        expected_rule: "CORE_GHA_TAR_MACOS_METADATA",
        bad_files: &[(
            ".github/workflows/release.yml",
            "on: push\njobs:\n  pkg:\n    runs-on: macos-latest\n    steps:\n      - run: cd dist && tar czf app.tar.gz app\n",
        )],
        good_files: &[(
            ".github/workflows/release.yml",
            "on: push\njobs:\n  pkg:\n    runs-on: macos-latest\n    steps:\n      - run: cd dist && COPYFILE_DISABLE=1 tar czf app.tar.gz app\n",
        )],
    },
    PlantedFixture {
        id: "core-hardcoded-local-path",
        lang: Lang::Agnostic,
        expected_rule: "CORE_HARDCODED_LOCAL_PATH",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/config.rs",
                "pub const CACHE_DIR: &str = \"/Users/jdoe/Documents/cache\";\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/config.rs",
                "pub fn cache_dir() -> Option<String> { std::env::var(\"HOME\").ok() }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-12f-hardcoded-backing-url",
        lang: Lang::Agnostic,
        expected_rule: "CORE_12F_HARDCODED_BACKING_URL",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/db.rs",
                "pub const DB: &str = \"postgres://app:secret@db.prod.internal:5432/main\";\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/db.rs",
                "pub fn db_url() -> Option<String> { std::env::var(\"DATABASE_URL\").ok() }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-12f-committed-dotenv",
        lang: Lang::Agnostic,
        expected_rule: "CORE_12F_COMMITTED_DOTENV",
        bad_files: &[(
            ".env.production",
            "DATABASE_URL=postgres://prod-user:pass123@db.internal/app\n",
        )],
        good_files: &[(".env.example", "DATABASE_URL=\n")],
    },
    PlantedFixture {
        id: "core-12f-hardcoded-server-bind",
        lang: Lang::Agnostic,
        expected_rule: "CORE_12F_HARDCODED_SERVER_BIND",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/server.rs",
                "pub fn start() { let _ = std::net::TcpListener::bind(\"0.0.0.0:8080\"); }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/server.rs",
                "pub fn start() { let port = std::env::var(\"PORT\").unwrap_or_else(|_| \"8080\".into()); let _ = std::net::TcpListener::bind(format!(\"0.0.0.0:{port}\")); }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "core-12f-daemonize-or-pidfile",
        lang: Lang::Agnostic,
        expected_rule: "CORE_12F_DAEMONIZE_OR_PIDFILE",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/daemon.rs",
                "pub fn run() { let _ = std::fs::write(\"/var/run/app.pid\", \"123\"); }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/daemon.rs", "pub fn run() {}\n"),
        ],
    },
    PlantedFixture {
        id: "core-12f-logfile-routing",
        lang: Lang::Agnostic,
        expected_rule: "CORE_12F_LOGFILE_ROUTING",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/logging.rs",
                "pub fn init() { let _ = tracing_appender::rolling::daily(\"/var/log\", \"app.log\"); }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            ("src/logging.rs", "pub fn init() {}\n"),
        ],
    },
    PlantedFixture {
        id: "core-comment-slop",
        lang: Lang::Agnostic,
        expected_rule: "CORE_COMMENT_SLOP",
        bad_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "// ================================\n// Main logic\npub fn run() -> i32 { 1 }\n",
            ),
        ],
        good_files: &[
            ("Cargo.toml", DEMO_CARGO),
            (
                "src/lib.rs",
                "// Retries only on transient 5xx responses.\npub fn run() -> i32 { 1 }\n",
            ),
        ],
    },
    PlantedFixture {
        id: "ui-wcag-low-contrast",
        lang: Lang::Agnostic,
        expected_rule: "UI_WCAG_LOW_CONTRAST",
        bad_files: &[(
            "styles.css",
            ".muted { color: #999999; background-color: #ffffff; }\n",
        )],
        good_files: &[(
            "styles.css",
            ".muted { color: #333333; background-color: #ffffff; }\n",
        )],
    },
    PlantedFixture {
        id: "ui-outline-none-no-focus",
        lang: Lang::Agnostic,
        expected_rule: "UI_OUTLINE_NONE_NO_FOCUS",
        bad_files: &[("styles.css", "button:focus { outline: none; }\n")],
        good_files: &[(
            "styles.css",
            "button:focus { outline: none; }\nbutton:focus-visible { outline: 2px solid #111111; }\n",
        )],
    },
    PlantedFixture {
        id: "ui-div-span-onclick",
        lang: Lang::Agnostic,
        expected_rule: "UI_DIV_SPAN_ONCLICK",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><div onclick=\"save()\">Save</div></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><button type=\"button\" onclick=\"save()\">Save</button></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-unlabeled-icon-button",
        lang: Lang::Agnostic,
        expected_rule: "UI_UNLABELED_ICON_BUTTON",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><button type=\"button\"><svg viewBox=\"0 0 16 16\"></svg></button></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><button type=\"button\" aria-label=\"Close\"><svg aria-hidden=\"true\" viewBox=\"0 0 16 16\"></svg></button></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-html-no-lang",
        lang: Lang::Agnostic,
        expected_rule: "UI_HTML_NO_LANG",
        bad_files: &[(
            "index.html",
            "<!doctype html><html><body><h1>App</h1></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h1>App</h1></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-missing-reduced-motion",
        lang: Lang::Agnostic,
        expected_rule: "UI_MISSING_REDUCED_MOTION",
        bad_files: &[(
            "styles.css",
            "@keyframes pulse { from { opacity: 0.4; } to { opacity: 1; } }\n.badge { animation: pulse 1s infinite; }\n",
        )],
        good_files: &[(
            "styles.css",
            "@keyframes pulse { from { opacity: 0.4; } to { opacity: 1; } }\n.badge { animation: pulse 1s infinite; }\n@media (prefers-reduced-motion: reduce) { .badge { animation: none; } }\n",
        )],
    },
    PlantedFixture {
        id: "ui-excessive-glassmorphism",
        lang: Lang::Agnostic,
        expected_rule: "UI_EXCESSIVE_GLASSMORPHISM",
        bad_files: &[(
            "styles.css",
            ".nav { backdrop-filter: blur(12px); }\n.card { backdrop-filter: blur(8px); }\n.modal { backdrop-filter: blur(16px); }\n",
        )],
        good_files: &[("styles.css", ".modal { backdrop-filter: blur(12px); }\n")],
    },
    PlantedFixture {
        id: "ui-default-ai-gradient",
        lang: Lang::Agnostic,
        expected_rule: "UI_DEFAULT_AI_GRADIENT",
        bad_files: &[(
            "styles.css",
            ".hero { background: linear-gradient(135deg, #3b82f6, #a855f7); }\n",
        )],
        good_files: &[(
            "styles.css",
            ".hero { background: #18181b; color: #fafafa; }\n",
        )],
    },
    PlantedFixture {
        id: "ui-full-viewport-100vh",
        lang: Lang::Agnostic,
        expected_rule: "UI_FULL_VIEWPORT_100VH",
        bad_files: &[("styles.css", ".hero { min-height: 100vh; }\n")],
        good_files: &[("styles.css", ".hero { min-height: 100dvh; }\n")],
    },
    PlantedFixture {
        id: "ui-copy-ai-cliches",
        lang: Lang::Agnostic,
        expected_rule: "UI_COPY_AI_CLICHES",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h1>Unlock the power of seamless experience</h1></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h1>Run static checks before every commit</h1></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-decorative-emoji",
        lang: Lang::Agnostic,
        expected_rule: "UI_DECORATIVE_EMOJI",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h2>🚀 Launch fast</h2></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h2>Launch fast</h2></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-missing-img-alt",
        lang: Lang::Agnostic,
        expected_rule: "UI_MISSING_IMG_ALT",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><img src=\"hero.png\"></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><img src=\"hero.png\" alt=\"Product diagram\"></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-unlabeled-form-control",
        lang: Lang::Agnostic,
        expected_rule: "UI_UNLABELED_FORM_CONTROL",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><input type=\"email\" placeholder=\"Email\"></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><label for=\"email\">Email</label><input id=\"email\" type=\"email\"></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-skipped-heading-level",
        lang: Lang::Agnostic,
        expected_rule: "UI_SKIPPED_HEADING_LEVEL",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h1>Title</h1><h3>Section</h3></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><h1>Title</h1><h2>Section</h2></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-positive-tabindex",
        lang: Lang::Agnostic,
        expected_rule: "UI_POSITIVE_TABINDEX",
        bad_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><button type=\"button\" tabindex=\"3\">Next</button></body></html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html><html lang=\"en\"><body><button type=\"button\" tabindex=\"0\">Next</button></body></html>\n",
        )],
    },
    PlantedFixture {
        id: "ui-transition-all",
        lang: Lang::Agnostic,
        expected_rule: "UI_TRANSITION_ALL",
        bad_files: &[("styles.css", ".btn { transition: all 150ms ease; }\n")],
        good_files: &[(
            "styles.css",
            ".btn { transition: transform 150ms ease, opacity 150ms ease; }\n",
        )],
    },
    PlantedFixture {
        id: "ui-a11y-static",
        lang: Lang::Agnostic,
        expected_rule: "UI_A11Y_STATIC",
        bad_files: &[
            (
                "theme.css",
                ".low { color: #999999; background-color: #ffffff; }\n",
            ),
            (
                "index.html",
                "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>Demo</title>\n  <link rel=\"stylesheet\" href=\"theme.css\">\n</head>\n<body>\n  <header><nav aria-label=\"Main\"><a href=\"#content\" aria-current=\"page\">Home</a></nav></header>\n  <main id=\"content\">\n    <h1>Demo</h1>\n    <p class=\"low\">Hard to read</p>\n  </main>\n  <footer><p>Footer</p></footer>\n</body>\n</html>\n",
            ),
        ],
        good_files: &[
            (
                "theme.css",
                ".good { color: #111111; background-color: #ffffff; }\n",
            ),
            (
                "index.html",
                "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>Demo</title>\n  <link rel=\"stylesheet\" href=\"theme.css\">\n</head>\n<body>\n  <header><nav aria-label=\"Main\"><a href=\"#content\" aria-current=\"page\">Home</a></nav></header>\n  <main id=\"content\">\n    <h1>Demo</h1>\n    <p class=\"good\">Readable text</p>\n  </main>\n  <footer><p>Footer</p></footer>\n</body>\n</html>\n",
            ),
        ],
    },
    PlantedFixture {
        id: "ui-html-conform",
        lang: Lang::Agnostic,
        expected_rule: "UI_HTML_CONFORM",
        bad_files: &[(
            "index.html",
            "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>CSP Test</title>\n  <meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'self'\">\n</head>\n<body>\n  <main>\n    <h1>Demo</h1>\n    <script>alert(1)</script>\n  </main>\n</body>\n</html>\n",
        )],
        good_files: &[(
            "index.html",
            "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <title>Demo</title>\n</head>\n<body>\n  <main>\n    <h1>Demo</h1>\n    <p>Valid document.</p>\n  </main>\n</body>\n</html>\n",
        )],
    },
];

pub(crate) fn run_receipt_regression_probe() -> SelftestRow {
    let base = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    let tainted_head = sample_receipt(ReceiptTaintState::Tainted, 1, TestCounts::default());
    let regressed_diff = diff_receipts(&base, &tainted_head);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-taint-regression",
        &regressed_diff,
        &clean_diff,
        "Tainted/unsafe head rejected; identical clean head passed.",
        "diff_receipts failed to block tainted/unsafe regression.",
    )
}

pub(crate) fn run_test_shrink_probe() -> SelftestRow {
    let base = sample_receipt(
        ReceiptTaintState::Clean,
        0,
        TestCounts {
            passed: 20,
            ignored: 0,
        },
    );
    let shrunk = sample_receipt(
        ReceiptTaintState::Clean,
        0,
        TestCounts {
            passed: 15,
            ignored: 1,
        },
    );
    let regressed_diff = diff_receipts(&base, &shrunk);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-test-shrink-regression",
        &regressed_diff,
        &clean_diff,
        "Shrunk passing test count and added #[ignore] rejected; stable counts passed.",
        "diff_receipts failed to block deleted/ignored tests.",
    )
}

pub(crate) fn run_capability_creep_probe() -> SelftestRow {
    let base = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    let mut head = sample_receipt(ReceiptTaintState::Clean, 0, TestCounts::default());
    head.assumptions
        .capabilities
        .insert("network".to_string(), 1);
    let regressed_diff = diff_receipts(&base, &head);
    let clean_diff = diff_receipts(&base, &base);
    probe_diff_pair(
        "receipt-capability-creep-regression",
        &regressed_diff,
        &clean_diff,
        "Newly introduced runtime capability surface ('network') rejected; identical baseline passed.",
        "diff_receipts failed to block newly introduced runtime capabilities.",
    )
}

pub(crate) fn probe_diff_pair(
    id: &'static str,
    bad: &unsloppy_report::diff::ReceiptDiff,
    good: &unsloppy_report::diff::ReceiptDiff,
    ok_msg: &str,
    miss_msg: &str,
) -> SelftestRow {
    let (outcome, detail) = if !bad.regressed {
        (SelftestOutcome::Missed, miss_msg.to_string())
    } else if good.regressed {
        (
            SelftestOutcome::FalsePositive,
            "diff_receipts falsely flagged identical clean receipts.".to_string(),
        )
    } else {
        (SelftestOutcome::Caught, ok_msg.to_string())
    };
    SelftestRow {
        id,
        lang: "receipt",
        expected_check: "diff_receipts",
        outcome,
        detail,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReceiptTaintState {
    Clean,
    Tainted,
}

pub(crate) fn sample_receipt(
    state: ReceiptTaintState,
    unsafe_blocks: usize,
    tests: TestCounts,
) -> VerificationReceipt {
    let tainted = state == ReceiptTaintState::Tainted;
    VerificationReceipt {
        schema_version: 1,
        generated_at: "2026-12-10T00:00:00Z".to_string(),
        git_head: Some("0000000".to_string()),
        git_dirty: false,
        toolchain_versions: BTreeMap::new(),
        lockfile_hashes: BTreeMap::new(),
        status: Status::Pass,
        tainted,
        taint_reasons: if tainted {
            vec!["Optional check skipped".to_string()]
        } else {
            Vec::new()
        },
        verified_steps: vec!["static_audit".to_string()],
        failed_steps: Vec::new(),
        degraded_steps: Vec::new(),
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions {
            unsafe_blocks,
            ..CodeAssumptions::default()
        },
        audit: AuditSummary::default(),
        tests,
    }
}
