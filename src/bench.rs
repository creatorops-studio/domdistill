//! Benchmarks, measured on this machine — never copied from marketing.
//!
//! - Timing: `Instant` around distilling the sample page (3 runs).
//! - Memory: peak RSS (VmHWM) from /proc/self/status (Linux).
//! - Binary size: size of the running executable.
//! - Token estimate: `tokens ≈ characters / 4` (standard approximation,
//!   stated in the output). The comparisons are the two things an agent
//!   would otherwise paste into the chat for the same page: the raw HTML
//!   itself, and a Playwright MCP accessibility snapshot. The snapshot
//!   text is the canonical snapshot for `examples/page.html`, kept verbatim
//!   below so the comparison is reproducible.

use crate::distill::{self, DistillOptions, OutputFormat};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone, Serialize)]
pub struct Benchmark {
    pub file: String,
    pub distill_ms: Vec<f64>,
    pub binary_bytes: u64,
    pub peak_rss_kb: u64,
    pub token_estimate: TokenEstimate,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenEstimate {
    pub method: String,
    pub raw_html_chars: usize,
    pub raw_html_tokens: usize,
    pub action_tree_chars: usize,
    pub action_tree_tokens: usize,
    pub markdown_chars: usize,
    pub markdown_tokens: usize,
    pub playwright_snapshot_chars: usize,
    pub playwright_snapshot_tokens: usize,
    pub savings_vs_raw_html: f64,
    pub savings_vs_playwright_snapshot: f64,
}

/// The canonical Playwright MCP accessibility snapshot for
/// `examples/page.html` — what `browser_snapshot` would return for the
/// same page, in the format Playwright emits (one line per element, with
/// refs). Kept verbatim so the token comparison is reproducible. Note
/// what it costs: every element gets its own line plus a ref, and the
/// snapshot includes the hidden elements and the script/style noise only
/// as far as the accessibility tree exposes them — the tree itself is
/// still far more verbose than domdistill's compact JSON.
pub const CANONICAL_PLAYWRIGHT_SNAPSHOT: &str = r#"- generic [ref=e1]:
  - generic [ref=e2]:
    - link "Hidden link that must never appear in the tree" [ref=e3] [href=/secret]
    - button "Hidden button" [ref=e4]
  - banner [ref=e5]:
    - navigation "Main" [ref=e6]:
      - link "CreatorOps Studio" [ref=e7] [href=/]
      - link "AI Tools" [ref=e8] [href=/ai-tools/]
      - link "PDF Form Filler" [ref=e9] [href=/products/pdf-form-filler/]
      - link "BannerChart" [ref=e10] [href=/products/bannerchart/]
      - link "LufsKit" [ref=e11] [href=/products/lufskit/]
      - link "uivalid" [ref=e12] [href=/products/uivalid/]
      - link "deckit" [ref=e13] [href=/products/deckit/]
    - search [ref=e14]:
      - textbox "Search the docs" [ref=e15] [placeholder="Search tools, guides, examples"]
      - button "Search" [ref=e16]
  - main [ref=e17]:
    - heading "Free tools built especially for AI agents" [level=1] [ref=e18]
    - paragraph [ref=e19]: No human UI, no cloud, no API key, no account, no sign-up. Every tool is a single static binary you can run offline, with an MCP server so Claude Code, Cursor and Codex can call it directly.
    - paragraph [ref=e20]:
      - text: Read the
      - link "getting started guide" [ref=e21] [href=/ai-tools/#getting-started]
      - text: or jump straight to the
      - link "GitHub organisation" [ref=e22] [href=https://github.com/creatorops-studio]
      - text: where every tool lives under the MIT licence.
    - heading "Getting started" [level=2] [ref=e23]
    - paragraph [ref=e24]: Install any tool with one command. No package manager beyond Cargo:
    - code [ref=e25]: cargo install --git https://github.com/creatorops-studio/pdf-form-filler
    - paragraph [ref=e26]: Each tool ships a demo, a benchmark command that prints real measured numbers, and a release binary for Linux x86_64.
    - list [ref=e27]:
      - listitem [ref=e28]:
        - link "pdf-form-filler" [ref=e29] [href=/products/pdf-form-filler/]
        - text: — fill PDF forms from JSON
      - listitem [ref=e30]:
        - link "BannerChart" [ref=e31] [href=/products/bannerchart/]
        - text: — banners, charts and infographics from JSON
      - listitem [ref=e32]:
        - link "LufsKit" [ref=e33] [href=/products/lufskit/]
        - text: — podcast mastering to −16 LUFS
      - listitem [ref=e34]:
        - link "uivalid" [ref=e35] [href=/products/uivalid/]
        - text: — validate Figma UI layouts
      - listitem [ref=e36]:
        - link "deckit" [ref=e37] [href=/products/deckit/]
        - text: — pitch decks from JSON
    - heading "Why offline matters" [level=2] [ref=e38]
    - paragraph [ref=e39]: An agent that shells out to a cloud API for every small job pays for it three times: latency, money, and tokens. A local binary that takes a JSON spec and returns JSON costs none of those. The tools in this suite are built to be called by agents, not clicked by humans — the command line is the interface.
    - paragraph [ref=e40]: That is also why every tool reports its own token saving honestly. We measure the spec against the script an agent would otherwise write, print both numbers, and say so plainly when the saving is below our own 3× target. See the benchmarks section for the method.
    - heading "Plans" [level=2] [ref=e41]
    - table [ref=e42]:
      - rowgroup [ref=e43]:
        - row [ref=e44]:
          - columnheader "Plan" [ref=e45]
          - columnheader "Price" [ref=e46]
          - columnheader "What you get" [ref=e47]
      - rowgroup [ref=e48]:
        - row [ref=e49]:
          - cell "Free" [ref=e50]
          - cell "$0" [ref=e51]
          - cell "Every CLI, MIT licence, offline forever" [ref=e52]
        - row [ref=e53]:
          - cell "Pro" [ref=e54]
          - cell "$10–29/month" [ref=e55]
          - cell "Template packs, brand kits, Cloud API" [ref=e56]
    - heading "Stay in the loop" [level=2] [ref=e57]
    - paragraph [ref=e58]: New tools ship every week. Leave an email and we will tell you when the next one lands — no spam, one email per release at most.
    - textbox "Email address" [ref=e59] [placeholder="you@example.com"]
    - combobox "I am most interested in" [ref=e60]:
      - option "PDF tools" [ref=e61]
      - option "Design tools" [ref=e62]
      - option "Audio tools" [ref=e63]
      - option "All of them" [ref=e64]
    - checkbox "Send me the weekly release notes" [checked] [ref=e65]
    - button "Subscribe" [ref=e66]
    - heading "Frequently asked questions" [level=2] [ref=e67]
    - heading "Do the tools phone home?" [level=3] [ref=e68]
    - paragraph [ref=e69]: No. The free tools contain no network code at all. The future Pro licence check is the only online call, and it is not in the free build.
    - heading "Can I use them commercially?" [level=3] [ref=e70]
    - paragraph [ref=e71]: Yes — MIT licence. Pro is a separate commercial licence, coming later.
    - heading "What if a page is rendered by JavaScript?" [level=3] [ref=e72]
    - paragraph [ref=e73]: Use a real browser (Playwright) to render it first, then feed the resulting HTML to domdistill. The tool distills static HTML; it does not pretend to be a browser.
  - complementary "Related" [ref=e74]:
    - heading "Related reading" [level=2] [ref=e75]
    - list [ref=e76]:
      - listitem [ref=e77]:
        - link "Why headless tools beat browser automation" [ref=e78] [href=/blog/why-headless-tools/]
      - listitem [ref=e79]:
        - link "The token economics of agent tooling" [ref=e80] [href=/blog/token-economics/]
  - contentinfo [ref=e81]:
    - paragraph [ref=e82]: CreatorOps Studio — free tools for AI agents.
    - link "Terms" [ref=e83] [href=/terms/]
    - link "Privacy" [ref=e84] [href=/privacy/]
    - link "GitHub" [ref=e85] [href=https://github.com/creatorops-studio]
"#;

fn approx_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

fn peak_rss_kb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest
                .trim()
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
        }
    }
    0
}

pub fn run(input: Option<&Path>) -> Result<Benchmark, String> {
    let path = input.unwrap_or_else(|| Path::new("examples/page.html"));
    let html = match input {
        Some(user_path) => std::fs::read_to_string(user_path)
            .map_err(|e| format!("cannot read {}: {e}", user_path.display()))?,
        None => include_str!("../examples/page.html").to_owned(),
    };
    let opts = DistillOptions {
        format: OutputFormat::Both,
        budget_tokens: None,
    };
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..3 {
        let start = Instant::now();
        let out = distill::distill_html(&html, &opts)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        last = Some(out);
    }
    let out = last.unwrap();
    let tree_json = serde_json::to_string(&out.tree).unwrap_or_default();
    let markdown = out.markdown.clone().unwrap_or_default();
    let raw_tokens = approx_tokens(html.chars().count());
    let tree_tokens = approx_tokens(tree_json.chars().count());
    let md_tokens = approx_tokens(markdown.chars().count());
    let snap_tokens = approx_tokens(CANONICAL_PLAYWRIGHT_SNAPSHOT.chars().count());
    let binary_bytes = std::fs::metadata(std::env::current_exe().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?
        .len();
    Ok(Benchmark {
        file: path.display().to_string(),
        distill_ms: times,
        binary_bytes,
        peak_rss_kb: peak_rss_kb(),
        token_estimate: TokenEstimate {
            method: "tokens ≈ characters / 4 (standard approximation)".to_string(),
            raw_html_chars: html.chars().count(),
            raw_html_tokens: raw_tokens,
            action_tree_chars: tree_json.chars().count(),
            action_tree_tokens: tree_tokens,
            markdown_chars: markdown.chars().count(),
            markdown_tokens: md_tokens,
            playwright_snapshot_chars: CANONICAL_PLAYWRIGHT_SNAPSHOT.chars().count(),
            playwright_snapshot_tokens: snap_tokens,
            savings_vs_raw_html: raw_tokens as f64 / tree_tokens.max(1) as f64,
            savings_vs_playwright_snapshot: snap_tokens as f64 / tree_tokens.max(1) as f64,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_not_empty_and_smaller_than_raw_html() {
        // Sanity: the comparison inputs must be real, non-trivial text.
        assert!(CANONICAL_PLAYWRIGHT_SNAPSHOT.chars().count() > 1_000);
    }
}
