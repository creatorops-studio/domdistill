//! domdistill — Free Open-Source DOM-to-Action Distiller CLI for AI Agents.
//!
//! Distill static HTML the user or agent **already obtained legally** into
//! a compact action tree + Markdown, within a token budget — headless,
//! offline, no cloud, no API key. Built in Rust. Ships with an MCP server
//! for Claude Code, Cursor, and Codex.
//!
//! Legal-use statement (this is the whole point of the tool): domdistill
//! never fetches anything. It has no network code at all — no HTTP client,
//! no browser, no proxy, no anti-bot bypass, no CAPTCHA solving, nothing
//! that could evade a block. It distills HTML given to it on stdin or from
//! a local file. If you got the HTML by ignoring robots.txt, evading a
//! block, or scraping a site that forbids it, that is on you — this tool
//! will not help you get it. It does not execute JavaScript and cannot
//! distill JS-rendered pages; that is Playwright's job, and the README
//! says so plainly.

mod bench;
mod distill;
mod mcp;

use clap::{Parser, Subcommand};
use distill::{DistillOptions, OutputFormat};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "domdistill",
    version,
    about = "Free open-source DOM-to-action distiller CLI for AI agents — turn raw HTML into a compact action tree + Markdown, offline, in Rust. MCP server included.",
    long_about = "domdistill distills static HTML the user or agent already obtained legally into a compact action tree (links, buttons, inputs, headings, landmarks with accessible names) plus Markdown, within a token budget — headless, offline, no cloud, no API key.\n\nIt does NOT fetch pages, does NOT run JavaScript, does NOT bypass anti-bot systems, does NOT solve CAPTCHAs, and does NOT rotate proxies. It distills HTML given to it on stdin or from a local file. JS-rendered pages need a real browser (Playwright) first; feed domdistill the resulting HTML.\n\nFree core (80% of a real distiller): action tree + Markdown + token-budget pruning, list-actions, validate, and an MCP server (stdio, 3 tools).\n\nNot in free: JS rendering, batch distilling across many pages, Cloud API (planned Pro, $10-29/month)."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Distill HTML (file, or `-` for stdin) into an action tree and/or
    /// Markdown, within an optional token budget. Prints JSON.
    Distill {
        /// Input HTML file, or `-` for stdin.
        input: PathBuf,
        /// Output format: tree, markdown, or both (default).
        #[arg(long, value_parser = ["tree", "markdown", "both"], default_value = "both")]
        format: String,
        /// Token budget for the output. When set, the tree is pruned
        /// (truncate fields, drop droppable leaves, drop footer/header/
        /// aside subtrees) until it fits, and the budget report is included.
        #[arg(long)]
        budget: Option<usize>,
        /// Write the JSON output to this file instead of stdout.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// List only the interactive elements (links, buttons, inputs) as a
    /// flat JSON array — for agents that only need "what can I click/type".
    ListActions {
        /// Input HTML file, or `-` for stdin.
        input: PathBuf,
    },
    /// Extract the main content as Markdown only (Readability-lite
    /// heuristic). Prints Markdown to stdout.
    Markdown {
        /// Input HTML file, or `-` for stdin.
        input: PathBuf,
    },
    /// Check HTML is distillable: parses it and reports input size,
    /// element/node counts and whether any distillable content exists.
    /// Exits non-zero when nothing distillable is found.
    Validate {
        /// Input HTML file, or `-` for stdin.
        input: PathBuf,
    },
    /// Start the MCP server on stdio (for Claude Code, Cursor, Codex).
    Mcp,
    /// Measure distill timings, binary size, peak RSS and the token saving
    /// vs raw HTML and vs a Playwright-style accessibility snapshot for
    /// the same page. Numbers are measured on this machine, not copied
    /// from marketing.
    Benchmark {
        /// Sample HTML file (default: examples/page.html).
        input: Option<PathBuf>,
    },
}

fn main() {
    let cli = Cli::parse();
    let code = match run(cli.command) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    std::process::exit(code);
}

/// Read HTML input, capped at `MAX_INPUT_BYTES`. `-` means stdin.
fn read_input(path: &Path) -> Result<String, String> {
    let mut limited: Box<dyn Read> = if path.as_os_str() == "-" {
        Box::new(std::io::stdin().take(distill::MAX_INPUT_BYTES + 1))
    } else {
        let f = std::fs::File::open(path)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        Box::new(f.take(distill::MAX_INPUT_BYTES + 1))
    };
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if buf.len() as u64 > distill::MAX_INPUT_BYTES {
        return Err(format!(
            "input exceeds the {} MiB cap",
            distill::MAX_INPUT_BYTES / (1024 * 1024)
        ));
    }
    String::from_utf8(buf).map_err(|_| "input is not valid UTF-8".to_string())
}

/// True when `a` and `b` name the same file (alias guard: never truncate
/// the input by writing the output over it). Unix: dev+ino when the output
/// exists; otherwise canonical parent + file name on every platform.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return ma.dev() == mb.dev() && ma.ino() == mb.ino();
        }
    }
    let canon = |p: &Path| -> Option<PathBuf> {
        let parent = p.parent().unwrap_or_else(|| Path::new("."));
        let name = p.file_name()?;
        let cp = std::fs::canonicalize(parent).ok()?;
        Some(cp.join(name))
    };
    match (canon(a), canon(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

fn run(cmd: Commands) -> Result<(), String> {
    match cmd {
        Commands::Distill {
            input,
            format,
            budget,
            output,
        } => {
            let html = read_input(&input)?;
            let fmt = match format.as_str() {
                "tree" => OutputFormat::Tree,
                "markdown" => OutputFormat::Markdown,
                _ => OutputFormat::Both,
            };
            let opts = DistillOptions {
                format: fmt,
                budget_tokens: budget,
            };
            let out = distill::distill_html(&html, &opts)?;
            let json = serde_json::to_string_pretty(&serde_json::json!({
                "tree": out.tree,
                "markdown": out.markdown,
                "budget": out.budget,
                "stats": out.stats,
                "fell_back_to_markdown": out.fell_back_to_markdown,
            }))
            .map_err(|e| e.to_string())?;
            match output {
                Some(path) => {
                    if input.as_os_str() != "-" && same_file(&input, &path) {
                        return Err(format!(
                            "refusing to write output over the input file {}",
                            input.display()
                        ));
                    }
                    std::fs::write(&path, &json)
                        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
                    println!("wrote {} ({} bytes)", path.display(), json.len());
                }
                None => println!("{json}"),
            }
        }
        Commands::ListActions { input } => {
            let html = read_input(&input)?;
            let actions = distill::list_actions(&html)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&actions).map_err(|e| e.to_string())?
            );
        }
        Commands::Markdown { input } => {
            let html = read_input(&input)?;
            let md = distill::extract_markdown(&html)?;
            if md.trim().is_empty() {
                return Err(
                    "no distillable content found (page may be JS-rendered, empty, or only scripts/styles)"
                        .to_string(),
                );
            }
            println!("{md}");
        }
        Commands::Validate { input } => {
            let html = read_input(&input)?;
            let opts = DistillOptions {
                format: OutputFormat::Both,
                budget_tokens: None,
            };
            match distill::distill_html(&html, &opts) {
                Ok(out) => {
                    println!(
                        "valid: {} bytes, {} elements, {} tree nodes, {} links, {} buttons, {} inputs, tree ~{} tokens, markdown ~{} tokens",
                        out.stats.input_bytes,
                        out.stats.elements_total,
                        out.stats.nodes_kept,
                        out.stats.links,
                        out.stats.buttons,
                        out.stats.inputs,
                        out.stats.tree_tokens,
                        out.stats.markdown_tokens
                    );
                    if out.fell_back_to_markdown {
                        println!("note: tree was empty; Markdown fallback was used");
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Commands::Mcp => mcp::run(),
        Commands::Benchmark { input } => {
            let path = input.unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("examples")
                    .join("page.html")
            });
            let b = bench::run(&path)?;
            println!("{}", serde_json::to_string_pretty(&b).unwrap());
        }
    }
    Ok(())
}
