# domdistill — Free Open-Source DOM-to-Action Distiller CLI for AI Agents

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org/)

domdistill — Jina AI Reader for AI Agents: Distill any page's raw HTML into a compact action tree + Markdown in one command. Skip pasting 2,223 tokens of markup into the chat — get the same page as 1,080 tokens of actions and structure, offline and free, with no browser and no API key.

> **Why this exists:** every AI coding agent that needs to work with a web page pastes the raw HTML into the chat — 10,000–100,000 tokens of markup, scripts, styles and tracking pixels — or spins up a whole Chromium + Playwright just to get an accessibility snapshot. `domdistill` turns that job into one command on HTML you already have: a compact action tree (links, buttons, inputs, headings, landmarks, with accessible names) plus the main content as Markdown, pruned to a token budget you set.

Made by [CreatorOps Studio](https://creatorops-studio.pages.dev) — free tools for AI agents. Product page: [creatorops-studio.pages.dev/products/domdistill](https://creatorops-studio.pages.dev/products/domdistill).

## What this tool does NOT do — read this first

- **It does not fetch pages.** There is no HTTP client, no browser, no network code at all in this binary. You give it HTML you already obtained legally — a local file or stdin — and it distills that.
- **It does not bypass anti-bot systems, solve CAPTCHAs, spoof fingerprints, or rotate proxies.** There is nothing here that could do any of that, because there is no fetching to bypass with. If a site blocks you, this tool will not help you get around it. Respect robots.txt; stop when blocked.
- **It does not run JavaScript.** JS-rendered pages come out empty (or nearly), and the tool says so honestly instead of pretending. Render the page with a real browser first (Playwright), then feed the resulting HTML to domdistill.
- **It does not touch content behind a login.** Feed it only HTML you are allowed to have.

## Quickstart (1 minute)

```sh
cargo install --git https://github.com/creatorops-studio/domdistill

# 1. Save the HTML you already have legally (browser, curl, Playwright…)
# 2. Distill it into an action tree + Markdown
domdistill distill page.html

# Only the interactive elements (what can I click / type into here?)
domdistill list-actions page.html

# Only the main content as Markdown
domdistill markdown page.html

# Check a page is distillable before spending tokens on it
domdistill validate page.html

# Fit the tree into a token budget (prunes fields, then leaves, then
# footer/header/aside subtrees — and says exactly what it dropped)
domdistill distill page.html --format tree --budget 500
```

Or download the ready-made Linux x86_64 binary from the [latest release](https://github.com/creatorops-studio/domdistill/releases). (`cargo install domdistill` from crates.io is coming once the crate is published.)

Example output (abridged — the real output for `examples/page.html` is 1,080 tokens):

```json
{
  "tree": {
    "title": "CreatorOps Studio — Free tools for AI agents",
    "lang": "en",
    "children": [
      { "role": "banner", "tag": "header", "children": [
        { "role": "navigation", "tag": "nav", "name": "Main", "children": [
          { "role": "link", "name": "CreatorOps Studio", "tag": "a", "href": "/" },
          { "role": "link", "name": "AI Tools", "tag": "a", "href": "/ai-tools/" }
        ]},
        { "role": "search", "tag": "form", "children": [
          { "role": "textbox", "name": "Search the docs", "tag": "input",
            "input_type": "search", "placeholder": "Search tools, guides, examples" },
          { "role": "button", "name": "Search", "tag": "button" }
        ]}
      ]},
      { "role": "main", "tag": "main", "children": [
        { "role": "heading", "name": "Free tools built especially for AI agents",
          "tag": "h1", "level": 1 }
      ]}
    ]
  },
  "markdown": "# Free tools built especially for AI agents\n\nNo human UI, no cloud, no API key...",
  "stats": { "input_tokens": 2223, "tree_tokens": 1080, "markdown_tokens": 631 }
}
```

## MCP setup (Claude Code, Cursor, Codex)

Add this to your MCP config and the agent gets three tools — `distill_html`, `list_actions`, `extract_markdown` — no browser, no cloud:

```json
{
  "mcpServers": {
    "domdistill": {
      "command": "domdistill",
      "args": ["mcp"]
    }
  }
}
```

Example agent flow: save the page's HTML legally (browser / Playwright / curl) → `distill_html` with a budget → work from the tree, not the raw markup. The MCP tools take the HTML as an argument; they never fetch anything themselves.

## What the free version does (80% of a real distiller)

| Feature | Free |
|---|---|
| Action tree: links, buttons, inputs, headings, landmarks, tables — with accessible names (aria-label, labelledby, label-for, wrapping label) | ✅ |
| Main-content Markdown (Readability-lite heuristic) | ✅ |
| Token-budget pruning (truncate fields → drop leaves → drop footer/header/aside), with a report of what was dropped | ✅ |
| `list-actions` — flat list of interactives only | ✅ |
| `validate` — is this HTML distillable at all? | ✅ |
| MCP server (stdio, 3 tools) | ✅ |
| Deterministic: same input, same output | ✅ |
| Offline, single static binary | ✅ |

**The 20% deliberately left out** (not hidden — stated here on purpose):
- JS rendering (that is Playwright's job — use it first, then distill)
- Batch distilling across many pages, Cloud API — planned **Pro** ($10–29/month, coming later)
- Anti-bot bypass of any kind — never, in free or in Pro

## Comparison

| | domdistill | Raw HTML pasted into chat | Playwright MCP snapshot | Jina AI Reader | Firecrawl |
|---|---|---|---|---|---|
| Offline | ✅ | ✅ | ❌ needs a browser | ❌ cloud API | ❌ cloud API |
| Single static binary | ✅ (measured below) | N/A | ❌ needs Chromium | ❌ | ❌ |
| MCP server for AI agents | ✅ | ❌ | ✅ | ❌ (REST API) | ❌ (REST API) |
| Action tree (links/buttons/inputs) | ✅ | ❌ | ✅ | ❌ (Markdown only) | ❌ (Markdown only) |
| Token budget | ✅ | ❌ | ❌ | ❌ | ❌ |
| Fetches pages itself | ❌ (by design) | N/A | ✅ | ✅ | ✅ |
| Price | Free (MIT) | Free | Free (Apache-2.0) | Free tier, then paid | Free tier, then paid |
| Tokens for the sample page | 1,080 (tree, measured) | 2,223 (measured) | 1,442 (measured) | N/A | N/A |

Honest note: this niche is **occupied** — Playwright MCP (Microsoft, free, Apache-2.0) is the direct incumbent and already ships in Claude Code, Codex and Cursor; Jina AI Reader and Firecrawl are the hosted incumbents. domdistill does not claim an empty niche and does not replace a browser: it is the small offline step *after* you already have the HTML — no Chromium to boot, no cloud call, deterministic output, and a token budget the others do not offer.

## Benchmarks

Measured on this machine with `domdistill benchmark` (Linux x86_64, release build, 5 Dec 2026). Timings are 3 runs of distilling the sample page (`examples/page.html`); the range is shown. Method: tokens ≈ characters / 4 (standard approximation); the Playwright snapshot is the canonical accessibility snapshot for the same page, kept verbatim in `src/bench.rs` so the comparison is reproducible.

<!-- BENCHMARK:BEGIN — filled in from a real `benchmark` run before push; never hand-edited -->
| Metric | Measured |
|---|---|
| Distill sample page (3 runs) | 0.60–0.99 ms (3 runs: 0.99, 0.61, 0.60) |
| Binary size (release, stripped) | 2,000,064 B (1.91 MiB) |
| Peak RSS | 4,384 KB (~4.3 MB) |
| Token saving vs raw HTML | 2.1× (action tree 1,080 tokens vs raw HTML 2,223 tokens) |
| Token saving vs Playwright snapshot | 1.3× (action tree 1,080 tokens vs snapshot 1,442 tokens) |
| Markdown only vs raw HTML | 3.5× (Markdown 631 tokens vs raw HTML 2,223 tokens) |
<!-- BENCHMARK:END -->

Honest note on the numbers: **2.1× is below the 3× target** we set for ourselves, and 1.3× vs a Playwright snapshot is a modest win — because the snapshot already drops markup, and because the sample page is small (8,889 bytes) and mostly prose, so there is less markup noise to remove. The saving grows with markup noise: on real pages full of scripts, styles, JSON-LD, SVG sprites and class soup, the raw HTML is far larger while the tree stays the same shape. We report the measured number on the sample page we ship, not the best number we could find. The win over Playwright is not mainly tokens — it is no browser to boot, no cloud, deterministic output, and a token budget.

## Demo

<!-- Demo GIF: distill the sample page from the terminal, ≤ 60 s. Recorded with vhs 2.0.0 from demo/demo.tape on 5 Dec 2026. -->
![demo](demo/demo.gif)

Or run the demo yourself — it is a script, not a video:

```sh
./demo/demo.sh
```

## Pro (coming later)

Free distills one page at a time, offline, forever. Pro ($10–29/month) will add the things teams pay for: **batch distilling** across many pages, **JS rendering** via a hosted browser, and a **Cloud API** for agents that cannot run a local binary. Free stays free and stays offline — Pro never takes features away from it. Pro will never include anti-bot bypass, stealth fingerprinting, CAPTCHA solving, or proxy rotation — that is a red line, not a feature.

## Anti-REA note

The free core is open source, so there is nothing to steal from it by reverse engineering — what we protect is the future Pro license check and Pro assets, which live server-side. The release binary is still hardened with the free layers from our [ANTI-REA kit](https://github.com/creatorops-studio/domdistill/blob/main/docs/ANTI-REA.md): stripped symbols, `lto = "fat"`, `codegen-units = 1`, no secrets in the binary. Honest limit: no measure makes a binary impenetrable — the goal is to raise the cost of automated reverse engineering above the value of cloning it.

## Contributing

Issues and pull requests welcome. Please run `cargo test` and `cargo fmt --check` before submitting. Security issues: do not open a public issue — see `SECURITY.md`.

## License

MIT — see [LICENSE](LICENSE).

---

**GitHub topics (20):** `html`, `dom`, `accessibility-tree`, `action-tree`, `markdown`, `cli`, `rust`, `mcp`, `model-context-protocol`, `claude-code`, `ai-agents`, `web-scraping-alternative`, `playwright-alternative`, `jina-alternative`, `open-source`, `offline`, `command-line`, `rust-cli`, `token-optimization`, `headless`
