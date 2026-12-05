use std::path::PathBuf;
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("debug")
        .join("domdistill")
}

fn sample() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join("page.html")
}

fn run(args: &[&str]) -> (String, String, bool) {
    let out = Command::new(bin())
        .args(args)
        .output()
        .expect("run domdistill");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn distill_sample_page_produces_tree_and_markdown() {
    let (stdout, _, ok) = run(&["distill", sample().to_str().unwrap(), "--format", "both"]);
    assert!(ok, "distill failed");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(
        v["tree"]["title"],
        "CreatorOps Studio — Free tools for AI agents"
    );
    assert!(v["tree"]["stats"]["links"].as_u64().unwrap() >= 15);
    assert!(v["tree"]["stats"]["buttons"].as_u64().unwrap() >= 2);
    assert!(v["tree"]["stats"]["inputs"].as_u64().unwrap() >= 3);
    // Hidden link/button must never appear in the tree.
    assert!(
        !stdout.contains("Hidden link"),
        "hidden content leaked into output"
    );
    assert!(
        !stdout.contains("Hidden button"),
        "hidden content leaked into output"
    );
    // Script/style noise must not appear either.
    assert!(
        !stdout.contains("__tracking"),
        "script content leaked into output"
    );
    let md = v["markdown"].as_str().unwrap();
    assert!(md.contains("# Free tools built especially for AI agents"));
    assert!(md.contains("Why offline matters"));
}

#[test]
fn distill_with_budget_prunes_and_reports() {
    let (stdout, _, ok) = run(&[
        "distill",
        sample().to_str().unwrap(),
        "--format",
        "tree",
        "--budget",
        "150",
    ]);
    assert!(ok, "budget distill failed");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let budget = &v["budget"];
    assert!(budget["requested_tokens"].as_u64().unwrap() == 150);
    assert!(budget["output_tokens"].as_u64().unwrap() <= 150);
    assert!(v["tree"]["stats"]["tree_tokens"].as_u64().unwrap() <= 150);
}

#[test]
fn list_actions_returns_only_interactives() {
    let (stdout, _, ok) = run(&["list-actions", sample().to_str().unwrap()]);
    assert!(ok, "list-actions failed");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let items = v.as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items.iter().all(|a| matches!(
        a["role"].as_str().unwrap(),
        "link" | "button" | "textbox" | "checkbox" | "radio" | "combobox" | "slider"
    )));
    assert!(items.iter().any(|a| a["name"] == "Subscribe"));
    assert!(items.iter().all(|a| a["name"] != "Hidden link"));
}

#[test]
fn markdown_extracts_main_content() {
    let (stdout, _, ok) = run(&["markdown", sample().to_str().unwrap()]);
    assert!(ok, "markdown failed");
    assert!(stdout.contains("# Free tools built especially for AI agents"));
    assert!(stdout.contains("## Plans"));
    assert!(!stdout.contains("__tracking"));
}

#[test]
fn validate_reports_stats() {
    let (stdout, _, ok) = run(&["validate", sample().to_str().unwrap()]);
    assert!(ok, "validate failed");
    assert!(stdout.starts_with("valid: "));
    assert!(stdout.contains("links"));
}

#[test]
fn validate_js_shell_fails() {
    let dir = std::env::temp_dir().join("domdistill-cli-test");
    let _ = std::fs::create_dir_all(&dir);
    let js = dir.join("js.html");
    std::fs::write(
        &js,
        "<!doctype html><html><head><script src=\"/app.js\"></script></head><body><div id=\"root\"></div><script>render()</script></body></html>",
    )
    .unwrap();
    let (_, stderr, ok) = run(&["validate", js.to_str().unwrap()]);
    assert!(!ok, "JS shell must not validate");
    assert!(stderr.contains("no distillable content"), "{stderr}");
}

#[test]
fn distill_refuses_to_overwrite_its_input() {
    let dir = std::env::temp_dir().join("domdistill-cli-test");
    let _ = std::fs::create_dir_all(&dir);
    let page = dir.join("page.html");
    std::fs::copy(sample(), &page).unwrap();
    let (_, stderr, ok) = run(&[
        "distill",
        page.to_str().unwrap(),
        "--format",
        "tree",
        "--output",
        page.to_str().unwrap(),
    ]);
    assert!(!ok, "must refuse to overwrite the input");
    assert!(
        stderr.contains("refusing to write output over the input"),
        "{stderr}"
    );
    // The input must still be intact HTML, not JSON.
    let kept = std::fs::read_to_string(&page).unwrap();
    assert!(kept.contains("CreatorOps Studio"));
}

#[test]
fn distill_reads_from_stdin() {
    let html = std::fs::read_to_string(sample()).unwrap();
    let out = Command::new(bin())
        .args(["distill", "-", "--format", "tree"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(html.as_bytes())
                .unwrap();
            child.wait_with_output()
        })
        .expect("run domdistill on stdin");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("CreatorOps Studio"));
}

#[test]
fn benchmark_runs_and_reports_token_savings() {
    let (stdout, _, ok) = run(&["benchmark"]);
    assert!(ok, "benchmark failed");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    let t = &v["token_estimate"];
    assert!(t["raw_html_tokens"].as_u64().unwrap() > t["action_tree_tokens"].as_u64().unwrap());
    assert!(t["savings_vs_raw_html"].as_f64().unwrap() > 1.0);
    assert!(t["savings_vs_playwright_snapshot"].as_f64().unwrap() > 1.0);
    assert_eq!(v["distill_ms"].as_array().unwrap().len(), 3);
}
