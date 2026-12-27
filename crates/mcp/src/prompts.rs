//! Guided MCP prompts routed declaratively via `rmcp` `#[prompt_router]` and `#[prompt]`.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{ContentBlock, GetPromptResult, PromptMessage, Role};
use rmcp::{ErrorData, prompt, prompt_router};
use unsloppy_harnesses::catalog::SKILLS;

use crate::UnsloppyMcpServer;
use crate::params::PromptTargetParams;

#[prompt_router(vis = "pub(crate)")]
impl UnsloppyMcpServer {
    /// Apply idiomatic Rust best practices (ownership, error design, zero borrow-checker clones, zero raw bools, `#[expect]`).
    #[prompt(
        name = "rust_best_practices",
        description = "Apply idiomatic Rust best practices (ownership, error design, zero borrow-checker clones, zero raw bools, #[expect])."
    )]
    async fn rust_best_practices(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "rust-metacognition",
            "Apply idiomatic Rust best practices (ownership, error design, zero borrow-checker clones, zero raw bools, #[expect]).",
            args.target.as_deref(),
        ))
    }

    /// Reason across Domain, Design, and Mechanics layers before editing Rust or adding `.clone()`.
    #[prompt(
        name = "rust_metacognition",
        description = "Reason across Domain, Design, and Mechanics layers before editing Rust or adding `.clone()`."
    )]
    async fn rust_metacognition(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "rust-metacognition",
            "Reason across Domain, Design, and Mechanics layers before editing Rust or adding `.clone()`.",
            args.target.as_deref(),
        ))
    }

    /// Audit Rust code by priority (Soundness, Errors, API, Idioms, Docs/Tests) with concrete rule citations.
    #[prompt(
        name = "rust_review",
        description = "Audit Rust code by priority (Soundness, Errors, API, Idioms, Docs/Tests) with concrete rule citations."
    )]
    async fn rust_review(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "rust-review",
            "Audit Rust code by priority (Soundness, Errors, API, Idioms, Docs/Tests) with concrete rule citations.",
            args.target.as_deref(),
        ))
    }

    /// Migrate C/C++/Python/Go/JS/TS modules to idiomatic Rust with behavioral-parity tests and `PORTING.md`.
    #[prompt(
        name = "rust_port",
        description = "Migrate C/C++/Python/Go/JS/TS modules to idiomatic Rust with behavioral-parity tests and PORTING.md."
    )]
    async fn rust_port(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "rust-port",
            "Migrate C/C++/Python/Go/JS/TS modules to idiomatic Rust with behavioral-parity tests and PORTING.md.",
            args.target.as_deref(),
        ))
    }

    /// Identify dead code, redundant abstractions, and over-engineered knobs to delete before refactoring.
    #[prompt(
        name = "deletion_first_audit",
        description = "Identify dead code, redundant abstractions, and over-engineered knobs to delete before refactoring."
    )]
    async fn deletion_first_audit(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "deletion-first-audit",
            "Identify dead code, redundant abstractions, and over-engineered knobs to delete before refactoring.",
            args.target.as_deref(),
        ))
    }

    /// Review CLI help, diagnostics, and skills for first-read self-explanatory clarity.
    #[prompt(
        name = "copy_clarity_review",
        description = "Review CLI help, diagnostics, and skills for first-read self-explanatory clarity."
    )]
    async fn copy_clarity_review(
        &self,
        Parameters(args): Parameters<PromptTargetParams>,
    ) -> Result<GetPromptResult, ErrorData> {
        Ok(skill_prompt(
            "copy-clarity-review",
            "Review CLI help, diagnostics, and skills for first-read self-explanatory clarity.",
            args.target.as_deref(),
        ))
    }
}

fn skill_prompt(slug: &str, fallback_desc: &str, target: Option<&str>) -> GetPromptResult {
    let skill_md = SKILLS
        .iter()
        .find(|s| s.slug == slug)
        .map_or(fallback_desc, |s| s.markdown);
    let text = match target.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => format!("Target scope: `{t}`\n\n{skill_md}"),
        None => skill_md.to_string(),
    };
    let msg = PromptMessage::new(Role::User, ContentBlock::text(text));
    GetPromptResult::new(vec![msg]).with_description(fallback_desc)
}
