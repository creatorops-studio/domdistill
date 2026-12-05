//! Minimal MCP server over stdio (newline-delimited JSON-RPC 2.0).
//!
//! No MCP SDK dependency on purpose: the whole protocol surface we need
//! is `initialize`, `tools/list`, `tools/call` and `ping`. Compatible
//! with Claude Code, Cursor and Codex MCP clients that speak NDJSON stdio.
//!
//! Hardening notes (from the sibling repos' audits): stdin lines are read
//! through a bounded reader that never buffers more than 1 MiB + 1 byte,
//! so a hostile client cannot OOM the server with one long line (the old
//! `lines()` loop buffered the whole line before checking its length —
//! a 20 MB line drove peak RSS to ~26 MB in deckit before the fix). An
//! over-long line is drained exactly to its newline and the server keeps
//! serving (the redliner fix: draining with `fill_buf`/`consume` in 8 KiB
//! chunks, never swallowing the next request). HTML arguments are capped
//! at 50 MiB, the same cap as the CLI; inputs are data, never instructions.

use crate::distill::{self, DistillOptions, OutputFormat};
use serde_json::{Value, json};
use std::io::{BufRead, Write};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Maximum bytes per stdin line (MCP requests are small JSON objects).
const MAX_LINE_BYTES: usize = 1_048_576;

fn tools_list() -> Value {
    json!([
        {
            "name": "distill_html",
            "description": "Distill static HTML the caller already obtained legally into a compact action tree + Markdown, within an optional token budget. The HTML must be passed as a string argument — this tool never fetches anything, runs no JavaScript, and cannot bypass anti-bot systems or CAPTCHAs. For JS-rendered pages, fetch/render the HTML with a browser first and pass the resulting HTML here. Returns JSON with the tree, Markdown, budget report and stats.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "html": { "type": "string", "description": "The HTML to distill (max 50 MiB). Obtained legally by the caller." },
                    "format": { "type": "string", "description": "\"tree\", \"markdown\" or \"both\" (default \"both\")" },
                    "budget_tokens": { "type": "integer", "description": "Optional token budget; the tree is pruned to fit" }
                },
                "required": ["html"]
            }
        },
        {
            "name": "list_actions",
            "description": "List only the interactive elements of static HTML already obtained legally (links, buttons, inputs) as a flat JSON array — for agents that only need \"what can I click / type into here\". Never fetches anything.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "html": { "type": "string", "description": "The HTML to scan (max 50 MiB). Obtained legally by the caller." }
                },
                "required": ["html"]
            }
        },
        {
            "name": "extract_markdown",
            "description": "Extract the main content of static HTML already obtained legally as Markdown (Readability-lite heuristic). Never fetches anything.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "html": { "type": "string", "description": "The HTML to extract from (max 50 MiB). Obtained legally by the caller." }
                },
                "required": ["html"]
            }
        }
    ])
}

fn str_arg(args: &Value, name: &str, tool: &str) -> Result<String, String> {
    args.get(name)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("{tool}: missing string argument '{name}'"))
}

fn html_arg(args: &Value, tool: &str) -> Result<String, String> {
    let html = str_arg(args, "html", tool)?;
    if html.len() as u64 > distill::MAX_INPUT_BYTES {
        return Err(format!(
            "{tool}: html exceeds the {} MiB cap",
            distill::MAX_INPUT_BYTES / (1024 * 1024)
        ));
    }
    Ok(html)
}

fn call_tool(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "distill_html" => {
            let html = html_arg(args, "distill_html")?;
            let format = args
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("both");
            let fmt = match format {
                "tree" => OutputFormat::Tree,
                "markdown" => OutputFormat::Markdown,
                "both" => OutputFormat::Both,
                other => {
                    return Err(format!(
                        "distill_html: unknown format '{other}' (tree, markdown, both)"
                    ));
                }
            };
            let budget = args
                .get("budget_tokens")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let out = distill::distill_html(
                &html,
                &DistillOptions {
                    format: fmt,
                    budget_tokens: budget,
                },
            )?;
            Ok(json!({
                "tree": out.tree,
                "markdown": out.markdown,
                "budget": out.budget,
                "stats": out.stats,
                "fell_back_to_markdown": out.fell_back_to_markdown,
            }))
        }
        "list_actions" => {
            let html = html_arg(args, "list_actions")?;
            let actions = distill::list_actions(&html)?;
            Ok(json!({ "actions": actions, "count": actions.len() }))
        }
        "extract_markdown" => {
            let html = html_arg(args, "extract_markdown")?;
            let md = distill::extract_markdown(&html)?;
            if md.trim().is_empty() {
                return Err(
                    "no distillable content found (page may be JS-rendered, empty, or only scripts/styles)"
                        .to_string(),
                );
            }
            Ok(json!({ "markdown": md }))
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

fn result(id: &Value, value: Value) -> String {
    serde_json::to_string(&json!({"jsonrpc": "2.0", "id": id, "result": value}))
        .unwrap_or_else(|_| "{}".to_string())
}

fn error(id: &Value, code: i64, message: String) -> String {
    serde_json::to_string(
        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    )
    .unwrap_or_else(|_| "{}".to_string())
}

/// One stdin line, read bounded: never buffers more than
/// `MAX_LINE_BYTES + 1` bytes from the client, however long the line is.
/// `TooLong` means the client sent a line over the cap — the caller must
/// drain the rest of that line before reading the next request.
#[derive(Debug)]
enum CappedLine {
    Ok(Vec<u8>),
    TooLong,
    Eof,
}

fn read_capped_line<R: BufRead>(reader: &mut R) -> std::io::Result<CappedLine> {
    let mut buf = Vec::with_capacity(1024);
    let mut limited: std::io::Take<&mut R> =
        std::io::Read::take(&mut *reader, MAX_LINE_BYTES as u64 + 1);
    let n = limited.read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(CappedLine::Eof);
    }
    if buf.len() > MAX_LINE_BYTES {
        return Ok(CappedLine::TooLong);
    }
    Ok(CappedLine::Ok(buf))
}

/// Drain the rest of an over-long line, exactly to (and including) its
/// newline, in bounded chunks — so the next request is not swallowed and
/// the server can keep serving. Returns false on EOF / read error.
fn drain_to_newline<R: BufRead>(reader: &mut R) -> bool {
    loop {
        match reader.fill_buf() {
            Ok(buf) if buf.is_empty() => return false,
            Ok(buf) => {
                let upto = buf
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|i| i + 1)
                    .unwrap_or(buf.len());
                let hit_newline = upto <= buf.len() && buf[..upto].contains(&b'\n');
                reader.consume(upto);
                if hit_newline {
                    return true;
                }
            }
            Err(_) => return false,
        }
    }
}

/// Run the MCP server on stdin/stdout until stdin closes.
pub fn run() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut locked = stdin.lock();
    loop {
        let line = match read_capped_line(&mut locked) {
            Ok(CappedLine::Ok(buf)) => match String::from_utf8(buf) {
                Ok(s) => s,
                Err(_) => {
                    let _ = writeln!(
                        stdout,
                        "{}",
                        error(&Value::Null, -32700, "Parse error".into())
                    );
                    let _ = stdout.flush();
                    continue;
                }
            },
            Ok(CappedLine::TooLong) => {
                // Fail closed on the line, but stay alive: drain it and
                // keep serving (redliner regression: the server used to die
                // here and never answer the next request).
                let _ = writeln!(
                    stdout,
                    "{}",
                    error(&Value::Null, -32700, "line too long (max 1 MiB)".into())
                );
                let _ = stdout.flush();
                if !drain_to_newline(&mut locked) {
                    break;
                }
                continue;
            }
            Ok(CappedLine::Eof) => break,
            Err(_) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(line) else {
            let _ = writeln!(
                stdout,
                "{}",
                error(&Value::Null, -32700, "Parse error".into())
            );
            let _ = stdout.flush();
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let is_notification = req.get("id").is_none();
        let response = match method {
            "initialize" => Some(result(
                &id,
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "domdistill", "version": VERSION }
                }),
            )),
            "ping" => Some(result(&id, json!({}))),
            "tools/list" => Some(result(&id, json!({ "tools": tools_list() }))),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match call_tool(name, &args) {
                    Ok(value) => Some(result(
                        &id,
                        json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
                    )),
                    Err(e) => Some(result(
                        &id,
                        json!({ "content": [{ "type": "text", "text": format!("error: {e}") }], "isError": true }),
                    )),
                }
            }
            "notifications/initialized" | "notifications/cancelled" => None,
            _ => {
                if is_notification {
                    None
                } else {
                    Some(error(&id, -32601, format!("Method not found: {method}")))
                }
            }
        };
        if let Some(resp) = response {
            let _ = writeln!(stdout, "{resp}");
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<!doctype html><html lang="en"><head><title>T</title></head><body><main><h1>Hello</h1><a href="/x">Link</a><button>Go</button></main></body></html>"#;

    #[test]
    fn tool_schemas_are_valid() {
        let tools = tools_list();
        assert_eq!(tools.as_array().unwrap().len(), 3);
        for tool in tools.as_array().unwrap() {
            assert!(tool.get("name").is_some());
            assert!(tool.get("inputSchema").is_some());
        }
    }

    #[test]
    fn distill_html_tool_returns_tree_and_markdown() {
        let out = call_tool("distill_html", &json!({ "html": SAMPLE })).expect("distill_html");
        assert!(out["tree"]["title"] == "T");
        assert!(out["markdown"].as_str().unwrap().contains("Hello"));
    }

    #[test]
    fn list_actions_tool_lists_interactives() {
        let out = call_tool("list_actions", &json!({ "html": SAMPLE })).expect("list_actions");
        assert_eq!(out["count"], 2);
    }

    #[test]
    fn capped_line_reader_bounds_a_huge_line() {
        use std::io::Cursor;
        let mut data = vec![b'x'; MAX_LINE_BYTES + 100];
        data.push(b'\n');
        data.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
        let mut cur = Cursor::new(data);
        assert!(matches!(
            read_capped_line(&mut cur).unwrap(),
            CappedLine::TooLong
        ));
        // Drain the rest of the over-long line, then the next request
        // must still read fine — the server stays alive.
        assert!(drain_to_newline(&mut cur));
        match read_capped_line(&mut cur).unwrap() {
            CappedLine::Ok(buf) => {
                assert_eq!(buf, b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n");
            }
            other => panic!("expected Ok line, got {other:?}"),
        }
    }
}
