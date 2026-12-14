//! Distill static HTML into an action tree + Markdown.
//!
//! Input is HTML the user or agent **already obtained legally** — a local
//! file or stdin. This tool never fetches anything and contains no network
//! code at all: there is nothing here that can bypass an anti-bot system,
//! solve a CAPTCHA, or rotate a proxy, because there is no fetching to
//! bypass with. It respects the page as given: it does not execute
//! JavaScript, does not render JS-only pages (that is Playwright's job,
//! and the README says so), and does not touch content behind a login.
//!
//! The distiller is deterministic: same input, same output. The action
//! tree is a compact JSON tree of interactive + structural elements
//! (links, buttons, inputs, headings, landmarks) with accessible names,
//! in the style of a Playwright accessibility snapshot — but produced
//! offline from static HTML, with no browser and no cloud.

use scraper::{ElementRef, Html, Node, Selector};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Maximum HTML input size (50 MiB, same cap family as the sibling tools).
pub const MAX_INPUT_BYTES: u64 = 50 * 1024 * 1024;
/// Maximum DOM depth walked. Deeper subtrees are skipped (counted in stats).
pub const MAX_DEPTH: usize = 256;
/// Maximum characters kept in one `text` field.
pub const MAX_TEXT_CHARS: usize = 500;
/// Maximum characters kept in one `name` field.
pub const MAX_NAME_CHARS: usize = 200;
/// Characters kept per text field after budget truncation (pass A).
const BUDGET_TEXT_CHARS: usize = 120;
/// Characters kept per name field after budget truncation (pass A).
const BUDGET_NAME_CHARS: usize = 80;
/// Maximum characters of Markdown output.
pub const MAX_MARKDOWN_CHARS: usize = 200_000;

/// What the `distill` command produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Tree,
    Markdown,
    Both,
}

/// One node of the action tree.
#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeNode>,
}

/// The distilled action tree.
#[derive(Debug, Clone, Serialize)]
pub struct ActionTree {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    pub children: Vec<TreeNode>,
    pub stats: Stats,
}

/// Measured facts about one distillation run.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Stats {
    pub input_bytes: usize,
    pub input_chars: usize,
    pub input_tokens: usize,
    pub elements_total: usize,
    pub nodes_kept: usize,
    pub links: usize,
    pub buttons: usize,
    pub inputs: usize,
    pub images: usize,
    pub headings: usize,
    pub deep_nodes_skipped: usize,
    pub tree_tokens: usize,
    pub markdown_tokens: usize,
}

/// What the token budget did, when one was set.
#[derive(Debug, Clone, Serialize)]
pub struct BudgetReport {
    pub requested_tokens: usize,
    pub output_tokens: usize,
    pub dropped_nodes: usize,
    pub dropped_chars: usize,
    pub truncated_fields: usize,
}

/// Result of one `distill` run.
#[derive(Debug)]
pub struct DistillOutput {
    pub tree: Option<ActionTree>,
    pub markdown: Option<String>,
    pub budget: Option<BudgetReport>,
    pub stats: Stats,
    /// True when the tree came out empty and Markdown was used instead.
    pub fell_back_to_markdown: bool,
}

/// Options for one `distill` run.
pub struct DistillOptions {
    pub format: OutputFormat,
    pub budget_tokens: Option<usize>,
}

fn approx_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

/// Collapse whitespace runs to single spaces and trim.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_ws = true; // trims leading whitespace too
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_ws {
                out.push(' ');
                last_ws = true;
            }
        } else {
            out.push(ch);
            last_ws = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Truncate to `max` chars (char boundary), appending "…" when cut.
/// Returns (text, was_truncated).
fn truncate(s: &str, max: usize) -> (String, bool) {
    if s.chars().count() <= max {
        return (s.to_string(), false);
    }
    let cut: String = s.chars().take(max).collect();
    (format!("{cut}…"), true)
}

/// Context shared by one distillation walk.
struct Ctx {
    blocks: HashSet<(String, String)>,
    /// id -> cleaned text (first 200 chars) of the element with that id,
    /// for `aria-labelledby` resolution.
    id_text: HashMap<String, String>,
    /// id -> label text, from `<label for="id">`.
    label_for: HashMap<String, String>,
    stats: Stats,
    truncated_fields: usize,
}

/// Tags that are never walked (their subtrees are dropped entirely).
fn is_pruned(tag: &str, el: &scraper::node::Element) -> bool {
    static_excluded(tag) || hidden(el)
}
fn static_excluded(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "noscript"
            | "template"
            | "svg"
            | "head"
            | "link"
            | "meta"
            | "iframe"
            | "object"
            | "embed"
            | "video"
            | "audio"
            | "canvas"
            | "map"
            | "area"
            | "hr"
            | "br"
            | "wbr"
    )
}
fn hidden(el: &scraper::node::Element) -> bool {
    let tag = el.name();
    el.attr("hidden").is_some()
        || el
            .attr("aria-hidden")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
        || el
            .attr("style")
            .map(|s| {
                s.split(';').any(|decl| {
                    let Some((property, value)) = decl.split_once(':') else {
                        return false;
                    };
                    let value = value.split('!').next().unwrap_or("").trim();
                    (property.trim().eq_ignore_ascii_case("display")
                        && value.eq_ignore_ascii_case("none"))
                        || (property.trim().eq_ignore_ascii_case("visibility")
                            && (value.eq_ignore_ascii_case("hidden")
                                || value.eq_ignore_ascii_case("collapse")))
                })
            })
            .unwrap_or(false)
        || (tag == "input"
            && el
                .attr("type")
                .map(|t| t.eq_ignore_ascii_case("hidden"))
                .unwrap_or(false))
}

/// ARIA roles we honour when written explicitly on an element.
fn known_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "link"
            | "textbox"
            | "checkbox"
            | "radio"
            | "combobox"
            | "heading"
            | "navigation"
            | "main"
            | "banner"
            | "contentinfo"
            | "form"
            | "list"
            | "listitem"
            | "table"
            | "row"
            | "cell"
            | "img"
            | "search"
            | "complementary"
            | "region"
            | "tab"
            | "menu"
            | "menuitem"
            | "dialog"
            | "alert"
            | "progressbar"
            | "slider"
            | "spinbutton"
            | "switch"
            | "tree"
            | "grid"
            | "treegrid"
    )
}

/// Text for accessible names and link captions. A raw descendant-text
/// iterator would reintroduce pruned labels, icons and script bodies.
fn caption_text(el: &ElementRef) -> String {
    caption(el, &HashSet::new(), false)
}
// Collapse HTML spacing, not author-supplied non-breaking spaces.
fn label_text(raw: &str) -> String {
    raw.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

// Narrow spacing hint, not a CSS engine: only literal ".class > tag"
// selectors with display:block/inline-block, no imports or generated content.
fn block_rules(doc: &Html) -> HashSet<(String, String)> {
    let mut rules = HashSet::new();
    for style in doc.select(&Selector::parse("style").unwrap()).take(16) {
        if style.attr("media").is_some() || style.attr("disabled").is_some() {
            continue;
        }
        for text in style.text() {
            if text.len() > 65536 || text.contains('@') {
                continue;
            }
            for rule in text.split('}').take(256) {
                let Some((selector, body)) = rule.split_once('{') else {
                    continue;
                };
                let Some((class, tag)) = selector
                    .trim()
                    .strip_prefix('.')
                    .and_then(|s| s.split_once('>'))
                else {
                    continue;
                };
                let (class, tag) = (class.trim(), tag.trim());
                if [class, tag].iter().any(|t| {
                    t.is_empty()
                        || t.len() > 64
                        || !t
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                }) {
                    continue;
                }
                let k = (class.to_string(), tag.to_ascii_lowercase());
                if let Some(block) = display_block(body) {
                    if block {
                        rules.insert(k);
                    } else {
                        rules.remove(&k);
                    }
                }
            }
        }
    }
    rules
}
fn display_block(s: &str) -> Option<bool> {
    s.split(';').rev().find_map(|part| {
        let (k, v) = part.split_once(':')?;
        if !k.trim().eq_ignore_ascii_case("display") {
            return None;
        }
        let value = v.split('!').next()?.trim();
        Some(value.eq_ignore_ascii_case("block") || value.eq_ignore_ascii_case("inline-block"))
    })
}
fn caption(el: &ElementRef, rules: &HashSet<(String, String)>, include_hidden: bool) -> String {
    fn collect(
        el: &ElementRef,
        out: &mut String,
        depth: usize,
        rules: &HashSet<(String, String)>,
        include_hidden: bool,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        for child in el.children() {
            if let Node::Text(text) = child.value() {
                out.push_str(&text.text);
            } else if let Some(elem) = ElementRef::wrap(child) {
                let tag = elem.value().name();
                if tag == "br" {
                    out.push(' ');
                } else if !static_excluded(tag) && (include_hidden || !hidden(elem.value())) {
                    match tag {
                        // Do not turn field contents or option lists into a label.
                        "textarea" | "select" | "input" => (),
                        "img" => {
                            if let Some(alt) = elem.attr("alt") {
                                out.push(' ');
                                out.push_str(alt);
                                out.push(' ');
                            }
                        }
                        _ => {
                            let separated = elem
                                .attr("style")
                                .and_then(display_block)
                                .unwrap_or_else(|| {
                                    !rules.is_empty()
                                        && el.value().classes().take(32).any(|c| {
                                            c.len() <= 64
                                                && tag.len() <= 64
                                                && rules.contains(&(c.to_string(), tag.to_string()))
                                        })
                                });
                            if separated {
                                out.push(' ')
                            }
                            collect(&elem, out, depth + 1, rules, include_hidden);
                            if separated {
                                out.push(' ')
                            }
                        }
                    }
                }
            }
        }
    }
    let mut text = String::new();
    collect(el, &mut text, 0, rules, include_hidden);
    label_text(&text)
}

/// A bounded static subset of the accessible-name algorithm. A text
/// reference takes priority over aria-label. Ignore repeated references.
fn accessible_name(el: &ElementRef, ctx: &Ctx) -> Option<String> {
    if let Some(ids) = el.attr("aria-labelledby") {
        let mut seen = HashSet::new();
        let mut parts = Vec::new();
        for id in ids.split_whitespace() {
            if let Some(text) = ctx.id_text.get(id) {
                if !text.is_empty() && seen.insert(id) {
                    parts.push(text.as_str());
                    if parts.len() >= MAX_NAME_CHARS {
                        break;
                    }
                }
            }
        }
        if !parts.is_empty() {
            return Some(truncate(&parts.join(" "), MAX_NAME_CHARS).0);
        }
    }
    if let Some(name) = name_attr(el, "aria-label") {
        return Some(name);
    }
    if !matches!(
        el.value().name(),
        "input" | "textarea" | "button" | "select"
    ) {
        return None;
    }
    if let Some(id) = el.value().id() {
        if let Some(label) = ctx.label_for.get(id) {
            return Some(label.clone());
        }
    }
    for parent in el.ancestors().filter_map(ElementRef::wrap).take(MAX_DEPTH) {
        if parent.value().name() == "label" {
            // An explicit association is resolved by the pre-pass, never
            // implicitly assign a different control's label to this one.
            if parent.attr("for").is_none() {
                let text = caption(&parent, &ctx.blocks, false);
                if !text.is_empty() {
                    return Some(truncate(&text, MAX_NAME_CHARS).0);
                }
            }
            break;
        }
    }
    None
}

fn name_attr(el: &ElementRef, key: &str) -> Option<String> {
    let text = label_text(el.attr(key)?);
    (!text.is_empty()).then(|| truncate(&text, MAX_NAME_CHARS).0)
}

/// Own text of an element (all descendant text, whitespace-collapsed),
/// truncated to `max` chars.
fn own_text(el: &ElementRef, max: usize, ctx: &mut Ctx) -> Option<String> {
    let t = caption(&el, &ctx.blocks, false);
    if t.is_empty() {
        return None;
    }
    let (t, trunc) = truncate(&t, max);
    if trunc {
        ctx.truncated_fields += 1;
    }
    Some(t)
}

/// Build one output node for an element, or return None when the element
/// is transparent (its children attach to the nearest kept ancestor).
/// `children` are attached by the caller after this returns.
fn map_element(el: &ElementRef, ctx: &mut Ctx) -> Option<TreeNode> {
    let tag = el.value().name();
    let mut node = TreeNode {
        role: String::new(),
        name: None,
        tag: tag.to_string(),
        href: None,
        text: None,
        level: None,
        input_type: None,
        placeholder: None,
        options: None,
        children: Vec::new(),
    };

    // An explicit ARIA role wins when we know it.
    if let Some(role) = el.attr("role").map(|r| r.trim().to_ascii_lowercase()) {
        if known_role(&role) {
            node.role = role;
            node.name = accessible_name(el, ctx)
                .or_else(|| match tag {
                    "textarea" | "select" | "input" => None,
                    _ => own_text(el, MAX_NAME_CHARS, ctx),
                })
                .or_else(|| name_attr(el, "title"));
            if node.role == "heading" {
                node.level = heading_level(tag);
            }
            count_role(&mut ctx.stats, &node.role);
            return Some(node);
        }
    }

    match tag {
        "a" => {
            let Some(href) = el.attr("href") else {
                return None; // anchor without href is not interactive
            };
            node.role = "link".to_string();
            node.name = accessible_name(el, ctx)
                .or_else(|| own_text(el, MAX_NAME_CHARS, ctx))
                .or_else(|| {
                    el.attr("title")
                        .map(|t| clean_text(t))
                        .filter(|t| !t.is_empty())
                });
            let (href, trunc) = truncate(href, MAX_TEXT_CHARS);
            if trunc {
                ctx.truncated_fields += 1;
            }
            node.href = Some(href);
            ctx.stats.links += 1;
        }
        "button" => {
            node.role = "button".to_string();
            node.name = accessible_name(el, ctx)
                .or_else(|| own_text(el, MAX_NAME_CHARS, ctx))
                .or_else(|| name_attr(el, "title"));
            ctx.stats.buttons += 1;
        }
        "input" => {
            let itype = el.attr("type").unwrap_or("text").to_ascii_lowercase();
            match itype.as_str() {
                "checkbox" => node.role = "checkbox".to_string(),
                "radio" => node.role = "radio".to_string(),
                "submit" | "reset" | "button" | "image" => {
                    node.role = "button".to_string();
                    ctx.stats.buttons += 1;
                }
                "range" => node.role = "slider".to_string(),
                _ => node.role = "textbox".to_string(),
            }
            // Entered data is not an accessible name. Only button captions
            // deliberately use the value attribute; image buttons use alt.
            let caption = match itype.as_str() {
                "submit" | "reset" | "button" => el.attr("value"),
                "image" => el.attr("alt"),
                _ => None,
            };
            node.input_type = Some(itype);
            node.name = accessible_name(el, ctx)
                .or_else(|| {
                    caption
                        .map(|v| truncate(&clean_text(v), MAX_NAME_CHARS).0)
                        .filter(|v| !v.is_empty())
                })
                .or_else(|| name_attr(el, "title"))
                .or_else(|| name_attr(el, "placeholder"));
            if let Some(p) = el.attr("placeholder") {
                let p = clean_text(p);
                if !p.is_empty() {
                    node.placeholder = Some(p);
                }
            }
            ctx.stats.inputs += 1;
        }
        "select" => {
            node.role = "combobox".to_string();
            node.name = accessible_name(el, ctx).or_else(|| name_attr(el, "title"));
            let sel = Selector::parse("option").unwrap();
            node.options = Some(el.select(&sel).count());
            ctx.stats.inputs += 1;
        }
        "textarea" => {
            node.role = "textbox".to_string();
            node.input_type = Some("textarea".to_string());
            node.name = accessible_name(el, ctx)
                .or_else(|| name_attr(el, "title"))
                .or_else(|| name_attr(el, "placeholder"));
            if let Some(p) = el.attr("placeholder") {
                let p = clean_text(p);
                if !p.is_empty() {
                    node.placeholder = Some(p);
                }
            }
            ctx.stats.inputs += 1;
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            node.role = "heading".to_string();
            node.level = heading_level(tag);
            node.name = own_text(el, MAX_NAME_CHARS, ctx);
            ctx.stats.headings += 1;
        }
        "img" => {
            let alt = el.attr("alt").unwrap_or("");
            if alt.is_empty() && el.attr("role").is_none() {
                return None; // decorative image
            }
            node.role = "img".to_string();
            node.name = if alt.is_empty() {
                None
            } else {
                let (t, _) = truncate(&clean_text(alt), MAX_NAME_CHARS);
                Some(t)
            };
            ctx.stats.images += 1;
        }
        "nav" => {
            node.role = "navigation".to_string();
            node.name = accessible_name(el, ctx);
        }
        "main" => node.role = "main".to_string(),
        "header" => node.role = "banner".to_string(),
        "footer" => node.role = "contentinfo".to_string(),
        "aside" => {
            node.role = "complementary".to_string();
            node.name = accessible_name(el, ctx);
        }
        "section" | "article" => {
            // Only a labelled section/article becomes a region; the rest
            // is transparent so its content is not buried one level down.
            let Some(name) = accessible_name(el, ctx) else {
                return None;
            };
            node.role = "region".to_string();
            node.name = Some(name);
        }
        "form" => {
            node.role = "form".to_string();
            node.name = accessible_name(el, ctx);
        }
        "ul" | "ol" | "dl" => node.role = "list".to_string(),
        "li" => {
            // Structure only: the link/heading children carry the names;
            // the item's own prose belongs in Markdown, not the tree.
            node.role = "listitem".to_string();
        }
        "table" => {
            node.role = "table".to_string();
            node.name = accessible_name(el, ctx);
        }
        "tr" => node.role = "row".to_string(),
        "td" | "th" => {
            // Structure only — cell prose belongs in Markdown.
            node.role = "cell".to_string();
        }
        // Prose elements are transparent in the tree: their text belongs
        // in the Markdown output, not in the action tree. Keeping full
        // paragraph text here made the tree larger than the raw HTML it
        // was supposed to compress. Links/headings inside still surface
        // through the transparent walk.
        "p" | "blockquote" | "pre" | "dt" | "dd" | "figcaption" | "summary" | "address"
        | "caption" | "legend" => {
            return None;
        }
        _ => return None, // transparent: div, span, body, html, label, ...
    }
    Some(node)
}

fn heading_level(tag: &str) -> Option<u8> {
    tag.strip_prefix('h')?.parse().ok()
}

fn count_role(stats: &mut Stats, role: &str) {
    match role {
        "link" => stats.links += 1,
        "button" => stats.buttons += 1,
        "textbox" | "combobox" | "checkbox" | "radio" | "slider" => stats.inputs += 1,
        "img" => stats.images += 1,
        "heading" => stats.headings += 1,
        _ => {}
    }
}

/// Recursively distill the children of `el` (depth-capped). Returns the
/// output nodes contributed by this subtree.
fn distill_children(el: &ElementRef, ctx: &mut Ctx, depth: usize) -> Vec<TreeNode> {
    let mut out: Vec<TreeNode> = Vec::new();
    for child in el.children() {
        match child.value() {
            Node::Element(_) => {
                let Some(child_el) = ElementRef::wrap(child) else {
                    continue;
                };
                out.extend(distill_element(child_el, ctx, depth));
            }
            Node::Text(_) => {
                // Bare text is prose: it belongs in the Markdown output,
                // never in the action tree. (Keeping it here made the tree
                // larger than the raw HTML it was supposed to compress.)
                continue;
            }
            _ => {}
        }
    }
    out
}

/// Recursively distill one element. Returns the output nodes it
/// contributes (0 for pruned/transparent, 1 for a mapped node whose
/// children are already attached).
fn distill_element(el: ElementRef, ctx: &mut Ctx, depth: usize) -> Vec<TreeNode> {
    if depth > MAX_DEPTH {
        ctx.stats.deep_nodes_skipped += 1;
        return Vec::new();
    }
    ctx.stats.elements_total += 1;
    if is_pruned(el.value().name(), el.value()) {
        return Vec::new();
    }
    let Some(mut node) = map_element(&el, ctx) else {
        // Transparent: contribute the children's nodes directly.
        return distill_children(&el, ctx, depth + 1);
    };
    node.children = distill_children(&el, ctx, depth + 1);
    ctx.stats.nodes_kept += 1;
    vec![node]
}

/// Count the tokens of a serialised tree (chars / 4).
fn tree_tokens(tree: &ActionTree) -> usize {
    serde_json::to_string(tree)
        .map(|s| approx_tokens(s.chars().count()))
        .unwrap_or(0)
}

/// Truncate every `text`/`name` field in the tree to the budget lengths.
fn truncate_fields(node: &mut TreeNode, report: &mut BudgetReport) {
    if let Some(text) = node.text.take() {
        let (t, trunc) = truncate(&text, BUDGET_TEXT_CHARS);
        if trunc {
            report.truncated_fields += 1;
        }
        node.text = Some(t);
    }
    if let Some(name) = node.name.take() {
        let (t, trunc) = truncate(&name, BUDGET_NAME_CHARS);
        if trunc {
            report.truncated_fields += 1;
        }
        node.name = Some(t);
    }
    for child in &mut node.children {
        truncate_fields(child, report);
    }
}

/// Collect the index paths of all leaf nodes, deepest first (ties broken
/// by document order), so pruning is deterministic. A path is the list of
/// child indices from the root's children down to the leaf.
fn leaf_paths(node: &TreeNode, prefix: &mut Vec<usize>, out: &mut Vec<(usize, Vec<usize>)>) {
    for (i, child) in node.children.iter().enumerate() {
        prefix.push(i);
        if child.children.is_empty() {
            out.push((prefix.len(), prefix.clone()));
        } else {
            leaf_paths(child, prefix, out);
        }
        prefix.pop();
    }
}

/// Remove the node at `path` (indices from the root's children). Returns
/// the removed node's estimated token cost (its serialised chars / 4),
/// or 0 when the path no longer exists.
fn remove_at_path(node: &mut TreeNode, path: &[usize]) -> usize {
    if path.is_empty() {
        return 0;
    }
    if path.len() == 1 {
        let idx = path[0];
        if idx >= node.children.len() {
            return 0;
        }
        let removed = node.children.remove(idx);
        return approx_tokens(
            serde_json::to_string(&removed)
                .map(|s| s.chars().count())
                .unwrap_or(0),
        );
    }
    let idx = path[0];
    if idx >= node.children.len() {
        return 0;
    }
    remove_at_path(&mut node.children[idx], &path[1..])
}

/// Drop leaves one at a time, deepest first, until the estimated saving
/// covers `needed_tokens` — never more than needed. Dropping a whole
/// pass of leaves at once (the old behaviour) overshot wildly: a 1,080
/// token tree with a 500 budget came out at 76 tokens with every node
/// gone. With `keep_interactive`, interactive leaves (links, buttons,
/// inputs, headings) are skipped — they are the point of the tree.
/// Only leaves are ever removed, so a later path stays valid after an
/// earlier removal of a sibling leaf (indices of later siblings shift
/// only when an earlier sibling at the same level is removed — handled
/// by re-resolving each path against the live tree and skipping paths
/// that no longer resolve). Returns (nodes dropped, chars dropped).
fn drop_leaves_to_fit(
    tree: &mut ActionTree,
    needed_tokens: usize,
    keep_interactive: bool,
) -> (usize, usize) {
    let mut wrapper = TreeNode {
        role: "root".to_string(),
        name: None,
        tag: "#root".to_string(),
        href: None,
        text: None,
        level: None,
        input_type: None,
        placeholder: None,
        options: None,
        children: std::mem::take(&mut tree.children),
    };
    let mut paths: Vec<(usize, Vec<usize>)> = Vec::new();
    leaf_paths(&wrapper, &mut Vec::new(), &mut paths);
    // Deepest first; document order within a depth (stable, deterministic).
    paths.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut saved = 0usize;
    let mut dropped = (0, 0);
    for (_, path) in paths {
        if saved >= needed_tokens {
            break;
        }
        // Re-resolve the path against the live tree: removing an earlier
        // sibling shifts indices, so a stale path must be skipped.
        let mut cur: &TreeNode = &wrapper;
        let mut ok = true;
        for &i in &path {
            if i >= cur.children.len() {
                ok = false;
                break;
            }
            cur = &cur.children[i];
        }
        if !ok || !cur.children.is_empty() {
            continue;
        }
        if keep_interactive
            && matches!(
                cur.role.as_str(),
                "link"
                    | "button"
                    | "textbox"
                    | "combobox"
                    | "checkbox"
                    | "radio"
                    | "slider"
                    | "heading"
            )
        {
            continue;
        }
        let chars = cur.text.as_ref().map(|t| t.chars().count()).unwrap_or(0)
            + cur.name.as_ref().map(|t| t.chars().count()).unwrap_or(0);
        let tokens = remove_at_path(&mut wrapper, &path);
        if tokens == 0 {
            continue;
        }
        saved += tokens;
        dropped.0 += 1;
        dropped.1 += chars;
    }
    tree.children = std::mem::take(&mut wrapper.children);
    dropped
}

/// Drop a whole subtree whose root role is in `roles`. Returns true if
/// anything was dropped.
fn drop_subtree_by_role(node: &mut TreeNode, roles: &[&str]) -> bool {
    let before = node.children.len();
    node.children.retain(|c| !roles.contains(&c.role.as_str()));
    if node.children.len() != before {
        return true;
    }
    for child in &mut node.children {
        if drop_subtree_by_role(child, roles) {
            return true;
        }
    }
    false
}

/// Count nodes in a subtree (for the budget report).
fn count_nodes(node: &TreeNode) -> usize {
    1 + node.children.iter().map(count_nodes).sum::<usize>()
}

/// Prune the tree to `budget_tokens`. Deterministic order: (A) truncate
/// long fields, (B) drop droppable leaves deepest-first, (C) drop whole
/// low-priority subtrees (footer, header, aside).
fn prune_tree(tree: &mut ActionTree, budget_tokens: usize) -> BudgetReport {
    let mut report = BudgetReport {
        requested_tokens: budget_tokens,
        output_tokens: tree_tokens(tree),
        dropped_nodes: 0,
        dropped_chars: 0,
        truncated_fields: 0,
    };
    if report.output_tokens <= budget_tokens {
        return report;
    }
    // Pass A: truncate fields.
    let mut root = TreeNode {
        role: "root".to_string(),
        name: None,
        tag: "#root".to_string(),
        href: None,
        text: None,
        level: None,
        input_type: None,
        placeholder: None,
        options: None,
        children: std::mem::take(&mut tree.children),
    };
    truncate_fields(&mut root, &mut report);
    tree.children = std::mem::take(&mut root.children);
    report.output_tokens = tree_tokens(tree);
    if report.output_tokens <= budget_tokens {
        return report;
    }
    // Pass B: drop leaves one at a time, deepest first, only until the
    // budget is met. First keep the interactive leaves (links/buttons/
    // inputs/headings); only if still over budget, drop those too — a
    // budget that cannot be met would be a lie in the report. Each tier
    // re-measures after its drops and repeats with a fresh leaf list:
    // dropping a link leaves an empty list-item behind, and that empty
    // shell is itself a leaf worth dropping on the next round.
    for keep_interactive in [true, false] {
        loop {
            if report.output_tokens <= budget_tokens {
                break;
            }
            let needed = report.output_tokens - budget_tokens;
            let (d, c) = drop_leaves_to_fit(tree, needed, keep_interactive);
            report.dropped_nodes += d;
            report.dropped_chars += c;
            report.output_tokens = tree_tokens(tree);
            if d == 0 {
                break;
            }
        }
        if report.output_tokens <= budget_tokens {
            return report;
        }
    }
    // Pass C: drop low-priority subtrees.
    while report.output_tokens > budget_tokens {
        let mut wrapper = TreeNode {
            role: "root".to_string(),
            name: None,
            tag: "#root".to_string(),
            href: None,
            text: None,
            level: None,
            input_type: None,
            placeholder: None,
            options: None,
            children: std::mem::take(&mut tree.children),
        };
        if !drop_subtree_by_role(&mut wrapper, &["contentinfo", "banner", "complementary"]) {
            tree.children = std::mem::take(&mut wrapper.children);
            break;
        }
        tree.children = std::mem::take(&mut wrapper.children);
        report.output_tokens = tree_tokens(tree);
    }
    report
}

/// Maximum HTML nesting depth accepted. `Html::parse_document`
/// (html5ever) is quadratic-or-worse on deeply nested input: 100k nested
/// `<div>`s (a 1.1 MB file) took 27 s to parse, with no stack overflow
/// and no error — a plain denial-of-service on any input the tool is
/// asked to distill. The tree walk itself caps at `MAX_DEPTH` (256), so
/// anything deeper than 512 levels can never contribute to the output
/// anyway; refuse it up front with a clear error instead of burning CPU.
/// The scan is a small tag state machine (quotes inside tags, comments,
/// and raw-text elements script/style/title/textarea are handled), so
/// `<div>` inside an attribute value or a script string does not count.
pub const MAX_HTML_DEPTH: usize = 512;

/// Void elements: never increase depth, never need a close tag.
fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Raw-text elements: their content is text until the matching close tag.
fn is_raw_text(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "title" | "textarea")
}

fn check_html_depth(html: &str) -> Result<(), String> {
    let b = html.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut raw: Option<String> = None; // tag whose raw text we are skipping
    while i < b.len() {
        if let Some(tag) = &raw {
            // Skip raw text until `</tag` (case-insensitive).
            if b[i] == b'<'
                && i + 1 < b.len()
                && b[i + 1] == b'/'
                && html[i + 2..].len() >= tag.len()
                && html[i + 2..i + 2 + tag.len()].eq_ignore_ascii_case(tag)
            {
                raw = None;
                // Fall through and parse the close tag normally.
            } else {
                i += 1;
                continue;
            }
        }
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        // Comment: <!-- ... -->
        if html[i..].starts_with("<!--") {
            match html[i + 4..].find("-->") {
                Some(end) => {
                    i += 4 + end + 3;
                    continue;
                }
                None => break, // unterminated comment: rest is comment
            }
        }
        // Doctype / processing instruction / bogus comment: skip to '>'.
        if i + 1 < b.len() && (b[i + 1] == b'!' || b[i + 1] == b'?') {
            match html[i..].find('>') {
                Some(end) => {
                    i += end + 1;
                    continue;
                }
                None => break,
            }
        }
        // A tag: parse `<` [/] name ... `>` respecting quotes.
        let mut j = i + 1;
        let closing = j < b.len() && b[j] == b'/';
        if closing {
            j += 1;
        }
        let name_start = j;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'-' || b[j] == b':') {
            j += 1;
        }
        if j == name_start {
            i += 1; // not a tag, e.g. `< 3` in text
            continue;
        }
        let tag = html[name_start..j].to_ascii_lowercase();
        // Scan to '>', respecting single/double quotes, to find self-close.
        let mut self_close = false;
        let mut quote: Option<u8> = None;
        while j < b.len() {
            match (quote, b[j]) {
                (None, b'"') | (None, b'\'') => quote = Some(b[j]),
                (Some(q), c) if c == q => quote = None,
                (None, b'>') => break,
                (None, b'/') if j + 1 < b.len() && b[j + 1] == b'>' => {
                    self_close = true;
                }
                _ => {}
            }
            j += 1;
        }
        if j >= b.len() {
            break; // unterminated tag: stop
        }
        if closing {
            depth = depth.saturating_sub(1);
        } else if !self_close && !is_void(&tag) {
            depth += 1;
            if depth > max_depth {
                max_depth = depth;
                if max_depth > MAX_HTML_DEPTH {
                    return Err(format!(
                        "input nesting exceeds the {MAX_HTML_DEPTH} level cap (deeply-nested document); refusing to parse"
                    ));
                }
            }
            if is_raw_text(&tag) {
                raw = Some(tag);
            }
        }
        i = j + 1;
    }
    Ok(())
}

/// Parse HTML and build the action tree (no budget applied yet).
pub fn parse_tree(html: &str) -> Result<(ActionTree, HashSet<String>), String> {
    check_html_depth(html)?;
    let doc = Html::parse_document(html);
    let mut ctx = Ctx {
        blocks: block_rules(&doc),
        id_text: HashMap::new(),
        label_for: HashMap::new(),
        stats: Stats {
            input_bytes: html.len(),
            input_chars: html.chars().count(),
            input_tokens: approx_tokens(html.chars().count()),
            ..Default::default()
        },
        truncated_fields: 0,
    };

    // Pre-pass 1: label[for] -> label text.
    if let Ok(sel) = Selector::parse("label") {
        for el in doc.select(&sel) {
            if let Some(for_id) = el.attr("for") {
                let t = caption(&el, &ctx.blocks, false);
                if !t.is_empty() {
                    let label = ctx.label_for.entry(for_id.to_string()).or_default();
                    if label.chars().count() < MAX_NAME_CHARS {
                        if !label.is_empty() {
                            label.push(' ');
                        }
                        label.push_str(&t);
                        *label = truncate(label, MAX_NAME_CHARS).0;
                    }
                }
            }
        }
    }
    // Pre-pass 2: id -> element text (for aria-labelledby) + duplicate ids.
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut duplicate_ids: HashSet<String> = HashSet::new();
    if let Ok(sel) = Selector::parse("[id]") {
        for el in doc.select(&sel) {
            if let Some(id) = el.value().id() {
                if !seen_ids.insert(id.to_string()) {
                    duplicate_ids.insert(id.to_string());
                }
                // Do not expose a textarea's initial contents via an ID reference.
                if !matches!(
                    el.value().name(),
                    "textarea" | "select" | "script" | "style"
                ) {
                    let text = if el.value().name() == "input" {
                        // A checkbox/radio may be named by a label, never by its value.
                        if el.attr("type").is_some_and(|v| {
                            v.eq_ignore_ascii_case("checkbox") || v.eq_ignore_ascii_case("radio")
                        }) {
                            name_attr(&el, "aria-label")
                                .or_else(|| ctx.label_for.get(id).cloned())
                                .unwrap_or_default()
                        } else {
                            String::new()
                        }
                    } else if static_excluded(el.value().name()) {
                        String::new()
                    } else {
                        truncate(
                            &caption(&el, &ctx.blocks, hidden(el.value())),
                            MAX_NAME_CHARS,
                        )
                        .0
                    };
                    ctx.id_text.entry(id.to_string()).or_insert(text);
                }
            }
        }
    }

    // Metadata.
    let title = doc
        .select(&Selector::parse("title").unwrap())
        .next()
        .map(|el| clean_text(&el.text().collect::<String>()))
        .filter(|t| !t.is_empty());
    let lang = doc
        .root_element()
        .select(&Selector::parse("html").unwrap())
        .next()
        .and_then(|_| None::<String>)
        .or_else(|| {
            doc.select(&Selector::parse("html").unwrap())
                .next()
                .and_then(|el| el.attr("lang").map(|s| s.to_string()))
        });

    let root = doc.root_element();
    let children = distill_children(&root, &mut ctx, 0);
    let mut stats = ctx.stats;
    stats.tree_tokens = 0; // filled in by the caller after serialisation
    let tree = ActionTree {
        title,
        lang,
        children,
        stats,
    };
    Ok((tree, duplicate_ids))
}

/// Distill HTML per `opts`. When the tree comes out empty (nothing
/// distillable — e.g. a JS-only shell), fall back to Markdown instead of
/// returning an empty tree.
pub fn distill_html(html: &str, opts: &DistillOptions) -> Result<DistillOutput, String> {
    let (mut tree, _) = parse_tree(html)?;
    let empty = tree.children.is_empty();
    let mut budget = None;
    let mut fell_back = false;

    let mut markdown: Option<String> = None;
    if matches!(opts.format, OutputFormat::Markdown | OutputFormat::Both) || empty {
        let md = extract_markdown(html)?;
        tree.stats.markdown_tokens = approx_tokens(md.chars().count());
        markdown = Some(md);
    }
    if empty && matches!(opts.format, OutputFormat::Tree) {
        fell_back = true;
    }
    if empty {
        // Tree is empty: the caller gets Markdown (or an error when the
        // Markdown is empty too — a JS shell or an empty file).
        let md = markdown.clone().unwrap_or_default();
        if md.trim().is_empty() {
            return Err(
                "no distillable content found (page may be JS-rendered, empty, or only scripts/styles)"
                    .to_string(),
            );
        }
        let mut out = DistillOutput {
            tree: None,
            markdown: Some(md),
            budget: None,
            stats: tree.stats,
            fell_back_to_markdown: true,
        };
        out.stats.tree_tokens = 0;
        return Ok(out);
    }

    // Non-empty tree: apply the budget, then finalise stats.
    if let Some(budget_tokens) = opts.budget_tokens {
        let report = prune_tree(&mut tree, budget_tokens);
        budget = Some(report);
    }
    tree.stats.tree_tokens = tree_tokens(&tree);
    tree.stats.nodes_kept = tree.children.iter().map(|n| count_nodes(n)).sum::<usize>();

    let tree_out = match opts.format {
        OutputFormat::Markdown => None,
        _ => Some(tree),
    };
    let md_out = match opts.format {
        OutputFormat::Tree => None,
        _ => markdown,
    };
    // Stats were finalised on `tree` above; capture them before moving it.
    let stats = tree_out
        .as_ref()
        .map(|t| t.stats.clone())
        .unwrap_or_else(|| Stats {
            input_bytes: html.len(),
            input_chars: html.chars().count(),
            input_tokens: approx_tokens(html.chars().count()),
            markdown_tokens: md_out
                .as_ref()
                .map(|m| approx_tokens(m.chars().count()))
                .unwrap_or(0),
            ..Default::default()
        });
    Ok(DistillOutput {
        tree: tree_out,
        markdown: md_out,
        budget,
        stats,
        fell_back_to_markdown: fell_back,
    })
}

/// Extract the main content of the page as Markdown.
///
/// Heuristic (Readability-lite, deterministic): score candidate containers
/// (article / main / section / div) by text length minus twice the link
/// text length, with bonuses for article/main and content-ish id/class,
/// penalties for comment/sidebar/footer/nav markers. Convert the best
/// container to Markdown; fall back to <body> when nothing scores.
pub fn extract_markdown(html: &str) -> Result<String, String> {
    check_html_depth(html)?;
    let doc = Html::parse_document(html);
    let best = best_container(&doc);
    let mut lines: Vec<String> = Vec::new();
    if let Some(el) = best {
        md_blocks(&el, &mut lines, 0);
    } else if let Some(body) = doc.select(&Selector::parse("body").unwrap()).next() {
        md_blocks(&body, &mut lines, 0);
    }
    let mut out = lines.join("\n");
    // Collapse 3+ blank lines into 2.
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    let out = out.trim().to_string();
    if out.chars().count() > MAX_MARKDOWN_CHARS {
        let cut: String = out.chars().take(MAX_MARKDOWN_CHARS).collect();
        Ok(format!(
            "{cut}\n\n<!-- truncated at {MAX_MARKDOWN_CHARS} chars -->"
        ))
    } else {
        Ok(out)
    }
}

/// Pick the container most likely to hold the main content.
fn best_container<'a>(doc: &'a Html) -> Option<ElementRef<'a>> {
    let sel = Selector::parse("article, main, section, div").unwrap();
    let a_sel = Selector::parse("a").unwrap();
    let mut best: Option<(i64, ElementRef)> = None;
    for el in doc.select(&sel) {
        let tag = el.value().name();
        let text: String = el.text().collect();
        let text_len = clean_text(&text).chars().count() as i64;
        if text_len < 100 {
            continue;
        }
        let mut link_len: i64 = 0;
        for a in el.select(&a_sel) {
            link_len += clean_text(&a.text().collect::<String>()).chars().count() as i64;
        }
        let mut score = text_len - 2 * link_len;
        match tag {
            "article" | "main" => score += 100,
            "section" => score += 20,
            _ => {}
        }
        let id_class = format!(
            "{} {}",
            el.attr("id").unwrap_or(""),
            el.attr("class").unwrap_or("")
        )
        .to_ascii_lowercase();
        for marker in ["content", "article", "post", "entry", "main", "body"] {
            if id_class.contains(marker) {
                score += 50;
                break;
            }
        }
        for marker in [
            "comment", "sidebar", "footer", "nav", "menu", "ad-", "popup",
        ] {
            if id_class.contains(marker) {
                score -= 100;
                break;
            }
        }
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, el));
        }
    }
    best.map(|(_, el)| el)
}

/// True when an href is safe to emit as a Markdown link: http/https,
/// protocol-relative, relative, anchor-only, or mailto. Anything else —
/// notably `javascript:`, `data:`, `vbscript:` — is rendered as plain
/// text instead, so a hostile href cannot survive into Markdown output
/// where a renderer might execute it on click.
fn is_safe_link_href(href: &str) -> bool {
    let h = href.trim_start();
    if h.starts_with('#') || h.starts_with('/') || h.starts_with("./") || h.starts_with("../") {
        return true;
    }
    let lower = h.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return true;
    }
    // No scheme at all (relative link like `page.html` or `?q=1`).
    !lower.contains(':')
}

/// Inline Markdown for the text content of an element: links become
/// [text](href), strong/b become **, em/i become *, code becomes `.
fn inline_md(el: &ElementRef) -> String {
    let mut out = String::new();
    inline_into(el, &mut out, 0);
    clean_text(&out)
}

fn inline_into(el: &ElementRef, out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in el.children() {
        match child.value() {
            Node::Text(t) => {
                out.push_str(&t.text);
            }
            Node::Element(_) => {
                let Some(child_el) = ElementRef::wrap(child) else {
                    continue;
                };
                // Hidden / script / style content never reaches Markdown.
                if is_pruned(child_el.value().name(), child_el.value()) {
                    continue;
                }
                let tag = child_el.value().name();
                match tag {
                    "a" => {
                        let text = caption_text(&child_el);
                        if text.is_empty() {
                            continue;
                        }
                        match child_el.attr("href") {
                            Some(href) if !href.trim().is_empty() => {
                                // Only link-safe schemes become Markdown
                                // links. A `javascript:` / `data:` / `vbscript:`
                                // href in the source page would otherwise
                                // survive into the Markdown output, where a
                                // renderer could execute it on click. Those
                                // links still appear in the action tree as
                                // data — the agent can see them — but the
                                // Markdown keeps just the text.
                                if is_safe_link_href(href) {
                                    out.push_str(&format!("[{text}]({href})"));
                                } else {
                                    out.push_str(&text);
                                }
                            }
                            _ => out.push_str(&text),
                        }
                    }
                    "strong" | "b" => {
                        let mut inner = String::new();
                        inline_into(&child_el, &mut inner, depth + 1);
                        let inner = clean_text(&inner);
                        if !inner.is_empty() {
                            out.push_str(&format!("**{inner}**"));
                        }
                    }
                    "em" | "i" => {
                        let mut inner = String::new();
                        inline_into(&child_el, &mut inner, depth + 1);
                        let inner = clean_text(&inner);
                        if !inner.is_empty() {
                            out.push_str(&format!("*{inner}*"));
                        }
                    }
                    "code" => {
                        let mut inner = String::new();
                        inline_into(&child_el, &mut inner, depth + 1);
                        let inner = clean_text(&inner);
                        if !inner.is_empty() {
                            out.push_str(&format!("`{inner}`"));
                        }
                    }
                    "br" => out.push('\n'),
                    "script" | "style" | "noscript" | "svg" | "img" => {}
                    _ => inline_into(&child_el, out, depth + 1),
                }
            }
            _ => {}
        }
    }
}

/// Convert one element's block-level content to Markdown lines.
fn md_blocks(el: &ElementRef, lines: &mut Vec<String>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    // Hidden / script / style content never reaches Markdown either.
    if is_pruned(el.value().name(), el.value()) {
        return;
    }
    let tag = el.value().name();
    match tag {
        "script" | "style" | "noscript" | "template" | "svg" | "nav" | "aside" | "footer"
        | "header" | "form" | "iframe" | "object" | "embed" | "video" | "audio" => {}
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = heading_level(tag).unwrap_or(1) as usize;
            let text = inline_md(el);
            if !text.is_empty() {
                lines.push(format!("{} {text}", "#".repeat(level)));
                lines.push(String::new());
            }
        }
        "p" | "blockquote" | "figcaption" | "address" => {
            let text = inline_md(el);
            if !text.is_empty() {
                if tag == "blockquote" {
                    for line in text.lines() {
                        lines.push(format!("> {line}"));
                    }
                } else {
                    lines.push(text);
                }
                lines.push(String::new());
            }
        }
        "pre" => {
            let text = el.text().collect::<String>();
            let text = text.trim_matches('\n');
            if !text.trim().is_empty() {
                lines.push("```".to_string());
                lines.push(text.to_string());
                lines.push("```".to_string());
                lines.push(String::new());
            }
        }
        "ul" | "ol" => {
            let ordered = tag == "ol";
            let mut i = 0;
            for child in el.children() {
                if let Node::Element(_) = child.value() {
                    if let Some(li) = ElementRef::wrap(child) {
                        if li.value().name() == "li" {
                            i += 1;
                            let text = inline_md(&li);
                            if !text.is_empty() {
                                if ordered {
                                    lines.push(format!("{i}. {text}"));
                                } else {
                                    lines.push(format!("- {text}"));
                                }
                            }
                            // Nested lists inside the item.
                            for sub in li.children() {
                                if let Node::Element(_) = sub.value() {
                                    if let Some(sub_el) = ElementRef::wrap(sub) {
                                        if matches!(sub_el.value().name(), "ul" | "ol") {
                                            md_blocks(&sub_el, lines, depth + 1);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if i > 0 {
                lines.push(String::new());
            }
        }
        "li" => {
            // A bare <li> outside a list (should not happen after the
            // list branch, but be safe).
            let text = inline_md(el);
            if !text.is_empty() {
                lines.push(format!("- {text}"));
                lines.push(String::new());
            }
        }
        "table" => {
            let mut rows: Vec<Vec<String>> = Vec::new();
            let tr_sel = Selector::parse("tr").unwrap();
            for tr in el.select(&tr_sel) {
                let mut cells: Vec<String> = Vec::new();
                for cell in tr.children() {
                    if let Node::Element(_) = cell.value() {
                        if let Some(c) = ElementRef::wrap(cell) {
                            if matches!(c.value().name(), "td" | "th") {
                                cells.push(inline_md(&c).replace('|', "\\|"));
                            }
                        }
                    }
                }
                if !cells.is_empty() {
                    rows.push(cells);
                }
            }
            if !rows.is_empty() {
                lines.push(format!("| {} |", rows[0].join(" | ")));
                lines.push(format!(
                    "|{}|",
                    rows[0].iter().map(|_| "---").collect::<Vec<_>>().join("|")
                ));
                for row in rows.iter().skip(1) {
                    lines.push(format!("| {} |", row.join(" | ")));
                }
                lines.push(String::new());
            }
        }
        "hr" => {
            lines.push("---".to_string());
            lines.push(String::new());
        }
        "img" => {
            if let Some(alt) = el.attr("alt") {
                if !alt.trim().is_empty() {
                    let src = el.attr("src").unwrap_or("");
                    lines.push(format!("![{}]({src})", clean_text(alt)));
                    lines.push(String::new());
                }
            }
        }
        _ => {
            for child in el.children() {
                if let Node::Element(_) = child.value() {
                    if let Some(child_el) = ElementRef::wrap(child) {
                        md_blocks(&child_el, lines, depth + 1);
                    }
                }
            }
        }
    }
}

/// Flat list of interactive elements, for agents that only need "what can
/// I click / type into here".
#[derive(Debug, Clone, Serialize)]
pub struct ActionItem {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

pub fn list_actions(html: &str) -> Result<Vec<ActionItem>, String> {
    let (tree, _) = parse_tree(html)?;
    let mut out = Vec::new();
    collect_actions(&tree.children, &mut out);
    Ok(out)
}

fn collect_actions(nodes: &[TreeNode], out: &mut Vec<ActionItem>) {
    for n in nodes {
        if matches!(
            n.role.as_str(),
            "link" | "button" | "textbox" | "checkbox" | "radio" | "combobox" | "slider"
        ) {
            out.push(ActionItem {
                role: n.role.clone(),
                name: n.name.clone(),
                tag: n.tag.clone(),
                href: n.href.clone(),
            });
        }
        collect_actions(&n.children, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = r#"<!doctype html><html lang="en"><head><title>Test Page</title></head>
<body><nav><a href="/home">Home</a><a href="/docs">Docs</a></nav>
<main><h1>Hello World</h1><p>This is a <a href="/more">link</a> inside text.</p>
<form><label for="q">Search</label><input id="q" type="search" placeholder="Search docs"></form>
<button>Click me</button><img src="x.png" alt="A picture"></main>
<footer><a href="/privacy">Privacy</a></footer></body></html>"#;

    #[test]
    fn distills_links_headings_and_inputs() {
        let opts = DistillOptions {
            format: OutputFormat::Tree,
            budget_tokens: None,
        };
        let out = distill_html(SIMPLE, &opts).unwrap();
        let tree = out.tree.unwrap();
        assert_eq!(tree.title.as_deref(), Some("Test Page"));
        assert_eq!(tree.lang.as_deref(), Some("en"));
        let actions = list_actions(SIMPLE).unwrap();
        // Home, Docs, /more, Privacy links + button + search box.
        assert!(
            actions
                .iter()
                .any(|a| a.role == "link" && a.name.as_deref() == Some("Home"))
        );
        assert!(
            actions
                .iter()
                .any(|a| a.role == "button" && a.name.as_deref() == Some("Click me"))
        );
        assert!(
            actions
                .iter()
                .any(|a| a.role == "textbox" && a.name.as_deref() == Some("Search"))
        );
        assert!(tree.stats.links >= 4);
        assert_eq!(tree.stats.headings, 1);
        assert_eq!(tree.stats.images, 1);
    }

    #[test]
    fn prunes_script_style_and_hidden() {
        let html = r#"<html><body><script>var x = 1;</script><style>.a{color:red}</style>
<p style="display:none">hidden text</p><p aria-hidden="true">also hidden</p>
<p>visible</p><a href="/x">a link</a></body></html>"#;
        let opts = DistillOptions {
            format: OutputFormat::Both,
            budget_tokens: None,
        };
        let out = distill_html(html, &opts).unwrap();
        let tree = out.tree.unwrap();
        let json = serde_json::to_string(&tree).unwrap();
        assert!(!json.contains("hidden text"));
        assert!(!json.contains("also hidden"));
        assert!(!json.contains("var x"));
        // Prose lives in Markdown now, not in the tree — but the link does.
        assert!(json.contains("a link"));
        let md = out.markdown.unwrap();
        assert!(md.contains("visible"));
        assert!(!md.contains("hidden text"));
    }

    #[test]
    fn empty_js_shell_falls_back_or_errors() {
        let html = "<html><head><script src=\"/app.js\"></script></head><body><div id=\"root\"></div></body></html>";
        let opts = DistillOptions {
            format: OutputFormat::Tree,
            budget_tokens: None,
        };
        let res = distill_html(html, &opts);
        // Either an honest error or a Markdown fallback — never an empty tree.
        match res {
            Err(e) => assert!(e.contains("no distillable content")),
            Ok(out) => {
                assert!(out.fell_back_to_markdown);
                assert!(out.tree.is_none());
            }
        }
    }

    #[test]
    fn budget_prunes_deterministically() {
        let mut html = String::from("<html><body><main><ul>");
        for i in 0..50 {
            html.push_str(&format!(
                "<li><a href=\"/item-{i}\">Item number {i} with a longish name</a></li>"
            ));
        }
        html.push_str("</ul></main></body></html>");
        let opts = DistillOptions {
            format: OutputFormat::Tree,
            budget_tokens: Some(100),
        };
        let out = distill_html(&html, &opts).unwrap();
        let report = out.budget.unwrap();
        assert!(report.output_tokens <= 100, "got {}", report.output_tokens);
        assert!(report.dropped_nodes > 0);
        // Same input + same budget = same output (deterministic).
        let out2 = distill_html(&html, &opts).unwrap();
        assert_eq!(
            serde_json::to_string(&out.tree).unwrap(),
            serde_json::to_string(&out2.tree).unwrap()
        );
    }

    #[test]
    fn deeply_nested_input_is_refused_fast() {
        // 100k nested <div>s made html5ever take 27 s to parse. The
        // depth pre-scan must refuse it instead, before parsing.
        let mut html = String::from("<html><body>");
        for _ in 0..100_000 {
            html.push_str("<div>");
        }
        html.push_str("<a href=\"/x\">deep link</a>");
        for _ in 0..100_000 {
            html.push_str("</div>");
        }
        html.push_str("</body></html>");
        let opts = DistillOptions {
            format: OutputFormat::Tree,
            budget_tokens: None,
        };
        let err = distill_html(&html, &opts).expect_err("deep nesting must be refused");
        assert!(err.contains("nesting exceeds"), "{err}");
        let err = extract_markdown(&html).expect_err("markdown must refuse it too");
        assert!(err.contains("nesting exceeds"), "{err}");
    }

    #[test]
    fn depth_scan_ignores_divs_in_script_and_attributes() {
        // `<div>` inside a script string or an attribute value is not
        // nesting — it must not trip the cap.
        let html = r#"<html><body><script>var s = "<div><div><div>";</script>
<p title="<div><div>">text</p><a href="/x">link</a></body></html>"#;
        let opts = DistillOptions {
            format: OutputFormat::Tree,
            budget_tokens: None,
        };
        let out = distill_html(html, &opts).unwrap();
        assert!(out.tree.is_some());
    }

    #[test]
    fn markdown_drops_dangerous_link_schemes() {
        let html = r#"<html><body><main><p>Click <a href="javascript:alert(1)">here</a> or <a href="https://example.com">there</a>.</p></main></body></html>"#;
        let md = extract_markdown(html).unwrap();
        assert!(!md.contains("javascript:"), "{md}");
        assert!(md.contains("[there](https://example.com)"), "{md}");
        assert!(md.contains("here"), "{md}");
    }

    #[test]
    fn markdown_extracts_main_content() {
        let html = r#"<html><body><nav><a href="/x">Nav link</a></nav>
<article><h1>Title Here</h1><p>First paragraph of real content.</p>
<ul><li>One</li><li>Two</li></ul></article>
<footer>Footer text</footer></body></html>"#;
        let md = extract_markdown(html).unwrap();
        assert!(md.contains("# Title Here"));
        assert!(md.contains("First paragraph of real content."));
        assert!(md.contains("- One"));
        assert!(!md.contains("Footer text"));
    }
}

#[cfg(test)]
mod static_name_tests {
    use super::*;

    fn first_name(html: &str) -> Option<String> {
        list_actions(html).unwrap().remove(0).name
    }

    #[test]
    fn references_precede_aria_label_and_duplicate_ids_are_read_once() {
        let html = r#"<button aria-label="Backup" aria-labelledby="b a b">OK</button>
            <span id="a">now</span><span id="b">Save</span>"#;
        assert_eq!(first_name(html).as_deref(), Some("Save now"));
        assert_eq!(
            first_name(r#"<button aria-labelledby="missing" aria-label="Backup">OK</button>"#)
                .as_deref(),
            Some("Backup")
        );
    }

    #[test]
    fn repeated_explicit_labels_and_wrapping_labels() {
        let html =
            r#"<label for="age">Age</label><input id="age"><label for="age">in years</label>"#;
        assert_eq!(first_name(html).as_deref(), Some("Age in years"));
        assert_eq!(
            first_name("<label>住所<span><input></span></label>").as_deref(),
            Some("住所")
        );
        assert_eq!(
            first_name(r#"<label for="other">Other<input></label>"#),
            None
        );
    }

    #[test]
    fn wrapped_fields_do_not_supply_initial_content_to_their_name() {
        let html = "<label>Notes<span><textarea>Prefilled</textarea></span></label>";
        assert_eq!(first_name(html).as_deref(), Some("Notes"));
        assert_eq!(
            first_name("<label>Choice<select><option>One</option></select></label>").as_deref(),
            Some("Choice")
        );
        assert_eq!(
            first_name(r#"<textarea role="textbox">Prefilled</textarea>"#),
            None
        );
        assert_eq!(
            first_name(
                r#"<button aria-labelledby="a">Save</button><textarea id="a">Prefilled</textarea>"#
            )
            .as_deref(),
            Some("Save")
        );
    }

    #[test]
    fn button_image_alt_and_title_fallback() {
        assert_eq!(
            first_name(r#"<button title="Fallback"><img alt="Upload"></button>"#).as_deref(),
            Some("Upload")
        );
        assert_eq!(
            first_name(r#"<button title="Fallback"><img alt=""></button>"#).as_deref(),
            Some("Fallback")
        );
        assert_eq!(
            first_name(r#"<input title="Name" placeholder="Example" value="Prefilled">"#)
                .as_deref(),
            Some("Name")
        );
    }
}

#[cfg(test)]
mod rebuilt_names {
    use super::*;
    fn first(s: &str) -> String {
        list_actions(s).unwrap()[0].name.clone().unwrap()
    }
    #[test]
    fn empty_link_and_nbsp() {
        assert_eq!(first("<a href=''>&nbsp;a&nbsp;&nbsp;b</a>"), " a  b");
        assert!(list_actions("<a>not a link</a>").unwrap().is_empty());
    }
    #[test]
    fn referenced_hidden_subtree() {
        assert_eq!(
            first(
                "<button aria-labelledby='a'>X</button><span id='a' hidden><span hidden>Visible</span><script>BAD</script><textarea>BAD</textarea></span>"
            ),
            "Visible"
        );
    }
    #[test]
    fn collapsed_descendant() {
        assert_eq!(
            first("<button>A<span style='visibility:collapse'>BAD</span>B</button>"),
            "AB"
        );
    }
    #[test]
    fn control_reference() {
        assert_eq!(
            first(
                "<button aria-labelledby='a'>X</button><input type=checkbox value='BAD' id=a><label for=a>Privacy</label>"
            ),
            "Privacy"
        );
    }
    #[test]
    fn explicit_layout() {
        assert_eq!(
            first(
                "<style>.chunk > em { display:inline-block }</style><button class=chunk><em>one</em><em>two</em></button>"
            ),
            "one two"
        );
        assert_eq!(first("<button><em>one</em><em>two</em></button>"), "onetwo");
    }
}
