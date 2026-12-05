# Reddit drafts — domdistill
# DRAFT ONLY. DO NOT POST. Posting needs the boss's approval (Reddit
# account u/IKnowSecretOfLife — main chat handles posting).
#
# Rules VERIFIED 5 Dec 2026 by a read-only browser check of the rule
# pages (verbatim) for the subs below. Re-check at posting time; rules change.
# - r/opensource: ALLOWED with conditions (self-promo <10% of posts;
#   repo must have an OSI LICENSE file — MIT, OK; take part in the
#   discussion afterwards; flair "Promotional"). TIMING: the account
#   already has ONE combined promo post for the first 3 tools — do NOT
#   post this domdistill post until that post has aged AND the account has
#   made community contributions in between, or the <10% rule breaks.
#   Check the account's promo ratio at posting time. The combined post
#   stays as the first 3 tools only (boss approved it as such) — domdistill
#   gets its own LATER post, it is NOT added to the combined post.
# - r/rust: NO standalone showcase now. No "Showcase" flair exists; Rule 7
#   (No Code Dump) + the 4-month rule: this tool launched 5 Dec 2026, so
#   it fails the 4-month condition. Use the combined comment in the
#   weekly "What's Everyone Working on This Week?" thread instead — see
#   REDDIT-DRAFT-COMBINED.md (add domdistill to that comment if it is still
#   the same week, otherwise its own short comment). Revisit a standalone
#   post after 4 months of regular development + a full write-up
#   (README does not count).
# - No other subreddit was checked for this tool. Do NOT draft or post to
#   any other sub until its rules are verified the same way (read-only
#   check of the live rule page). In particular: no r/webscraping draft —
#   this tool is not a scraper and must not be pitched as one.
#
# The old pattern (r/rust Showcase post, standalone r/opensource post
# right after the combined post) is DROPPED — it breaks the rules above.
# Do not use it.

## r/opensource — LATER post (flair: Promotional; only after the combined 3-tool post has aged + community contributions in between)

**Title:**
domdistill — free open-source HTML distiller: raw HTML in, compact action tree + Markdown out, offline, Rust + MCP

**Body:**
I built this — a free (MIT) offline HTML distiller in Rust. Give it HTML you already have legally (file or stdin) and get a compact action tree (links, buttons, inputs, headings, landmarks, with accessible names) plus the main content as Markdown, pruned to a token budget you set. MCP server with 3 tools for Claude Code / Cursor / Codex.

domdistill — Jina AI Reader for AI Agents: Distill any page's raw HTML into a compact action tree + Markdown in one command. Skip pasting 2,223 tokens of markup into the chat — get the same page as 1,080 tokens of actions and structure, offline and free, with no browser and no API key. (2.1x measured on the sample page in the repo: 1,080 tokens of action tree vs 2,223 tokens of raw HTML. Honest note: below the 3x target I set myself, and only 1.3x vs a Playwright snapshot — the README says so and explains why.)

One thing to be explicit about: this is NOT a scraper and NOT a browser. It has no network code at all — it does not fetch pages, does not run JavaScript, and does not bypass anti-bot systems or CAPTCHAs. If a page is JS-rendered, render it with Playwright first and feed the HTML here. The niche is occupied — Playwright MCP, Jina AI Reader and Firecrawl are the incumbents. domdistill is the small offline step after you already have the HTML: no Chromium to boot, no cloud call, deterministic output, and a token budget.

Quickstart:
```
cargo install --git https://github.com/creatorops-studio/domdistill
domdistill distill page.html --budget 500
```

Repo: https://github.com/creatorops-studio/domdistill

## r/rust — weekly thread comment ONLY (no standalone post)

**Where:** the current week's stickied "What's Everyone Working on This Week?" thread in r/rust. Post as ONE short comment (do not post a separate comment per tool — the first 3 tools share one combined comment in the parent file; add domdistill to that comment if it is still the same week, otherwise its own short comment).

**Comment:**
This week I also shipped domdistill — Jina AI Reader for AI Agents: a tiny Rust CLI that distills HTML you already have into a compact action tree + Markdown, with a token-budget pruner and an MCP server, offline, 2.1x fewer tokens than the raw HTML (measured). No fetching, no JS, no anti-bot bypass — it distills what you give it. https://github.com/creatorops-studio/domdistill

**Why a comment, not a post:** r/rust Rule 7 + the 4-month rule — this tool launched 5 Dec 2026, so a standalone showcase post would fail the rules (no "Showcase" flair exists; apps are "not on-topic" unless they are libraries/tools for Rust programmers developed regularly for 4+ months with a full write-up). Revisit a standalone r/rust post after 4 months of regular development + a full write-up.
