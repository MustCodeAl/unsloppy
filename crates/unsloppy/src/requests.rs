//! Request builders and outcome types for programmatic [`crate::Unsloppy`] runs.

use unsloppy_engine::pack::FailFastMode;
use unsloppy_engine::runner::{CheckReport, ScanScope};
use unsloppy_report::batch_script::{
    BatchScriptOptions, GeneratedBatchScript, generate_batch_script,
};
use unsloppy_report::organize::FindingFilter;
use unsloppy_report::render::render_check_with_options;
use unsloppy_report::render_opts::{RenderOptions, Verbosity};
use unsloppy_schema::types::{AuditSummary, Finding, Lang, OutputFormat, Phase, StrictMode};

/// Builder describing a static D0 check run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRequest {
    pub(crate) scope: ScanScope,
    pub(crate) strict: StrictMode,
    pub(crate) lang: Option<Lang>,
    pub(crate) filter: FindingFilter,
    pub(crate) render: RenderOptions,
    pub(crate) jobs: Option<usize>,
}

impl Default for CheckRequest {
    fn default() -> Self {
        Self {
            scope: ScanScope::FullRepo,
            strict: StrictMode::Standard,
            lang: None,
            filter: FindingFilter::default(),
            render: RenderOptions::default(),
            jobs: None,
        }
    }
}

impl CheckRequest {
    /// Creates a check request with default settings (full repository, standard strictness).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Scans the full repository with standard severity rules.
    #[must_use]
    pub fn full_repo() -> Self {
        Self::default()
    }

    /// Scans only changed/untracked files in git.
    #[must_use]
    pub fn changed() -> Self {
        Self {
            scope: ScanScope::ChangedOnly,
            ..Self::default()
        }
    }

    /// Treats warnings as failing alongside errors.
    #[must_use]
    pub fn strict(mut self) -> Self {
        self.strict = StrictMode::Strict;
        self
    }

    /// Restricts scanning to a single language pack.
    #[must_use]
    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = Some(lang);
        self
    }

    /// Applies structured finding filters.
    #[must_use]
    pub fn filter(mut self, filter: FindingFilter) -> Self {
        self.filter = filter;
        self
    }

    /// Configures rendering verbosity, grouping, and output shaping.
    #[must_use]
    pub fn render_options(mut self, render: RenderOptions) -> Self {
        self.render = render;
        self
    }

    /// Sets the maximum parallel worker count (`--jobs`).
    #[must_use]
    pub fn jobs(mut self, jobs: usize) -> Self {
        self.jobs = Some(jobs.max(1));
        self
    }
}

/// Result returned by [`crate::Unsloppy::check`].
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    /// Underlying structured report.
    pub report: CheckReport,
    strict: StrictMode,
    render: RenderOptions,
}

impl CheckOutcome {
    pub(crate) const fn new(
        report: CheckReport,
        strict: StrictMode,
        render: RenderOptions,
    ) -> Self {
        Self {
            report,
            strict,
            render,
        }
    }

    /// Returns the active findings produced by the check.
    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.report.findings
    }

    /// Returns the aggregate counters and health score for the check.
    #[must_use]
    pub fn summary(&self) -> &AuditSummary {
        &self.report.summary
    }

    /// Returns a shared reference to the underlying [`CheckReport`].
    #[must_use]
    pub fn report(&self) -> &CheckReport {
        &self.report
    }

    /// Consumes this outcome and returns the underlying [`CheckReport`].
    #[must_use]
    pub fn into_report(self) -> CheckReport {
        self.report
    }

    /// Returns `true` when the check passed under the requested strictness policy.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.report.summary.errors == 0
            && (self.strict == StrictMode::Standard || self.report.summary.warnings == 0)
    }

    /// Renders findings in the requested [`OutputFormat`].
    #[must_use]
    pub fn render(&self, format: OutputFormat) -> String {
        render_check_with_options(
            &self.report.findings,
            &self.report.summary,
            format,
            &self.render,
        )
    }

    /// Renders findings as human-readable terminal text.
    #[must_use]
    pub fn render_human(&self) -> String {
        self.render(OutputFormat::Human)
    }

    /// Renders findings in the dedicated zero-ANSI rule-deduplicated agent format (`--agent`).
    #[must_use]
    pub fn render_agent(&self) -> String {
        self.render(OutputFormat::Agent)
    }

    /// Renders findings with full deduplicated verbose diagnostics (`--verbose`).
    #[must_use]
    pub fn render_verbose(&self) -> String {
        let mut opts = self.render.clone();
        opts.verbosity = Verbosity::Verbose;
        render_check_with_options(
            &self.report.findings,
            &self.report.summary,
            OutputFormat::Human,
            &opts,
        )
    }

    /// Generates a runnable, wave-ordered, atomic batch-fix script or swarm prompt from these findings.
    #[must_use]
    pub fn generate_batch_script(&self, options: &BatchScriptOptions) -> GeneratedBatchScript {
        generate_batch_script(&self.report.findings, options)
    }
}

/// Builder describing a staged verification gate run (`pre-commit`, `post-build`, `pre-pr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRequest {
    pub(crate) phase: Phase,
    pub(crate) strict: StrictMode,
    pub(crate) fail_fast: FailFastMode,
    pub(crate) lang: Option<Lang>,
    pub(crate) skip: Vec<String>,
    pub(crate) only: Vec<String>,
    pub(crate) with_steps: Vec<String>,
    pub(crate) receipt_path: Option<String>,
    pub(crate) timeout_secs: Option<u64>,
    pub(crate) jobs: Option<usize>,
}

impl GateRequest {
    /// Builds a gate request for the specified [`Phase`].
    #[must_use]
    pub fn new(phase: Phase) -> Self {
        Self {
            phase,
            strict: StrictMode::Standard,
            fail_fast: FailFastMode::RunAll,
            lang: None,
            skip: Vec::new(),
            only: Vec::new(),
            with_steps: Vec::new(),
            receipt_path: None,
            timeout_secs: None,
            jobs: None,
        }
    }

    /// Fast static `pre-commit` gate.
    #[must_use]
    pub fn pre_commit() -> Self {
        Self::new(Phase::PreCommit)
    }

    /// Default `post-build` verification gate (`D0` + `D1`).
    #[must_use]
    pub fn post_build() -> Self {
        Self::new(Phase::PostBuild)
    }

    /// Full `pre-pr` verification gate (`D0` + `D1` + `D2`).
    #[must_use]
    pub fn pre_pr() -> Self {
        Self::new(Phase::PrePr)
    }

    /// Fails on warnings or degraded optional steps.
    #[must_use]
    pub fn strict(mut self) -> Self {
        self.strict = StrictMode::Strict;
        self
    }

    /// Stops running subsequent steps after the first failure.
    #[must_use]
    pub fn fail_fast(mut self) -> Self {
        self.fail_fast = FailFastMode::StopOnFailure;
        self
    }

    /// Restricts execution to one language pack.
    #[must_use]
    pub fn lang(mut self, lang: Lang) -> Self {
        self.lang = Some(lang);
        self
    }

    /// Writes the verification receipt JSON atomically to `path`.
    #[must_use]
    pub fn receipt(mut self, path: impl Into<String>) -> Self {
        self.receipt_path = Some(path.into());
        self
    }

    /// Enables extra deep Rust tools (e.g. `["audit", "geiger", "llvm-cov"]`).
    #[must_use]
    pub fn with_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.with_steps = tools.into_iter().map(Into::into).collect();
        self
    }

    /// Skips named steps (always taints the receipt).
    #[must_use]
    pub fn skip_steps<I, S>(mut self, steps: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.skip = steps.into_iter().map(Into::into).collect();
        self
    }

    /// Runs only named steps (always taints the receipt).
    #[must_use]
    pub fn only_steps<I, S>(mut self, steps: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.only = steps.into_iter().map(Into::into).collect();
        self
    }

    /// Overrides the per-step timeout in seconds.
    #[must_use]
    pub fn timeout_secs(mut self, secs: u64) -> Self {
        self.timeout_secs = Some(secs);
        self
    }

    /// Sets the maximum parallel worker count (`--jobs`).
    #[must_use]
    pub fn jobs(mut self, jobs: usize) -> Self {
        self.jobs = Some(jobs.max(1));
        self
    }
}
