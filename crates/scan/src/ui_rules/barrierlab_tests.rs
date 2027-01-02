use super::*;
use crate::walker::new_scanned_file;
use unsloppy_schema::types::FileScope;

#[test]
fn a11y_static_catches_css_cascade_low_contrast_alt_and_label_issues() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    fs::write(
        root.join("theme.css"),
        ".low { color: #999999; background-color: #ffffff; }\n",
    )
    .expect("write css");
    let html_path = root.join("index.html");
    let html = r#"<!doctype html>
<html lang="en">
<head>
  <title>Contrast Demo</title>
  <link rel="stylesheet" href="theme.css">
</head>
<body>
  <p class="low">Hard to read</p>
  <img src="hero.png">
  <input type="text" placeholder="Your name">
</body>
</html>
"#;
    fs::write(&html_path, html).expect("write html");
    let file = new_scanned_file(
        "index.html".to_string(),
        html_path,
        Lang::TypeScript,
        FileScope::Production,
    );
    let mut findings = Vec::new();
    let cov = scan_html_with_barrierlab(&file, html, &BTreeSet::new(), &mut findings);
    assert!(cov.ran);
    let ids: BTreeSet<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(
        ids.iter().any(|id| id.contains("CONTRAST")),
        "expected contrast finding with local stylesheet cascade, got {ids:?} ({findings:?})"
    );
    assert!(
        ids.iter().any(|id| id.contains("ALT")),
        "expected missing alt finding, got {ids:?}"
    );
    assert!(
        ids.iter()
            .any(|id| id.contains("LABEL") || id.contains("PLACEHOLDER")),
        "expected label/placeholder finding, got {ids:?}"
    );
}

#[test]
fn html_conform_catches_csp_and_structure_errors_with_exact_lines() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let html_path = tmp.path().join("page.html");
    let html = "<!doctype html>\n<html lang=\"en\">\n<head>\n  <title>CSP Test</title>\n  <meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'self'\">\n</head>\n<body>\n  <script>alert(1)</script>\n  <p><span>bad</div></p>\n</body>\n</html>\n";
    fs::write(&html_path, html).expect("write html");
    let file = new_scanned_file(
        "page.html".to_string(),
        html_path,
        Lang::Agnostic,
        FileScope::Production,
    );
    let mut findings = Vec::new();
    scan_html_with_barrierlab(&file, html, &BTreeSet::new(), &mut findings);
    assert!(!findings.is_empty());
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id.starts_with("UI_HTML_") && f.line > 1),
        "expected UI_HTML_* finding with exact line > 1, got {findings:?}"
    );
}

#[test]
fn rejects_stylesheet_path_traversal_outside_repo_root() {
    let parent = tempfile::tempdir().expect("parent");
    let repo = parent.path().join("repo");
    fs::create_dir_all(&repo).expect("mkdir repo");
    fs::write(
        parent.path().join("secret.css"),
        "body { color: #999; background: #fff; }\n",
    )
    .expect("write secret css");
    let html = "<!doctype html><html lang=\"en\"><head><title>T</title><link rel=\"stylesheet\" href=\"../secret.css\"></head><body><p>Hi</p></body></html>";
    let page = Page::parse(html);
    let file = new_scanned_file(
        "index.html".to_string(),
        repo.join("index.html"),
        Lang::Agnostic,
        FileScope::Production,
    );
    let sheets = load_local_stylesheets(&file, &page);
    assert_eq!(sheets.len(), 1);
    assert!(
        sheets[0]
            .failure
            .as_deref()
            .is_some_and(|msg| msg.contains("escapes repository root")),
        "expected traversal rejection, got {:?}",
        sheets[0]
    );
}

#[test]
fn lookup_barrierlab_rule_info_resolves_html_and_a11y_rules() {
    let html_rule = lookup_barrierlab_rule_info("UI_HTML_SCHEMA_HTML5").expect("schema rule");
    assert_eq!(html_rule.id, "UI_HTML_SCHEMA_HTML5");
    assert!(!html_rule.summary.is_empty());
    let a11y_rule = lookup_barrierlab_rule_info("UI_A11Y_IMAGES_ALT_MISSING").expect("a11y rule");
    assert_eq!(a11y_rule.id, "UI_A11Y_IMAGES_ALT_MISSING");
    assert!(lookup_barrierlab_rule_info("RUST_NO_UNWRAP").is_none());
}
