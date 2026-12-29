//! Native Rust soundness, error-handling, and public API idiom D0 rules.

use unsloppy_schema::types::{Lang, Layer, RuleSpec, Severity};

/// Compile-time concatenation helper shared by `RUST_RULES` and `RUST_PROBES`.
pub(super) const fn concat_arrays<T: Copy, const A: usize, const B: usize, const N: usize>(
    a: &[T; A],
    b: &[T; B],
) -> [T; N] {
    let mut out = [a[0]; N];
    let mut i = 0;
    while i < A {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < B {
        out[A + j] = b[j];
        j += 1;
    }
    out
}

/// The 18 native Rust idiom and BeautifulRust static D0 rules appended to `RUST_RULES`.
pub(super) const IDIOM_RULES: [RuleSpec; 18] = [
    RuleSpec {
        id: "RUST_STATIC_MUT",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Production code declares `static mut`, creating global unsynchronized mutable state.",
        why: "`static mut` invites data races and aliasing undefined behavior and is heavily restricted in Rust 2024.",
        fix: "Replace `static mut` with an immutable `static` holding an `Atomic*`, `OnceLock`/`LazyLock`, or `Mutex`/`RwLock`.",
    },
    RuleSpec {
        id: "RUST_PUBLIC_GET_PREFIX",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library getter method uses a Java/Python-style `get_` prefix (`pub fn get_<field>(&self)`).",
        why: "Rust API Guidelines (C-GETTER) name field accessors after the field (`name(&self)`) rather than `get_name(&self)`.",
        fix: "Drop the `get_` prefix (e.g. rename `get_timeout(&self)` to `timeout(&self)`) unless wrapping `get_ref`/`get_mut`.",
    },
    RuleSpec {
        id: "RUST_PUBLIC_WEAK_ERROR",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library API returns `anyhow::Result`, `Result<_, anyhow::Error>`, or `Result<_, ()>`.",
        why: "Library callers cannot match on opaque `anyhow::Error` or unit `()` errors to recover or surface diagnostics.",
        fix: "Return a concrete domain error enum implementing `Display` + `std::error::Error` (or `Option<T>` when failure has no details).",
    },
    RuleSpec {
        id: "RUST_RC_IN_PUBLIC_API",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library function exposes `Rc<T>` or `RefCell<T>` in its signature.",
        why: "`Rc` and `RefCell` are `!Send` and `!Sync`, preventing callers from using your library across threads or async tasks.",
        fix: "Accept `&T`/`&mut T`/owned `T` or use thread-safe `Arc`/`Mutex` internally instead of leaking `Rc`/`RefCell` publicly.",
    },
    RuleSpec {
        id: "RUST_BOX_DYN_ANY",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public function signature exposes `dyn Any`, erasing static types across the API boundary.",
        why: "Passing `Box<dyn Any>` or `&dyn Any` replaces compile-time exhaustiveness with runtime downcast failures (common in dynamic-language ports).",
        fix: "Replace `dyn Any` with a typed `enum`, generic `<T: Trait>`, or domain-specific trait object.",
    },
    RuleSpec {
        id: "RUST_PROCESS_EXIT_IN_LIB",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Library crate calls `std::process::exit` / `process::exit` directly.",
        why: "Calling `process::exit` from library code skips all `Drop` destructors, flushes nothing, and prevents callers from handling errors.",
        fix: "Return a typed `Result::Err` to the binary entrypoint and exit only from `main`.",
    },
    RuleSpec {
        id: "RUST_PUBLIC_STRING_ERROR",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public library function returns `Result<_, String>` instead of a concrete typed error.",
        why: "String errors prevent callers from matching on failure kinds, lose `Error::source()` chains, and couple logic to prose wording (R14).",
        fix: "Return a domain error enum implementing `Display` + `std::error::Error` (e.g. via `thiserror`).",
    },
    RuleSpec {
        id: "RUST_BUILDER_WITH_PREFIX",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public method on a `*Builder` type uses a `with_` prefix instead of field-named setters.",
        why: "Separate builder types follow Rust API Guidelines (R5) by naming setters directly after fields (`.timeout(d)` rather than `.with_timeout(d)`).",
        fix: "Drop the `with_` prefix on builder setters (reserve `with_*` for inherent constructors on the built type itself).",
    },
    RuleSpec {
        id: "RUST_CATCH_UNWIND_IN_LIB",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Production library code invokes `catch_unwind` for error handling or control flow.",
        why: "Panics signal bugs, not recoverable exceptions — `catch_unwind` is a no-op under `panic = \"abort\"` and can leave shared state inconsistent (R14).",
        fix: "Propagate recoverable failures via `Result` and reserve `catch_unwind` strictly for FFI boundaries.",
    },
    RuleSpec {
        id: "RUST_SILENT_RESULT_OK",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Standalone statement calls `.ok();` and silently discards the resulting `Option` and error.",
        why: "Discarding `Result` via `.ok();` hides I/O, state, or cleanup failures without logging or documenting intent (R15).",
        fix: "Propagate with `?`, handle `Err(err)` explicitly, or log the failure instead of calling `.ok();`.",
    },
    RuleSpec {
        id: "RUST_DERIVABLE_STRUCT_BOUNDS",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Generic `struct` or `enum` places derivable trait bounds (`Clone`, `Debug`, `Default`, `Eq`, etc.) on the type definition.",
        why: "Putting derivable bounds on type definitions forces every caller and container to satisfy bounds even when only specific methods need them (BeautifulRust).",
        fix: "Remove derivable bounds from the `struct`/`enum` declaration and place them only on the `impl` blocks that require them.",
    },
    RuleSpec {
        id: "RUST_CUSTOM_ORD_DERIVED_EQ",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Type derives `PartialEq` or `Hash` while hand-writing `impl Ord` or `impl PartialOrd`.",
        why: "A derived `PartialEq`/`Hash` next to a custom `Ord` violates Rust's ordering/equality contract and silently corrupts `BTreeMap`, `HashMap`, `sort`, and `dedup` (BeautifulRust).",
        fix: "Hand-write `PartialEq`, `PartialOrd`, `Ord`, and `Hash` together so they compare and ignore the exact same fields, or derive all of them.",
    },
    RuleSpec {
        id: "RUST_ERROR_ENUM_NO_ERROR_IMPL",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Public `*Error` enum in a library lacks `#[derive(thiserror::Error)]` and manual `Error`/`Display` impls.",
        why: "Error enums without `Display` and `std::error::Error` cannot interoperate with `?`, `Box<dyn Error>`, or structured error chains (BeautifulRust).",
        fix: "Derive `thiserror::Error` (with `#[error(...)]`) or implement both `fmt::Display` and `std::error::Error`.",
    },
    RuleSpec {
        id: "RUST_DOC_EXAMPLE_UNWRAP",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Rustdoc fenced code example calls `.unwrap()` instead of propagating with `?`.",
        why: "Users copy-paste doc examples straight into production code; teaching `.unwrap()` spreads avoidable panics (BeautifulRust).",
        fix: "Replace `.unwrap()` with `?` inside the doc example (using a hidden `# fn main() -> Result<(), Box<dyn std::error::Error>> {` wrapper if needed).",
    },
    RuleSpec {
        id: "RUST_DROP_BLOCKING",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "`impl Drop` performs blocking I/O, `thread::sleep`, or `block_on`.",
        why: "Blocking inside `Drop` stalls async executors, causes deadlocks during unwinding, and hides cleanup failures (BeautifulRust).",
        fix: "Move blocking teardown into an explicit fallible `close()` / `shutdown()` method and keep `Drop` fast and non-blocking.",
    },
    RuleSpec {
        id: "RUST_SENSITIVE_FIELD_DEBUG",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Struct deriving `Debug` contains a sensitive credential field (`password`, `secret`, `api_key`, `*_token`, `*_key`).",
        why: "Derived `Debug` prints every field verbatim into logs, panic messages, and traces, leaking credentials (BeautifulRust / C-DEBUG).",
        fix: "Implement a custom `fmt::Debug` that prints `\"[REDACTED]\"` for sensitive fields or wrap them in `secrecy::SecretString`.",
    },
    RuleSpec {
        id: "RUST_ENV_MUTATION_IN_PROD",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Production code mutates process-global environment variables via `std::env::set_var` or `remove_var`.",
        why: "Mutating process environment variables while another thread calls `getenv` causes POSIX data races and undefined behavior (marked `unsafe` in Rust 2024).",
        fix: "Pass configuration explicitly via parameters/structs, or set child process variables with `Command::env(k, v)`.",
    },
    RuleSpec {
        id: "RUST_MISMATCHED_SMART_PTR",
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        default_severity: Severity::Warning,
        summary: "Combines incompatible thread-safety smart pointers (`Arc<RefCell<T>>`, `Arc<Cell<T>>`, `Rc<Mutex<T>>`, or `Rc<RwLock<T>>`).",
        why: "`Arc<RefCell<T>>` pays atomic refcounting overhead while remaining `!Send`/`!Sync`, and `Rc<Mutex<T>>` pays OS lock overhead on a single-threaded handle (BeautifulRust).",
        fix: "Pair thread-safe primitives (`Arc<Mutex<T>>`/`Arc<RwLock<T>>`) or single-thread primitives (`Rc<RefCell<T>>`/`Rc<Cell<T>>`).",
    },
];
