//! Fast file discovery, git awareness, and language-agnostic D0 static checks.

pub mod alloc_util;
pub mod dag;
pub mod dsm;
pub mod gha;
pub mod git_hunks;
pub mod git_snapshot;
pub mod rules;
pub mod twelve_factor;
pub mod ui_rules;
pub mod walker;
pub mod workspace_roots;

use unsloppy_schema::types::Lang;

/// Returns `true` for compiled/application source languages (`rust`, `go`, `typescript`).
#[must_use]
pub const fn is_compiled_app_lang(lang: Lang) -> bool {
    matches!(lang, Lang::Rust | Lang::Go | Lang::TypeScript)
}
