//! Multi-platform semantic lowerers for `semantic/1` documents emitted by
//! `Ui.roc` (`WorldSurface::Semantic`).
//!
//! Keeps `id-render` zero-dependency by working on a small, self-contained
//! [`SemanticDoc`] IR (which protocol platforms and `id-core` construct from
//! parsed JSON). Covers all 39 portable `semantic/1` element kinds with
//! explicit, escape-safe lowering arms across four native targets from ONE
//! pure Roc app:
//!
//! 1. **Native HTML5 (`lower_semantic_html`)** — zero WASM, zero terminal
//!    emulator, ARIA landmarks, `<form>`/`<input>`/`<button>`/`<dialog>`/
//!    `<details>` controls, and `<embed-slot kind="wasm">` lowering to
//!    `<roc-wasm-app>` paired with a mandatory `<noscript>` semantic fallback.
//! 2. **Terminal TUI / Plain Text (`lower_semantic_terminal`)** — box-drawn
//!    panels, numbered links `[1]`..`[9]`, inline form/preference prompts with
//!    masked secrets, and an escape-free plain-text mode (`ansi = false`, zero
//!    `0x1B`/`U+009B` bytes and zero CSI/OSC parameter residue).
//! 3. **RFC 1436 Gopher (`lower_semantic_gopher`)** — canonical Gopher menu
//!    lines (`i`, `0`, `1`, `7`, `h`, `I`, `g`) terminated with `.\r\n`.
//! 4. **Gemini (`lower_semantic_gemini`)** — `text/gemini` Gemtext headings,
//!    lists, quotes, fenced preformatted blocks, links (`=>`), and structured
//!    `10`/`11` input prompt routes with anti-smuggling sanitization.

mod protocols;

use std::collections::BTreeMap;
use std::fmt::Write as _;

pub use protocols::{lower_semantic_gemini, lower_semantic_gopher};

/// One action declared on a [`SemanticDoc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDocAction {
    /// Action identifier.
    pub id: String,
    /// Action verb or payload.
    pub action: String,
    /// Human-readable label.
    pub label: String,
}

/// One node in a target-neutral `semantic/1` tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticDocNode {
    /// Plain inline text.
    Text(String),
    /// Structured element (`kind`, stringified `attrs`, optional leaf `text`, `children`).
    Element {
        /// Element tag name (`page`, `section`, `heading`, `link`, `form`, `embed-slot`, ...).
        kind: String,
        /// Element attributes.
        attrs: BTreeMap<String, String>,
        /// Optional direct text payload.
        text: Option<String>,
        /// Child nodes.
        children: Vec<Self>,
    },
}

/// Target-neutral `semantic/1` document consumed by all four multi-platform
/// lowerers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDoc {
    /// Document title.
    pub title: String,
    /// Root semantic node.
    pub root: SemanticDocNode,
    /// Top-level actions.
    pub actions: Vec<SemanticDocAction>,
}

/// Options for [`lower_semantic_html`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlLowerOptions {
    /// Base route prefix for form actions and relative links (e.g., `/native/chess`).
    pub action_route: String,
    /// Whether to wrap in a full `<!doctype html>` shell (`true`) or fragment (`false`).
    pub full_document: bool,
    /// Optional script URL for `<roc-wasm-app>` ONLY when the document actually
    /// contains an `<embed-slot kind="wasm">`. Never emitted for pure zero-WASM pages.
    pub wasm_embed_script: Option<String>,
}

impl Default for HtmlLowerOptions {
    fn default() -> Self {
        Self {
            action_route: "/".to_owned(),
            full_document: true,
            wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
        }
    }
}

/// Options for [`lower_semantic_terminal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalLowerOptions {
    /// Target viewport width in columns.
    pub width: usize,
    /// When `false`, emits zero ANSI escape bytes (`0x1B`) for line/text mode.
    pub ansi: bool,
}

impl Default for TerminalLowerOptions {
    fn default() -> Self {
        Self {
            width: 80,
            ansi: true,
        }
    }
}

/// Result of lowering a [`SemanticDoc`] for terminal presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLowerOutput {
    /// Rendered terminal or plain-text lines joined by `\n`.
    pub text: String,
    /// Extracted numbered link targets (`1`-based index → target URI/action).
    pub links: Vec<(usize, String)>,
}

/// Options for [`lower_semantic_gopher`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GopherLowerOptions {
    /// Hostname emitted in RFC 1436 menu lines.
    pub host: String,
    /// TCP port emitted in RFC 1436 menu lines.
    pub port: u16,
    /// Base selector prefix (e.g., `/apps/qotd`).
    pub base_selector: String,
}

impl Default for GopherLowerOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_owned(),
            port: 70,
            base_selector: String::new(),
        }
    }
}

/// Result of lowering a [`SemanticDoc`] for Gemini (`text/gemini`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiLowerOutput {
    /// Gemtext body (`20 text/gemini`).
    pub body: String,
    /// Extracted input prompts (`(route, prompt_label, sensitive)` for Gemini `10`/`11`).
    pub input_prompts: Vec<(String, String, bool)>,
}

// ---------------------------------------------------------------------------
// Shared zero-dependency sanitization & attribute helpers
// ---------------------------------------------------------------------------

fn attr<'a>(attrs: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    attrs.get(key).map(String::as_str)
}

fn attr_or<'a>(attrs: &'a BTreeMap<String, String>, key: &str, default: &'a str) -> &'a str {
    attrs.get(key).map_or(default, String::as_str)
}

fn attr_non_empty<'a>(attrs: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    attr(attrs, key).filter(|s| !s.trim().is_empty())
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn escape_html_attr(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
            c => out.push(c),
        }
    }
    out
}

fn sanitize_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return None;
    }
    if trimmed.starts_with("//") || trimmed.starts_with("/\\") || trimmed.starts_with('\\') {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('#') || trimmed.starts_with('?') {
        return Some(trimmed.to_owned());
    }
    if let Some((scheme, _)) = trimmed.split_once(':') {
        let lower = scheme.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "http" | "https" | "id" | "gopher" | "gemini" | "mailto" | "ssh" | "telnet"
        ) {
            return Some(trimmed.to_owned());
        }
        return None;
    }
    Some(trimmed.to_owned())
}

#[derive(Clone, Copy)]
enum AnsiState {
    Normal,
    Esc,
    EscIntermediate,
    Csi,
    Osc,
    StringSeq,
    StringEsc,
}

fn strip_ansi_impl(s: &str, single_line: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut state = AnsiState::Normal;
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        match state {
            AnsiState::Normal => match ch {
                '\x1b' => state = AnsiState::Esc,
                '\u{009b}' => state = AnsiState::Csi,
                '\u{009d}' => state = AnsiState::Osc,
                '\u{0090}' | '\u{0098}' | '\u{009e}' | '\u{009f}' => state = AnsiState::StringSeq,
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    if single_line {
                        out.push(' ');
                    }
                }
                '\n' => {
                    if single_line {
                        out.push(' ');
                    }
                }
                '\t' => out.push_str(if single_line { " " } else { "    " }),
                c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
                c => out.push(c),
            },
            AnsiState::Esc => match ch {
                '[' => state = AnsiState::Csi,
                ']' => state = AnsiState::Osc,
                'P' | 'X' | '^' | '_' => state = AnsiState::StringSeq,
                '\x1b' => state = AnsiState::Esc,
                '\x20'..='\x2f' => state = AnsiState::EscIntermediate,
                _ => state = AnsiState::Normal,
            },
            AnsiState::EscIntermediate => match ch {
                '\x20'..='\x2f' => {}
                '\x1b' => state = AnsiState::Esc,
                _ => state = AnsiState::Normal,
            },
            AnsiState::Csi => match ch {
                '\x20'..='\x3f' => {}
                '\x1b' => state = AnsiState::Esc,
                '\u{009b}' => state = AnsiState::Csi,
                '\u{009d}' => state = AnsiState::Osc,
                _ => state = AnsiState::Normal,
            },
            AnsiState::Osc => match ch {
                '\x07' | '\u{009c}' => state = AnsiState::Normal,
                '\x1b' => state = AnsiState::StringEsc,
                _ => {}
            },
            AnsiState::StringSeq => match ch {
                '\u{009c}' => state = AnsiState::Normal,
                '\x1b' => state = AnsiState::StringEsc,
                _ => {}
            },
            AnsiState::StringEsc => match ch {
                '[' => state = AnsiState::Csi,
                ']' => state = AnsiState::Osc,
                'P' | 'X' | '^' | '_' => state = AnsiState::StringSeq,
                '\x1b' => state = AnsiState::Esc,
                '\x20'..='\x2f' => state = AnsiState::EscIntermediate,
                _ => state = AnsiState::Normal,
            },
        }
    }

    out
}

fn strip_ansi_and_ctrl(s: &str) -> String {
    strip_ansi_impl(s, true)
}

fn strip_ansi_and_ctrl_line(line: &str) -> String {
    strip_ansi_impl(line, false)
}

fn sanitize_gopher_field(s: &str) -> String {
    strip_ansi_and_ctrl(s)
        .chars()
        .filter(|&c| !c.is_control() && c != '\t' && c != '\r' && c != '\n')
        .collect()
}

fn sanitize_route_segment(s: &str) -> String {
    let clean = strip_ansi_and_ctrl(s);
    let trimmed = clean.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':') {
            out.push(ch);
        } else if ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '\\') {
            out.push('-');
        }
    }
    while out.contains("..") {
        out = out.replace("..", "-");
    }
    let trimmed_edges = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed_edges.is_empty() {
        "item".to_owned()
    } else {
        trimmed_edges.to_owned()
    }
}

fn encode_gemini_url_chars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            c if c.is_whitespace() => out.push_str("%20"),
            '>' => out.push_str("%3E"),
            '<' => out.push_str("%3C"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
            c => out.push(c),
        }
    }
    out
}

fn sanitize_gemini_url(raw: &str) -> Option<String> {
    let safe = sanitize_url(raw)?;
    let encoded = encode_gemini_url_chars(&safe);
    (!encoded.is_empty()).then_some(encoded)
}

fn sanitize_gemini_base_route(raw: &str) -> String {
    let clean = strip_ansi_and_ctrl(raw);
    encode_gemini_url_chars(clean.trim().trim_end_matches('/'))
}

fn sanitize_gemtext_plain_line(s: &str) -> String {
    let clean = strip_ansi_and_ctrl(s);
    let trimmed = clean.trim_start();
    if trimmed.starts_with("=>")
        || trimmed.starts_with("```")
        || trimmed.starts_with('#')
        || trimmed.starts_with("* ")
        || trimmed.starts_with('>')
    {
        format!("\\{clean}")
    } else {
        clean
    }
}

fn sanitize_gemtext_pre_line(line: &str) -> String {
    let clean = strip_ansi_and_ctrl_line(line);
    if clean.trim_start().starts_with("```") {
        format!("\\{clean}")
    } else {
        clean
    }
}

fn is_truthy(val: Option<&str>) -> bool {
    val.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )
    })
}

fn is_explicitly_false(val: Option<&str>) -> bool {
    val.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "false" | "0" | "no" | "off"
        )
    })
}

fn safe_id_slug(raw: &str, default: &str) -> String {
    let slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if slug.is_empty() {
        default.to_owned()
    } else {
        slug
    }
}

fn parse_choice_options(raw: Option<&str>) -> Vec<String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    inner
        .split(',')
        .filter_map(|part| {
            let item = part.trim();
            let unquoted = item
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(item)
                .replace("\\\"", "\"")
                .replace("\\\\", "\\");
            let clean = unquoted.trim();
            (!clean.is_empty()).then(|| clean.to_owned())
        })
        .collect()
}

fn resolve_menu_item_label<'a>(
    attrs: &'a BTreeMap<String, String>,
    text: Option<&'a str>,
) -> &'a str {
    text.filter(|s| !s.trim().is_empty())
        .or_else(|| attr_non_empty(attrs, "label"))
        .or_else(|| attr_non_empty(attrs, "title"))
        .or_else(|| attr_non_empty(attrs, "action"))
        .unwrap_or("Item")
}

fn resolve_tab_label<'a>(attrs: &'a BTreeMap<String, String>, text: Option<&'a str>) -> &'a str {
    attr_non_empty(attrs, "label")
        .or_else(|| attr_non_empty(attrs, "title"))
        .or_else(|| text.filter(|s| !s.trim().is_empty()))
        .unwrap_or("Tab")
}

fn is_tab_active(attrs: &BTreeMap<String, String>) -> bool {
    is_truthy(attr(attrs, "active").or_else(|| attr(attrs, "selected")))
}

fn is_dialog_open(attrs: &BTreeMap<String, String>) -> bool {
    !is_explicitly_false(attr(attrs, "open"))
}

fn resolve_pref_meta(attrs: &BTreeMap<String, String>) -> (&str, &str, &str, &str) {
    let name = attr(attrs, "name")
        .or_else(|| attr(attrs, "bind"))
        .or_else(|| attr(attrs, "id"))
        .unwrap_or("preference");
    let label = attr_or(attrs, "label", name);
    let pref_kind = attr_or(attrs, "kind", "text");
    let value = attr_or(attrs, "value", "");
    (name, label, pref_kind, value)
}

fn has_interactive_child(children: &[SemanticDocNode]) -> bool {
    children.iter().any(|child| match child {
        SemanticDocNode::Text(_) => false,
        SemanticDocNode::Element { kind, children, .. } => {
            matches!(
                kind.as_str(),
                "link" | "button" | "menu-item" | "field" | "preference" | "form" | "embed-slot"
            ) || has_interactive_child(children)
        }
    })
}

fn contains_wasm_embed(node: &SemanticDocNode) -> bool {
    match node {
        SemanticDocNode::Text(_) => false,
        SemanticDocNode::Element {
            kind,
            attrs,
            children,
            ..
        } => {
            (kind == "embed-slot"
                && attr(attrs, "kind").is_some_and(|k| k.eq_ignore_ascii_case("wasm")))
                || children.iter().any(contains_wasm_embed)
        }
    }
}

fn flatten_text(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(&strip_ansi_and_ctrl(s)),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(&strip_ansi_and_ctrl(t));
            }
            for child in children {
                flatten_text(child, out);
            }
        }
    }
}

fn flatten_raw_multiline(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(s),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(t);
            }
            for child in children {
                flatten_raw_multiline(child, out);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Native HTML5 + ARIA lowerer
// ---------------------------------------------------------------------------

/// Lower a [`SemanticDoc`] into native semantic HTML5 + ARIA **without WASM**
/// and **without any terminal emulator**.
///
/// Only when the document explicitly contains `<embed-slot kind="wasm">` does
/// the output emit a `<roc-wasm-app>` custom element paired with a mandatory
/// `<noscript>` semantic fallback.
#[must_use]
pub fn lower_semantic_html(doc: &SemanticDoc, opts: &HtmlLowerOptions) -> String {
    let safe_action_route = sanitize_url(&opts.action_route).unwrap_or_else(|| "/".to_owned());
    let mut body = String::new();
    lower_html_node(&doc.root, opts, &safe_action_route, &mut body);
    if !doc.actions.is_empty() {
        body.push_str("<nav class=\"id-actions\" aria-label=\"Actions\">");
        for act in &doc.actions {
            let _ = write!(
                body,
                "<form method=\"post\" action=\"{}\" class=\"id-action-form\">\
                 <button type=\"submit\" name=\"action\" value=\"{}\">{}</button></form>",
                escape_html_attr(&safe_action_route),
                escape_html_attr(&act.action),
                escape_html(&act.label),
            );
        }
        body.push_str("</nav>");
    }

    if !opts.full_document {
        return body;
    }

    let embed_script = if contains_wasm_embed(&doc.root) {
        opts.wasm_embed_script
            .as_deref()
            .and_then(sanitize_url)
            .map(|src| {
                format!(
                    "<script type=\"module\" src=\"{}\"></script>",
                    escape_html_attr(&src)
                )
            })
            .unwrap_or_default()
    } else {
        String::new()
    };

    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{}</title>\n\
         <style>body{{font-family:system-ui,sans-serif;background:#0d1117;color:#e6edf3;margin:0;padding:1rem}}\
         .id-split{{display:flex;gap:1rem;flex-wrap:wrap}}.id-panel,.id-card,.id-settings,.id-sidebar{{border:1px solid #30363d;border-radius:8px;padding:0.75rem;background:#161b22}}\
         .id-status-bar{{border-top:1px solid #30363d;padding:0.5rem;font-family:monospace;font-size:0.85rem}}\
         .id-toolbar,.id-tabs{{display:flex;gap:0.5rem;flex-wrap:wrap}}\
         dialog.id-dialog{{background:#161b22;color:#e6edf3;border:1px solid #58a6ff;border-radius:8px;padding:1rem}}\
         a{{color:#58a6ff}}button{{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:6px;padding:0.35rem 0.7rem;cursor:pointer}}\
         table{{border-collapse:collapse;width:100%}}td,th{{border:1px solid #30363d;padding:0.35rem 0.5rem}}</style>\n\
         </head>\n<body>\n<main data-id-surface=\"semantic-native\">\n{}\n</main>\n{}\n</body>\n</html>\n",
        escape_html(&doc.title),
        body,
        embed_script,
    )
}

fn lower_html_body(
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &HtmlLowerOptions,
    safe_action_route: &str,
    out: &mut String,
) {
    if let Some(t) = text {
        out.push_str(&escape_html(t));
    }
    for child in children {
        lower_html_node(child, opts, safe_action_route, out);
    }
}

fn write_html_wrapped(
    tag: &str,
    open_attrs: &str,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &HtmlLowerOptions,
    safe_action_route: &str,
    out: &mut String,
) {
    let _ = write!(out, "<{tag}{open_attrs}>");
    lower_html_body(text, children, opts, safe_action_route, out);
    let _ = write!(out, "</{tag}>");
}

fn write_html_titled_region(
    tag: &str,
    cls: &str,
    role: Option<&str>,
    default_label: Option<&str>,
    heading_tag: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &HtmlLowerOptions,
    safe_action_route: &str,
    out: &mut String,
) {
    let title = attr_non_empty(attrs, "title");
    let _ = write!(out, "<{tag} class=\"{cls}\"");
    if let Some(r) = role {
        let _ = write!(out, " role=\"{r}\"");
    }
    if let Some(label) = title.or(default_label) {
        let _ = write!(out, " aria-label=\"{}\"", escape_html_attr(label));
    }
    out.push('>');
    if let Some(t) = title {
        let _ = write!(out, "<{heading_tag}>{}</{heading_tag}>", escape_html(t));
    }
    lower_html_body(text, children, opts, safe_action_route, out);
    let _ = write!(out, "</{tag}>");
}

fn write_html_tab_button(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    active: bool,
    out: &mut String,
) {
    let label = resolve_tab_label(attrs, text);
    let selected = if active { "true" } else { "false" };
    let action = attr_or(attrs, "action", "");
    let _ = write!(
        out,
        "<button type=\"submit\" role=\"tab\" class=\"id-tab\" aria-selected=\"{selected}\""
    );
    if !action.is_empty() {
        let escaped = escape_html_attr(action);
        let _ = write!(
            out,
            " name=\"action\" value=\"{escaped}\" data-action=\"{escaped}\""
        );
    }
    let _ = write!(out, ">{}</button>", escape_html(label));
}

fn lower_html_node(
    node: &SemanticDocNode,
    opts: &HtmlLowerOptions,
    safe_action_route: &str,
    out: &mut String,
) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(&escape_html(s)),
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" => {
                out.push_str("<div class=\"id-document\" role=\"document\"");
                if let Some(v) = attr_non_empty(attrs, "version") {
                    let _ = write!(out, " data-version=\"{}\"", escape_html_attr(v));
                }
                out.push('>');
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</div>");
            }
            "page" => write_html_titled_region(
                "section",
                "id-page",
                None,
                None,
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "section" => write_html_titled_region(
                "section",
                "id-section",
                None,
                None,
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "sidebar" => write_html_titled_region(
                "aside",
                "id-sidebar",
                None,
                Some("Sidebar"),
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "master-detail" => write_html_titled_region(
                "div",
                "id-master-detail",
                Some("region"),
                Some("Master-Detail"),
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "settings" => write_html_titled_region(
                "section",
                "id-settings",
                Some("region"),
                Some("Settings"),
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "panel" | "card" => {
                let cls = if kind == "card" {
                    "id-card"
                } else {
                    "id-panel"
                };
                let _ = write!(out, "<section class=\"{cls}\">");
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<h3>{}</h3>", escape_html(title));
                }
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</section>");
            }
            "heading" => {
                let lvl = attr(attrs, "level")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(2)
                    .clamp(1, 6);
                let tag = format!("h{lvl}");
                write_html_wrapped(
                    &tag,
                    "",
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "link" => {
                let href = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_url)
                    .unwrap_or_else(|| "#".to_owned());
                let open = format!(" href=\"{}\"", escape_html_attr(&href));
                write_html_wrapped(
                    "a",
                    &open,
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "form" => {
                let (action, logical_action) = match attr(attrs, "action") {
                    Some(u)
                        if u.starts_with('/')
                            || u.starts_with("http://")
                            || u.starts_with("https://") =>
                    {
                        (
                            sanitize_url(u).unwrap_or_else(|| safe_action_route.to_owned()),
                            None,
                        )
                    }
                    Some(u) if u.contains(':') && sanitize_url(u).is_none() => {
                        (safe_action_route.to_owned(), None)
                    }
                    Some(logical) if !logical.is_empty() => {
                        (safe_action_route.to_owned(), Some(logical))
                    }
                    _ => (safe_action_route.to_owned(), None),
                };
                let open = logical_action.map_or_else(
                    || format!(" method=\"post\" action=\"{}\"", escape_html_attr(&action)),
                    |logical| {
                        format!(
                            " method=\"post\" action=\"{}\" data-action=\"{}\"",
                            escape_html_attr(&action),
                            escape_html_attr(logical)
                        )
                    },
                );
                write_html_wrapped("form", &open, None, children, opts, safe_action_route, out);
            }
            "field" => {
                let name = attr(attrs, "name")
                    .or_else(|| attr(attrs, "id"))
                    .unwrap_or("input");
                let label = attr_or(attrs, "label", name);
                let input_type = match attr(attrs, "kind") {
                    Some("secret" | "password") => "password",
                    Some("number") => "number",
                    Some("date") => "date",
                    Some("checkbox") => "checkbox",
                    Some("file") => "file",
                    _ => "text",
                };
                let value = attr_or(attrs, "value", "");
                let field_id = format!("id-field-{}", safe_id_slug(name, "input"));
                let _ = write!(
                    out,
                    "<label for=\"{id}\">{lbl}: </label><input id=\"{id}\" type=\"{input_type}\" name=\"{n}\" value=\"{v}\" aria-label=\"{la}\">",
                    id = escape_html_attr(&field_id),
                    lbl = escape_html(label),
                    n = escape_html_attr(name),
                    v = escape_html_attr(value),
                    la = escape_html_attr(label),
                );
            }
            "button" => {
                let label = text
                    .as_deref()
                    .or_else(|| attr(attrs, "label"))
                    .unwrap_or("Submit");
                let action = attr_or(attrs, "action", "");
                if action.is_empty() {
                    let _ = write!(
                        out,
                        "<button type=\"submit\">{}</button>",
                        escape_html(label)
                    );
                } else {
                    let _ = write!(
                        out,
                        "<button type=\"submit\" name=\"action\" value=\"{}\">{}</button>",
                        escape_html_attr(action),
                        escape_html(label),
                    );
                }
            }
            "dialog" => {
                let title = attr_non_empty(attrs, "title");
                let _ = write!(
                    out,
                    "<dialog class=\"id-dialog\" role=\"dialog\" aria-modal=\"true\" aria-label=\"{}\"",
                    escape_html_attr(title.unwrap_or("Dialog")),
                );
                if is_dialog_open(attrs) {
                    out.push_str(" open");
                }
                if let Some(show) = attr_non_empty(attrs, "show") {
                    let _ = write!(out, " data-show=\"{}\"", escape_html_attr(show));
                }
                out.push('>');
                if let Some(t) = title {
                    let _ = write!(out, "<h2>{}</h2>", escape_html(t));
                }
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</dialog>");
            }
            "menu" => {
                let open = format!(
                    " class=\"id-menu\" role=\"menu\" aria-label=\"{}\"",
                    escape_html_attr(attr_non_empty(attrs, "title").unwrap_or("Menu"))
                );
                write_html_wrapped(
                    "div",
                    &open,
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "menu-item" => {
                let label = resolve_menu_item_label(attrs, text.as_deref());
                let action = attr_or(attrs, "action", "");
                out.push_str("<button type=\"submit\" role=\"menuitem\" class=\"id-menu-item\"");
                if !action.is_empty() {
                    let esc = escape_html_attr(action);
                    let _ = write!(
                        out,
                        " name=\"action\" value=\"{esc}\" data-action=\"{esc}\""
                    );
                }
                if is_truthy(attr(attrs, "disabled")) {
                    out.push_str(" disabled aria-disabled=\"true\"");
                }
                let _ = write!(out, ">{}", escape_html(label));
                for child in children {
                    lower_html_node(child, opts, safe_action_route, out);
                }
                out.push_str("</button>");
            }
            "toolbar" => {
                let open = format!(
                    " class=\"id-toolbar\" role=\"toolbar\" aria-label=\"{}\"",
                    escape_html_attr(attr_non_empty(attrs, "title").unwrap_or("Toolbar"))
                );
                write_html_wrapped(
                    "div",
                    &open,
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "tabs" => {
                let title = attr_non_empty(attrs, "title").unwrap_or("Tabs");
                let any_active = children.iter().any(|c| {
                    matches!(c, SemanticDocNode::Element { kind, attrs, .. } if kind == "tab" && is_tab_active(attrs))
                });
                let _ = write!(
                    out,
                    "<div class=\"id-tabs-container\"><div class=\"id-tabs\" role=\"tablist\" aria-label=\"{}\">",
                    escape_html_attr(title),
                );
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    if let SemanticDocNode::Element {
                        kind: ck,
                        attrs: ca,
                        text: ct,
                        ..
                    } = child
                        && ck == "tab"
                    {
                        write_html_tab_button(ca, ct.as_deref(), is_tab_active(ca), out);
                    } else {
                        lower_html_node(child, opts, safe_action_route, out);
                    }
                }
                out.push_str("</div>");
                for child in children {
                    if let SemanticDocNode::Element {
                        kind: ck,
                        attrs: ca,
                        text: ct,
                        children: tc,
                    } = child
                        && ck == "tab"
                        && !tc.is_empty()
                    {
                        let hidden = if any_active && !is_tab_active(ca) {
                            " hidden"
                        } else {
                            ""
                        };
                        let _ = write!(
                            out,
                            "<div role=\"tabpanel\" class=\"id-tabpanel\" aria-label=\"{}\"{hidden}>",
                            escape_html_attr(resolve_tab_label(ca, ct.as_deref())),
                        );
                        lower_html_body(None, tc, opts, safe_action_route, out);
                        out.push_str("</div>");
                    }
                }
                out.push_str("</div>");
            }
            "tab" => {
                write_html_tab_button(attrs, text.as_deref(), is_tab_active(attrs), out);
                if !children.is_empty() {
                    let inactive = is_explicitly_false(
                        attr(attrs, "active").or_else(|| attr(attrs, "selected")),
                    );
                    let hidden = if inactive { " hidden" } else { "" };
                    let _ = write!(
                        out,
                        "<div role=\"tabpanel\" class=\"id-tabpanel\" aria-label=\"{}\"{hidden}>",
                        escape_html_attr(resolve_tab_label(attrs, text.as_deref())),
                    );
                    lower_html_body(None, children, opts, safe_action_route, out);
                    out.push_str("</div>");
                }
            }
            "detail" => {
                let summary = attr_non_empty(attrs, "title").unwrap_or("Detail");
                let _ = write!(
                    out,
                    "<details open class=\"id-detail\"><summary>{}</summary>",
                    escape_html(summary)
                );
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</details>");
            }
            "preference" => {
                let (name, label, pref_kind, value) = resolve_pref_meta(attrs);
                let pref_id = format!("id-pref-{}", safe_id_slug(name, "preference"));
                let eid = escape_html_attr(&pref_id);
                let en = escape_html_attr(name);
                let ela = escape_html_attr(label);
                let _ = write!(
                    out,
                    "<div class=\"id-preference\" data-preference-kind=\"{}\"><label for=\"{eid}\">{}: </label>",
                    escape_html_attr(pref_kind),
                    escape_html(label),
                );
                match pref_kind {
                    "toggle" => {
                        let checked = if is_truthy(Some(value)) {
                            " checked"
                        } else {
                            ""
                        };
                        let _ = write!(
                            out,
                            "<input id=\"{eid}\" type=\"checkbox\" name=\"{en}\" value=\"true\"{checked} aria-label=\"{ela}\">"
                        );
                    }
                    "choice" => {
                        let _ = write!(
                            out,
                            "<select id=\"{eid}\" name=\"{en}\" aria-label=\"{ela}\">"
                        );
                        let options = parse_choice_options(attr(attrs, "options"));
                        if options.is_empty() {
                            if !value.is_empty() {
                                let _ = write!(
                                    out,
                                    "<option value=\"{}\" selected>{}</option>",
                                    escape_html_attr(value),
                                    escape_html(value)
                                );
                            }
                        } else {
                            for opt in &options {
                                let sel = if opt == value { " selected" } else { "" };
                                let _ = write!(
                                    out,
                                    "<option value=\"{}\"{sel}>{}</option>",
                                    escape_html_attr(opt),
                                    escape_html(opt)
                                );
                            }
                        }
                        out.push_str("</select>");
                    }
                    "number" => {
                        let _ = write!(
                            out,
                            "<input id=\"{eid}\" type=\"number\" name=\"{en}\" value=\"{}\" aria-label=\"{ela}\">",
                            escape_html_attr(value)
                        );
                    }
                    _ => {
                        let _ = write!(
                            out,
                            "<input id=\"{eid}\" type=\"text\" name=\"{en}\" value=\"{}\" aria-label=\"{ela}\">",
                            escape_html_attr(value)
                        );
                    }
                }
                out.push_str("</div>");
            }
            "embed-slot" => {
                let embed_kind = attr_or(attrs, "kind", "app");
                let app_id = attr_or(attrs, "app", "unknown");
                let safe_slug = sanitize_route_segment(app_id);
                let slot = attr_or(attrs, "slot", "slot");
                let mode = attr_or(attrs, "mode", "embed");
                let default_src = format!("/apps/{safe_slug}/{safe_slug}-web.wasm");
                let src = attr(attrs, "src")
                    .and_then(sanitize_url)
                    .or_else(|| sanitize_url(&default_src))
                    .unwrap_or_else(|| "/apps/app/app-web.wasm".to_owned());
                let fallback = attr_or(attrs, "fallback", "Interactive app");
                if embed_kind.eq_ignore_ascii_case("wasm") && opts.wasm_embed_script.is_some() {
                    let _ = write!(
                        out,
                        "<roc-wasm-app data-app=\"{a}\" data-slot=\"{s}\" data-mode=\"{m}\" src=\"{u}\">\
                         <noscript><div class=\"id-embed-fallback\" role=\"region\" aria-label=\"{a}\">{fb}</div></noscript>\
                         </roc-wasm-app>",
                        a = escape_html_attr(app_id),
                        s = escape_html_attr(slot),
                        m = escape_html_attr(mode),
                        u = escape_html_attr(&src),
                        fb = escape_html(fallback),
                    );
                } else {
                    let _ = write!(
                        out,
                        "<section class=\"id-embed-slot\" data-app=\"{}\" data-slot=\"{}\" data-mode=\"{}\">{}</section>",
                        escape_html_attr(app_id),
                        escape_html_attr(slot),
                        escape_html_attr(mode),
                        escape_html(fallback),
                    );
                }
            }
            "image" => {
                let alt = attr_or(attrs, "alt", "image");
                if let Some(src) = attr(attrs, "src").and_then(sanitize_url) {
                    let _ = write!(
                        out,
                        "<img src=\"{}\" alt=\"{}\">",
                        escape_html_attr(&src),
                        escape_html_attr(alt)
                    );
                } else {
                    let _ = write!(
                        out,
                        "<figure aria-label=\"{}\">{}</figure>",
                        escape_html_attr(alt),
                        escape_html(alt)
                    );
                }
            }
            "list" => {
                let tag = match attr(attrs, "kind") {
                    Some("ordered") => "ol",
                    Some("description") => "dl",
                    _ => "ul",
                };
                write_html_wrapped(tag, "", None, children, opts, safe_action_route, out);
            }
            "item" => write_html_wrapped(
                "li",
                "",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "table" => {
                out.push_str("<table>");
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<caption>{}</caption>", escape_html(title));
                }
                lower_html_body(None, children, opts, safe_action_route, out);
                out.push_str("</table>");
            }
            "row" => write_html_wrapped("tr", "", None, children, opts, safe_action_route, out),
            "cell" => {
                let tag = if attr(attrs, "kind") == Some("header") {
                    "th"
                } else {
                    "td"
                };
                write_html_wrapped(
                    tag,
                    "",
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "split" => {
                let dir = attr(attrs, "dir")
                    .or_else(|| attr(attrs, "direction"))
                    .unwrap_or("h");
                let open = format!(
                    " class=\"id-split\" data-direction=\"{}\"",
                    escape_html_attr(dir)
                );
                write_html_wrapped("div", &open, None, children, opts, safe_action_route, out);
            }
            "status-bar" => {
                out.push_str("<footer class=\"id-status-bar\" role=\"status\">");
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = write!(
                        out,
                        "<span class=\"id-status-title\">{}</span> ",
                        escape_html(title)
                    );
                }
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</footer>");
            }
            "nav" => {
                let open = format!(
                    " aria-label=\"{}\"",
                    escape_html_attr(attr_or(attrs, "title", "Navigation"))
                );
                write_html_wrapped(
                    "nav",
                    &open,
                    text.as_deref(),
                    children,
                    opts,
                    safe_action_route,
                    out,
                );
            }
            "strong" => write_html_wrapped(
                "strong",
                "",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "emphasis" => write_html_wrapped(
                "em",
                "",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "code" | "pre" => write_html_wrapped(
                kind,
                "",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "alert" => write_html_wrapped(
                "div",
                " role=\"alert\" class=\"id-alert\"",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "divider" => out.push_str("<hr>"),
            "text" => write_html_wrapped(
                "p",
                "",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            "note" => write_html_wrapped(
                "aside",
                " role=\"note\" class=\"id-note\"",
                text.as_deref(),
                children,
                opts,
                safe_action_route,
                out,
            ),
            _ => {
                let _ = write!(out, "<section data-kind=\"{}\">", escape_html_attr(kind));
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<h2>{}</h2>", escape_html(title));
                }
                lower_html_body(text.as_deref(), children, opts, safe_action_route, out);
                out.push_str("</section>");
            }
        },
    }
}

// ---------------------------------------------------------------------------
// 2. Terminal TUI & Plain-Text lowerer
// ---------------------------------------------------------------------------

/// Lower a [`SemanticDoc`] into terminal TUI or escape-free plain text.
///
/// Emits box-drawn ANSI output when `opts.ansi` is `true`, and strictly
/// escape-free plain text (zero `0x1B`/`U+009B` bytes and zero CSI/OSC
/// parameter residue) when `opts.ansi` is `false`, numbering links `[1]`,
/// `[2]`, ... for keyboard navigation.
#[must_use]
pub fn lower_semantic_terminal(
    doc: &SemanticDoc,
    opts: TerminalLowerOptions,
) -> TerminalLowerOutput {
    let mut out_lines = Vec::new();
    let mut links = Vec::new();
    let rule = "─".repeat(opts.width.clamp(16, 120));

    if !doc.title.trim().is_empty() {
        let title = strip_ansi_and_ctrl(&doc.title);
        if opts.ansi {
            out_lines.push(format!("\x1b[1;36m{title}\x1b[0m"));
            out_lines.push(rule);
        } else {
            out_lines.push(title);
            out_lines.push("-".repeat(opts.width.clamp(16, 80)));
        }
    }
    lower_term_node(&doc.root, 0, opts, &mut links, &mut out_lines);
    if !doc.actions.is_empty() {
        let labels: Vec<String> = doc
            .actions
            .iter()
            .enumerate()
            .map(|(i, a)| format!("[A{}] {}", i + 1, strip_ansi_and_ctrl(&a.label)))
            .collect();
        out_lines.push(labels.join("  "));
    }

    TerminalLowerOutput {
        text: out_lines.join("\n"),
        links,
    }
}

fn lower_term_children(
    text: Option<&str>,
    children: &[SemanticDocNode],
    pad: &str,
    depth: usize,
    opts: TerminalLowerOptions,
    links: &mut Vec<(usize, String)>,
    out_lines: &mut Vec<String>,
) {
    if let Some(t) = text {
        let clean = strip_ansi_and_ctrl(t);
        if !clean.trim().is_empty() {
            out_lines.push(format!("{pad}  {clean}"));
        }
    }
    for child in children {
        lower_term_node(child, depth + 1, opts, links, out_lines);
    }
}

fn lower_term_node(
    node: &SemanticDocNode,
    depth: usize,
    opts: TerminalLowerOptions,
    links: &mut Vec<(usize, String)>,
    out_lines: &mut Vec<String>,
) {
    let pad = "  ".repeat(depth.min(6));
    match node {
        SemanticDocNode::Text(s) => {
            let clean = strip_ansi_and_ctrl(s);
            if !clean.trim().is_empty() {
                out_lines.push(format!("{pad}{clean}"));
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" | "page" | "section" => {
                if let Some(title) = attr(attrs, "title") {
                    let clean = strip_ansi_and_ctrl(title);
                    if !clean.trim().is_empty() {
                        out_lines.push(if opts.ansi {
                            format!("{pad}\x1b[1m== {clean} ==\x1b[0m")
                        } else {
                            format!("{pad}== {clean} ==")
                        });
                    }
                }
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        out_lines.push(format!("{pad}{clean}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "nav" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Navigation"));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[1;34mNav: {title}\x1b[0m")
                } else {
                    format!("{pad}Nav: {title}")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "heading" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1m{t}\x1b[0m")
                    } else {
                        format!("{pad}# {t}")
                    });
                }
            }
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let target = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_url)
                    .map(|u| strip_ansi_and_ctrl(&u))
                    .unwrap_or_default();
                let idx = links.len() + 1;
                links.push((idx, target.clone()));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[34m[{idx}]\x1b[0m {label} ({target})")
                } else {
                    format!("{pad}[{idx}] {label} ({target})")
                });
            }
            "form" => {
                if let Some(lbl) =
                    attr_non_empty(attrs, "title").or_else(|| attr_non_empty(attrs, "action"))
                {
                    let clean = strip_ansi_and_ctrl(lbl);
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1mForm: {clean}\x1b[0m")
                    } else {
                        format!("{pad}Form: {clean}")
                    });
                }
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "field" => {
                let name = attr(attrs, "name")
                    .or_else(|| attr(attrs, "id"))
                    .unwrap_or("field");
                let label = strip_ansi_and_ctrl(attr_or(attrs, "label", name));
                let raw_val = strip_ansi_and_ctrl(attr_or(attrs, "value", ""));
                let is_secret = matches!(attr(attrs, "kind"), Some("password" | "secret"));
                let display_val = if is_secret && !raw_val.is_empty() {
                    "***"
                } else {
                    &raw_val
                };
                out_lines.push(format!("{pad}{label}: [{display_val}]"));
            }
            "button" => {
                let label = strip_ansi_and_ctrl(
                    text.as_deref()
                        .or_else(|| attr(attrs, "label"))
                        .unwrap_or("Submit"),
                );
                out_lines.push(format!("{pad}< {label} >"));
            }
            "dialog" => {
                if !is_dialog_open(attrs) {
                    return;
                }
                let title = strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Dialog"));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[1;33m╔═ Dialog: {title} ═╗\x1b[0m")
                } else {
                    format!("{pad}[Dialog: {title}]")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "menu" => {
                let title = attr_non_empty(attrs, "title").map(strip_ansi_and_ctrl);
                out_lines.push(match (opts.ansi, title) {
                    (true, Some(t)) => format!("{pad}\x1b[1mMenu: {t}\x1b[0m"),
                    (true, None) => format!("{pad}\x1b[1mMenu\x1b[0m"),
                    (false, Some(t)) => format!("{pad}[Menu: {t}]"),
                    (false, None) => format!("{pad}[Menu]"),
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "menu-item" => {
                let label = strip_ansi_and_ctrl(resolve_menu_item_label(attrs, text.as_deref()));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[36m•\x1b[0m {label}")
                } else {
                    format!("{pad}* {label}")
                });
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "toolbar" => {
                let title = attr_non_empty(attrs, "title").map(strip_ansi_and_ctrl);
                out_lines.push(match (opts.ansi, title) {
                    (true, Some(t)) => format!("{pad}\x1b[1;7m Toolbar: {t} \x1b[0m"),
                    (true, None) => format!("{pad}\x1b[1;7m Toolbar \x1b[0m"),
                    (false, Some(t)) => format!("{pad}[Toolbar: {t}]"),
                    (false, None) => format!("{pad}[Toolbar]"),
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "sidebar" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Sidebar"));
                out_lines.push(if opts.ansi {
                    format!("{pad}┌─ \x1b[1mSidebar: {title}\x1b[0m ─┐")
                } else {
                    format!("{pad}[Sidebar: {title}]")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "tabs" => {
                let title = strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Tabs"));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[1mTabs: {title}\x1b[0m")
                } else {
                    format!("{pad}[Tabs: {title}]")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "tab" => {
                let label = strip_ansi_and_ctrl(resolve_tab_label(attrs, text.as_deref()));
                out_lines.push(match (opts.ansi, is_tab_active(attrs)) {
                    (true, true) => format!("{pad}\x1b[1;7m[* {label}]\x1b[0m"),
                    (false, true) => format!("{pad}[* {label}]"),
                    (_, false) => format!("{pad}[  {label}]"),
                });
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "master-detail" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Master-Detail"));
                out_lines.push(if opts.ansi {
                    format!("{pad}┌─ \x1b[1mMaster-Detail: {title}\x1b[0m ─┐")
                } else {
                    format!("{pad}[Master-Detail: {title}]")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "detail" => {
                let title = attr_non_empty(attrs, "title").map(strip_ansi_and_ctrl);
                out_lines.push(match (opts.ansi, title) {
                    (true, Some(t)) => format!("{pad}├─ \x1b[1mDetail: {t}\x1b[0m"),
                    (true, None) => format!("{pad}├─ \x1b[1mDetail\x1b[0m"),
                    (false, Some(t)) => format!("{pad}[Detail: {t}]"),
                    (false, None) => format!("{pad}[Detail]"),
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "settings" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Settings"));
                out_lines.push(if opts.ansi {
                    format!("{pad}┌─ \x1b[1mSettings: {title}\x1b[0m ─┐")
                } else {
                    format!("{pad}+- Settings: {title} -+")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "preference" => {
                let (_name, raw_label, raw_kind, raw_val) = resolve_pref_meta(attrs);
                let label = strip_ansi_and_ctrl(raw_label);
                let pref_kind = strip_ansi_and_ctrl(raw_kind);
                if pref_kind == "toggle" {
                    let marker = if is_truthy(Some(raw_val)) {
                        "[x]"
                    } else {
                        "[ ]"
                    };
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[33m{marker}\x1b[0m {label}")
                    } else {
                        format!("{pad}{marker} {label}")
                    });
                } else {
                    let val = strip_ansi_and_ctrl(raw_val);
                    out_lines.push(format!("{pad}{label} ({pref_kind}): [{val}]"));
                }
            }
            "embed-slot" => {
                let app = strip_ansi_and_ctrl(attr_or(attrs, "app", "app"));
                let fb = strip_ansi_and_ctrl(attr_or(attrs, "fallback", ""));
                out_lines.push(format!("{pad}[Embed: {app}] {fb}"));
            }
            "list" => {
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "item" => {
                if let Some(s) = text {
                    let t = strip_ansi_and_ctrl(s);
                    if !t.trim().is_empty() {
                        out_lines.push(format!("{pad}* {t}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "table" => {
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let clean = strip_ansi_and_ctrl(title);
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1mTable: {clean}\x1b[0m")
                    } else {
                        format!("{pad}Table: {clean}")
                    });
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "row" => {
                let cells: Vec<String> = children
                    .iter()
                    .map(|c| {
                        let mut s = String::new();
                        flatten_text(c, &mut s);
                        s.trim().to_owned()
                    })
                    .collect();
                if !cells.is_empty() {
                    out_lines.push(format!("{pad}| {} |", cells.join(" | ")));
                }
            }
            "cell" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    out_lines.push(format!("{pad}{}", t.trim()));
                }
            }
            "image" => {
                let alt = strip_ansi_and_ctrl(attr_or(attrs, "alt", "image"));
                if let Some(src) = attr(attrs, "src")
                    .and_then(sanitize_url)
                    .map(|u| strip_ansi_and_ctrl(&u))
                    .filter(|s| !s.is_empty())
                {
                    out_lines.push(format!("{pad}[Image: {alt}] ({src})"));
                } else {
                    out_lines.push(format!("{pad}[Image: {alt}]"));
                }
            }
            "text" => {
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        out_lines.push(format!("{pad}{clean}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "strong" | "emphasis" | "note" | "code" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let line = match (kind.as_str(), opts.ansi) {
                        ("strong", true) => format!("{pad}\x1b[1m{t}\x1b[0m"),
                        ("strong", false) => format!("{pad}**{t}**"),
                        ("emphasis", true) => format!("{pad}\x1b[3m{t}\x1b[0m"),
                        ("emphasis", false) => format!("{pad}_{t}_"),
                        ("note", true) => format!("{pad}\x1b[2mNote: {t}\x1b[0m"),
                        ("note", false) => format!("{pad}Note: {t}"),
                        (_, true) => format!("{pad}\x1b[7m {t} \x1b[0m"),
                        (_, false) => format!("{pad}`{t}`"),
                    };
                    out_lines.push(line);
                }
            }
            "alert" => {
                let alert_kind = strip_ansi_and_ctrl(attr_or(attrs, "kind", "info"));
                let mut t = String::new();
                flatten_text(node, &mut t);
                out_lines.push(if opts.ansi {
                    let color = match alert_kind.as_str() {
                        "error" => "1;31",
                        "warning" => "1;33",
                        "success" => "1;32",
                        _ => "1;36",
                    };
                    format!("{pad}\x1b[{color}m[ALERT:{alert_kind}] {t}\x1b[0m")
                } else {
                    format!("{pad}[ALERT:{alert_kind}] {t}")
                });
            }
            "pre" => {
                let mut raw = String::new();
                flatten_raw_multiline(node, &mut raw);
                for raw_line in raw.lines() {
                    out_lines.push(format!("{pad}  {}", strip_ansi_and_ctrl_line(raw_line)));
                }
            }
            "panel" | "card" => {
                let title = strip_ansi_and_ctrl(attr_or(attrs, "title", kind));
                out_lines.push(if opts.ansi {
                    format!("{pad}┌─ {title} ─┐")
                } else {
                    format!("{pad}+- {title} -+")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "split" => {
                let dir = strip_ansi_and_ctrl(
                    attr(attrs, "dir")
                        .or_else(|| attr(attrs, "direction"))
                        .unwrap_or("h"),
                );
                out_lines.push(format!("{pad}[Split: {dir}]"));
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "status-bar" => {
                let mut t = String::new();
                if let Some(title) = attr_non_empty(attrs, "title") {
                    t.push_str(&strip_ansi_and_ctrl(title));
                    t.push_str(": ");
                }
                flatten_text(node, &mut t);
                let trimmed = t.trim();
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[7m Status: {trimmed} \x1b[0m")
                } else {
                    format!("{pad}[Status] {trimmed}")
                });
            }
            "divider" => out_lines.push(format!("{pad}---")),
            _ => {
                if let Some(title) = attr_non_empty(attrs, "title") {
                    out_lines.push(format!("{pad}== {} ==", strip_ansi_and_ctrl(title)));
                }
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        out_lines.push(format!("{pad}{clean}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_doc(with_wasm_embed: bool) -> SemanticDoc {
        let mut children = vec![
            SemanticDocNode::Element {
                kind: "heading".into(),
                attrs: BTreeMap::from([("level".into(), "1".into())]),
                text: Some("Bulletin".into()),
                children: vec![],
            },
            SemanticDocNode::Element {
                kind: "link".into(),
                attrs: BTreeMap::from([("to".into(), "/thread/1".into())]),
                text: Some("Read Thread".into()),
                children: vec![],
            },
            SemanticDocNode::Element {
                kind: "field".into(),
                attrs: BTreeMap::from([
                    ("name".into(), "pass".into()),
                    ("label".into(), "Passphrase".into()),
                    ("kind".into(), "secret".into()),
                ]),
                text: None,
                children: vec![],
            },
        ];
        if with_wasm_embed {
            children.push(SemanticDocNode::Element {
                kind: "embed-slot".into(),
                attrs: BTreeMap::from([
                    ("kind".into(), "wasm".into()),
                    ("app".into(), "chess".into()),
                    ("slot".into(), "board".into()),
                    ("mode".into(), "embed".into()),
                    ("fallback".into(), "Chess Board (No JS)".into()),
                ]),
                text: None,
                children: vec![],
            });
        }
        SemanticDoc {
            title: "Forum".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::from([("title".into(), "General".into())]),
                text: None,
                children,
            },
            actions: vec![SemanticDocAction {
                id: "new".into(),
                action: "compose".into(),
                label: "New Topic".into(),
            }],
        }
    }

    #[test]
    fn native_html_zero_wasm_and_wasm_in_html_embed() {
        let pure_html = lower_semantic_html(&sample_doc(false), &HtmlLowerOptions::default());
        assert!(pure_html.contains("data-id-surface=\"semantic-native\""));
        assert!(!pure_html.contains("WebAssembly"));
        assert!(!pure_html.contains("roc-wasm-app"));
        assert!(!pure_html.contains("<script"));

        let embed_html = lower_semantic_html(&sample_doc(true), &HtmlLowerOptions::default());
        assert!(embed_html.contains("<roc-wasm-app"));
        assert!(embed_html.contains("<noscript>"));
        assert!(embed_html.contains("Chess Board (No JS)"));
    }

    #[test]
    fn terminal_gopher_and_gemini_lowerings() {
        let doc = sample_doc(true);

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        );
        assert!(!plain.text.contains('\x1b'));
        assert_eq!(plain.links, vec![(1, "/thread/1".to_owned())]);

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.ends_with(".\r\n"));
        assert!(gopher.contains("1Read Thread\t/thread/1\t"));

        let gemini = lower_semantic_gemini(&doc, "/forum");
        assert!(gemini.body.contains("# Forum"));
        assert!(gemini.body.contains("=> /thread/1 Read Thread"));
        assert_eq!(
            gemini.input_prompts,
            vec![(
                "/forum/input/pass".to_owned(),
                "Passphrase".to_owned(),
                true
            )]
        );
    }

    #[test]
    fn native_zero_wasm_lowering_labels_inputs_and_suppresses_wasm_embed() {
        let doc = SemanticDoc {
            title: "Sheets".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    SemanticDocNode::Element {
                        kind: "form".into(),
                        attrs: BTreeMap::from([("action".into(), "set_cell".into())]),
                        text: None,
                        children: vec![SemanticDocNode::Element {
                            kind: "field".into(),
                            attrs: BTreeMap::from([
                                ("name".into(), "cell".into()),
                                ("label".into(), "Cell".into()),
                            ]),
                            text: None,
                            children: vec![],
                        }],
                    },
                    SemanticDocNode::Element {
                        kind: "embed-slot".into(),
                        attrs: BTreeMap::from([
                            ("kind".into(), "wasm".into()),
                            ("app".into(), "chess".into()),
                            ("fallback".into(), "Chess Semantic Fallback".into()),
                        ]),
                        text: None,
                        children: vec![],
                    },
                ],
            },
            actions: vec![SemanticDocAction {
                id: "next".into(),
                action: "next".into(),
                label: "Next".into(),
            }],
        };

        let opts = HtmlLowerOptions {
            action_route: "/native/sheets".to_owned(),
            full_document: false,
            wasm_embed_script: None,
        };
        let html = lower_semantic_html(&doc, &opts);
        assert!(
            html.contains(
                "<form method=\"post\" action=\"/native/sheets\" data-action=\"set_cell\">"
            )
        );
        assert!(html.contains("<label for=\"id-field-cell\">Cell: </label><input id=\"id-field-cell\" type=\"text\" name=\"cell\" value=\"\" aria-label=\"Cell\">"));
        assert!(
            html.contains("<button type=\"submit\" name=\"action\" value=\"next\">Next</button>")
        );
        assert!(!html.contains("<input type=\"hidden\""));
        assert!(!html.contains("<roc-wasm-app"));
        assert!(!html.contains(".wasm"));
        assert!(html.contains("Chess Semantic Fallback"));
    }
}
