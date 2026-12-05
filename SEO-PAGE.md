# SEO page content — domdistill (for https://creatorops-studio.pages.dev/products/domdistill)
# Prepared by the free-round builder. The SEO team adds this page to the
# website AFTER the repo is live. Do not publish before the repo exists.

## Page meta
- Slug: /products/domdistill
- Title: domdistill — Free Open-Source DOM-to-Action Distiller CLI for AI Agents | CreatorOps Studio
- Meta description: Distill raw HTML into a compact action tree + Markdown with a free offline Rust CLI. MCP server for Claude Code, Cursor & Codex. No browser, no cloud, no API key. MIT licensed.
- Keywords: html to markdown cli, dom distiller, accessibility tree cli, html to action tree, playwright alternative, jina reader alternative, html distiller rust, mcp html, claude code html
- Canonical: https://creatorops-studio.pages.dev/products/domdistill
- Repo: https://github.com/creatorops-studio/domdistill

## JSON-LD (SoftwareApplication)
```json
{
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  "name": "domdistill",
  "applicationCategory": "DeveloperApplication",
  "operatingSystem": "Windows, macOS, Linux",
  "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
  "license": "https://opensource.org/licenses/MIT",
  "programmingLanguage": "Rust",
  "url": "https://creatorops-studio.pages.dev/products/domdistill",
  "downloadUrl": "https://github.com/creatorops-studio/domdistill",
  "softwareVersion": "0.1.0",
  "description": "Free open-source DOM-to-action distiller CLI for AI agents — turn raw HTML into a compact action tree + Markdown, offline, in Rust. MCP server included."
}
```

## H1
domdistill — Free Open-Source DOM-to-Action Distiller CLI for AI Agents

## Intro (answers the search query in the first paragraph — OPTIMIZED hook, boss chốt 5 Dec 2026 17:00 pattern, use verbatim)
domdistill — Jina AI Reader for AI Agents: Distill any page's raw HTML into a compact action tree + Markdown in one command. Skip pasting 2,223 tokens of markup into the chat — get the same page as 1,080 tokens of actions and structure, offline and free, with no browser and no API key.

## H2 sections
### An action tree, not a wall of markup
Links, buttons, inputs, headings, landmarks and tables — with accessible names (aria-label, labelledby, label-for, wrapping label) — as compact JSON. Scripts, styles, hidden elements and tracking pixels are pruned before the agent ever sees them. Paragraph prose goes to Markdown, not into the tree.

### A token budget that tells the truth
`--budget 500` prunes the tree to fit and reports exactly what it dropped (fields truncated, leaves dropped, subtrees dropped). If it cannot fit, the report says so — the budget is a real mechanism, not a claim.

### Legal by design — no fetching, no bypass
domdistill has no network code at all: no HTTP client, no browser, no proxy, no anti-bot bypass, no CAPTCHA solving. It distills HTML you already obtained legally. It does not run JavaScript and says so plainly when a page is a JS shell.

### Built for AI agents first
MCP server with three tools (`distill_html`, `list_actions`, `extract_markdown`). The sample page in the repo measures 2,223 tokens of raw HTML → 1,080 tokens of action tree (2.1×, measured) and 631 tokens of Markdown (3.5×). Honest note: 2.1× is below our 3× target, and 1.3× vs a Playwright snapshot is a modest win — the README says so and explains why.

### Free, offline, MIT
Single static binary, no cloud, no account. Free core is 80% of a real distiller; Pro (coming later, $10–29/month) adds batch distilling, JS rendering and a Cloud API. Pro will never include anti-bot bypass.

## FAQ (for the page + AI search)
- **Is domdistill really free?** Yes — MIT licensed, free core forever. Pro is a separate paid tier for batch/JS-rendering/API features.
- **Does it fetch pages?** No. It has no network code. Give it HTML you already have (file or stdin).
- **Does it work offline?** Yes. 100% local; no network calls at all in the free build.
- **What if the page is rendered by JavaScript?** Render it with a real browser (Playwright) first, then feed the resulting HTML to domdistill. The tool says so when it finds nothing distillable.
- **Does it bypass anti-bot / Cloudflare?** No — never, in free or in Pro. That is a red line.
- **How do I use it with Claude Code?** Add the MCP server block from the repo README to your MCP config; the agent gets `distill_html`, `list_actions`, `extract_markdown`.

## Screenshots / media to capture for the page
- Terminal: `distill` output on the sample page (examples/page.html) — tree + stats.
- Before/after: raw HTML token count vs action-tree token count.
- Architecture diagram (optional): agent -> MCP -> domdistill -> action tree + Markdown.
