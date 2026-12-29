//! Fast file discovery, git awareness, and language-agnostic D0 static checks.

pub mod alloc_util;
pub mod dag;
pub mod dsm;
pub mod gha;
pub mod git_hunks;
pub mod rules;
pub mod twelve_factor;
pub mod ui_rules;
pub mod walker;
pub mod workspace_roots;
