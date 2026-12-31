//! Native Twelve-Factor App (`https://12factor.net`) D0 static checks:
//! - Factor III & IV: `CORE_12F_HARDCODED_BACKING_URL`, `CORE_12F_COMMITTED_DOTENV`
//! - Factor VII: `CORE_12F_HARDCODED_SERVER_BIND`
//! - Factor VIII: `CORE_12F_DAEMONIZE_OR_PIDFILE`
//! - Factor XI: `CORE_12F_LOGFILE_ROUTING`

use std::collections::BTreeSet;

use unsloppy_schema::types::{FileScope, Finding, Lang, Layer, Severity};

use crate::walker::ScannedFile;

const BACKING_SCHEMES: &[&str] = &[
    "postgres://",
    "postgresql://",
    "mysql://",
    "mongodb://",
    "mongodb+srv://",
    "redis://",
    "rediss://",
    "amqp://",
    "amqps://",
];

const DOTENV_SECRET_KEYS: &[&str] = &[
    "DATABASE_URL=",
    "REDIS_URL=",
    "AMQP_URL=",
    "SECRET_KEY=",
    "API_KEY=",
    "API_SECRET=",
    "JWT_SECRET=",
    "PRIVATE_KEY=",
    "AWS_SECRET_ACCESS_KEY=",
    "DB_PASSWORD=",
    "PASSWORD=",
    "TOKEN=",
];

const DOTENV_PLACEHOLDERS: &[&str] = &[
    "",
    "changeme",
    "change_me",
    "replace_me",
    "placeholder",
    "example",
    "your_key_here",
    "your-key-here",
    "xxx",
    "todo",
];

/// Runs Twelve-Factor App static checks across production source files and `.env` files.
pub(crate) fn scan_twelve_factor_file(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if file.scope == FileScope::Test
        || file.scope == FileScope::Bench
        || file.scope == FileScope::Example
    {
        return;
    }

    let name = file
        .rel_path
        .rsplit_once('/')
        .map_or(file.rel_path.as_str(), |(_, n)| n);

    if is_live_dotenv_filename(name) {
        if !disabled.contains("CORE_12F_COMMITTED_DOTENV") {
            scan_dotenv_file(file, content, findings);
        }
        return;
    }

    if file.is_manifest || !is_app_source_lang(file) {
        return;
    }

    let check_backing = !disabled.contains("CORE_12F_HARDCODED_BACKING_URL");
    let check_bind = !disabled.contains("CORE_12F_HARDCODED_SERVER_BIND");
    let check_daemon = !disabled.contains("CORE_12F_DAEMONIZE_OR_PIDFILE");
    let check_logfile = !disabled.contains("CORE_12F_LOGFILE_ROUTING");

    let file_reads_port_env = content.contains("PORT")
        && (content.contains("env::var")
            || content.contains("os.Getenv")
            || content.contains("process.env")
            || content.contains("os.environ"));

    let mut in_rust_test_mod = false;
    let mut brace_depth = 0isize;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        if file.lang == Lang::Rust {
            if trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with("#[cfg(all(test") {
                in_rust_test_mod = true;
                brace_depth = 0;
            }
            if in_rust_test_mod {
                let opens =
                    isize::try_from(trimmed.bytes().filter(|&b| b == b'{').count()).unwrap_or(0);
                let closes =
                    isize::try_from(trimmed.bytes().filter(|&b| b == b'}').count()).unwrap_or(0);
                brace_depth += opens - closes;
                if (brace_depth <= 0 && trimmed.contains('}'))
                    || (brace_depth == 0 && trimmed.ends_with(';'))
                {
                    in_rust_test_mod = false;
                }
                continue;
            }
        }

        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with("/*")
            || trimmed.starts_with('*')
        {
            continue;
        }

        if check_backing && has_hardcoded_backing_url(trimmed) {
            findings.push(twelve_factor_finding(
                TwelveFactorMeta {
                    rule_id: "CORE_12F_HARDCODED_BACKING_URL",
                    severity: Severity::Warning,
                    why: "Hardcoding database, Redis, or broker DSNs couples code to one deploy and risks leaking credentials.",
                    fix: "Read the attached resource URL from an environment variable (e.g. `DATABASE_URL` or `REDIS_URL`).",
                },
                file,
                line_no,
                "Hardcoded backing-service connection URL embedded in source code (Twelve-Factor III/IV)."
                    .to_string(),
                trimmed,
            ));
        }

        if check_bind && !file_reads_port_env && has_hardcoded_server_bind(trimmed) {
            findings.push(twelve_factor_finding(
                TwelveFactorMeta {
                    rule_id: "CORE_12F_HARDCODED_SERVER_BIND",
                    severity: Severity::Warning,
                    why: "Port-bound services need the execution environment to inject the listen port across deploys and containers.",
                    fix: "Read `PORT` from environment config (with a sensible local fallback) instead of hardcoding a fixed port.",
                },
                file,
                line_no,
                "Server binds a hardcoded literal port without reading `PORT` from the environment (Twelve-Factor VII)."
                    .to_string(),
                trimmed,
            ));
        }

        if check_daemon && !is_pattern_check_line(trimmed) && has_daemonize_or_pidfile(trimmed) {
            findings.push(twelve_factor_finding(
                TwelveFactorMeta {
                    rule_id: "CORE_12F_DAEMONIZE_OR_PIDFILE",
                    severity: Severity::Warning,
                    why: "Twelve-factor processes must run in the foreground and let the platform or init system (systemd/Docker/k8s) supervise restarts.",
                    fix: "Remove daemonization/PID-file management and run as a foreground process responding cleanly to `SIGTERM`.",
                },
                file,
                line_no,
                "Application process self-daemonizes or writes a `.pid` lockfile (Twelve-Factor VIII)."
                    .to_string(),
                trimmed,
            ));
        }

        if check_logfile && !is_pattern_check_line(trimmed) && has_logfile_routing(trimmed) {
            findings.push(twelve_factor_finding(
                TwelveFactorMeta {
                    rule_id: "CORE_12F_LOGFILE_ROUTING",
                    severity: Severity::Warning,
                    why: "Writing and rotating files on local disk breaks ephemeral containers and splits log routing from the execution environment.",
                    fix: "Emit unbuffered structured event logs to `stdout`/`stderr` and let the runtime collector route or archive them.",
                },
                file,
                line_no,
                "Application manages or rotates local log files directly instead of streaming to stdout/stderr (Twelve-Factor XI)."
                    .to_string(),
                trimmed,
            ));
        }
    }
}

fn is_app_source_lang(file: &ScannedFile) -> bool {
    if matches!(file.lang, Lang::Rust | Lang::Go | Lang::TypeScript) {
        return true;
    }
    let ext = file.rel_path.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(ext, "py" | "js" | "mjs" | "cjs")
}

fn is_live_dotenv_filename(name: &str) -> bool {
    if !(name == ".env" || name.starts_with(".env.")) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    !(lower.ends_with(".example")
        || lower.ends_with(".sample")
        || lower.ends_with(".template")
        || lower.ends_with(".dist")
        || lower.ends_with(".schema"))
}

fn scan_dotenv_file(file: &ScannedFile, content: &str, findings: &mut Vec<Finding>) {
    for (idx, raw) in content.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if let Some(key) = DOTENV_SECRET_KEYS.iter().find(|k| upper.starts_with(**k)) {
            let val = trimmed
                .split_once('=')
                .map_or("", |(_, v)| v.trim().trim_matches(['"', '\'']));
            let val_lower = val.to_ascii_lowercase();
            if !DOTENV_PLACEHOLDERS.contains(&val_lower.as_str())
                && !val.starts_with("${")
                && !val.starts_with('<')
            {
                findings.push(twelve_factor_finding(
                    TwelveFactorMeta {
                        rule_id: "CORE_12F_COMMITTED_DOTENV",
                        severity: Severity::Error,
                        why: "Checking real `.env` files into a repository violates strict config/code separation and leaks deploy credentials.",
                        fix: "Add `.env*` to `.gitignore`, commit only `.env.example` with empty placeholders, and inject real values via the environment.",
                    },
                    file,
                    idx + 1,
                    format!(
                        "Live `.env` file sets `{}` with a concrete value (Twelve-Factor III).",
                        key.trim_end_matches('=')
                    ),
                    "[redacted .env assignment]",
                ));
                break;
            }
        }
    }
}

fn has_hardcoded_backing_url(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    for scheme in BACKING_SCHEMES {
        let Some(pos) = lower.find(scheme) else {
            continue;
        };
        let rest = &line[pos + scheme.len()..];
        let body = rest
            .split(['"', '\'', '`', ' ', ')', ','])
            .next()
            .unwrap_or("");
        if body.is_empty() || body.starts_with('$') || body.starts_with('{') {
            continue;
        }
        // Flag credentialed DSNs (`user:pass@host`) or non-localhost backing hosts.
        if body.contains('@') {
            return true;
        }
        let host = body.split(['/', ':', '?']).next().unwrap_or("");
        let host_lower = host.to_ascii_lowercase();
        if !host.is_empty()
            && host.contains('.')
            && !matches!(
                host_lower.as_str(),
                "localhost" | "127.0.0.1" | "example.com" | "example.org"
            )
        {
            return true;
        }
    }
    false
}

fn has_hardcoded_server_bind(line: &str) -> bool {
    let patterns = [
        "TcpListener::bind(\"0.0.0.0:",
        "TcpListener::bind(\"[::]:",
        "http.ListenAndServe(\":",
        "http.ListenAndServe(\"0.0.0.0:",
        "app.listen(3000",
        "app.listen(8000",
        "app.listen(8080",
        "server.listen(3000",
        "server.listen(8000",
        "server.listen(8080",
    ];
    patterns.iter().any(|pat| line.contains(pat))
}

fn is_pattern_check_line(line: &str) -> bool {
    line.contains(".contains(\"")
        || line.contains(".starts_with(\"")
        || line.contains(".ends_with(\"")
}

fn has_daemonize_or_pidfile(line: &str) -> bool {
    line.contains("daemonize::Daemonize")
        || line.contains("Daemonize::new(")
        || line.contains("fork::daemon(")
        || line.contains("daemon::daemon(")
        || line.contains("/var/run/") && line.contains(".pid")
        || (line.contains(".pid\"")
            && (line.contains("fs::write(")
                || line.contains("WriteFile(")
                || line.contains("writeFileSync(")
                || line.contains("File::create(")))
}

fn has_logfile_routing(line: &str) -> bool {
    line.contains("tracing_appender::rolling::")
        || line.contains("lumberjack.Logger")
        || line.contains("winston.transports.File")
        || line.contains("RotatingFileHandler(")
        || line.contains("TimedRotatingFileHandler(")
        || (line.contains("/var/log/")
            && (line.contains("File::create")
                || line.contains("OpenOptions")
                || line.contains("os.OpenFile")
                || line.contains("createWriteStream")))
}

#[derive(Clone, Copy)]
struct TwelveFactorMeta {
    rule_id: &'static str,
    severity: Severity,
    why: &'static str,
    fix: &'static str,
}

fn twelve_factor_finding(
    meta: TwelveFactorMeta,
    file: &ScannedFile,
    line: usize,
    what: String,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: meta.rule_id.to_string(),
        lang: file.lang,
        layer: Layer::StaticD0,
        severity: meta.severity,
        file: file.rel_path.clone(),
        line: line.max(1),
        what,
        why: meta.why.to_string(),
        fix: meta.fix.to_string(),
        snippet: snippet.trim().chars().take(140).collect(),
    }
}
