//! RFC 1436 Gopher and `text/gemini` Gemtext lowerers for [`SemanticDoc`].
//!
//! Private submodule of [`crate::lower_semantic`], sharing the zero-dependency
//! sanitization and attribute helpers defined in its parent module.

use std::fmt::Write as _;
use std::path::Path;

use super::{
    GeminiLowerOutput, GopherLowerOptions, SemanticDoc, SemanticDocNode, attr, attr_non_empty,
    attr_or, composite, composite_line, flatten_raw_multiline, flatten_text,
    has_interactive_child, is_dialog_open, is_tab_active, is_truthy, parse_table_caps,
    resolve_menu_item_label, resolve_pref_meta, resolve_tab_label, sanitize_gemini_base_route,
    sanitize_gemini_url, sanitize_gemtext_plain_line, sanitize_gemtext_pre_line,
    sanitize_gopher_field, sanitize_route_segment, sanitize_url, sort_table_rows,
    strip_ansi_and_ctrl,
};

// ---------------------------------------------------------------------------
// 3. RFC 1436 Gopher lowerer
// ---------------------------------------------------------------------------

fn push_gopher_info(out: &mut String, display: &str) {
    let clean = sanitize_gopher_field(display);
    let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
}

fn push_gopher_entry(
    out: &mut String,
    item_type: char,
    display: &str,
    selector: &str,
    host: &str,
    port: u16,
) {
    let clean_display = sanitize_gopher_field(display);
    let clean_selector = sanitize_gopher_field(selector);
    let _ = write!(
        out,
        "{item_type}{clean_display}\t{clean_selector}\t{host}\t{port}\r\n"
    );
}

/// Lower a [`SemanticDoc`] into RFC 1436 Gopher menu lines (`i`, `0`, `1`,
/// `7`, `h`, `I`, `g`), ending with the canonical `.\r\n` terminator.
#[must_use]
pub fn lower_semantic_gopher(doc: &SemanticDoc, opts: &GopherLowerOptions) -> String {
    let mut out = String::new();
    let host = sanitize_gopher_field(&opts.host);
    let port = opts.port;
    let base_selector = sanitize_gopher_field(opts.base_selector.trim_end_matches('/'));

    if !doc.title.trim().is_empty() {
        push_gopher_info(&mut out, &doc.title);
    }
    let root = crate::semantic_v2::degrade_cow(&doc.root, crate::semantic_v2::Charset::Ascii);
    lower_gopher_node_inner(&root, opts, &base_selector, &host, port, &mut out);
    for act in &doc.actions {
        let sel = format!(
            "{base_selector}/action/{}",
            sanitize_route_segment(&act.action)
        );
        push_gopher_entry(&mut out, '1', &act.label, &sel, &host, port);
    }
    out.push_str(".\r\n");
    out
}

pub(super) fn lower_gopher_node(
    node: &SemanticDocNode,
    opts: &GopherLowerOptions,
    host: &str,
    port: u16,
    out: &mut String,
) {
    let base_selector = sanitize_gopher_field(opts.base_selector.trim_end_matches('/'));
    lower_gopher_node_inner(node, opts, &base_selector, host, port, out);
}

fn lower_gopher_children(
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &GopherLowerOptions,
    base_selector: &str,
    host: &str,
    port: u16,
    out: &mut String,
) {
    if let Some(t) = text {
        let clean = sanitize_gopher_field(t);
        if !clean.trim().is_empty() {
            push_gopher_info(out, &clean);
        }
    }
    for child in children {
        lower_gopher_node_inner(child, opts, base_selector, host, port, out);
    }
}

fn lower_gopher_node_inner(
    node: &SemanticDocNode,
    opts: &GopherLowerOptions,
    base_selector: &str,
    host: &str,
    port: u16,
    out: &mut String,
) {
    match node {
        SemanticDocNode::Text(s) => {
            let clean = sanitize_gopher_field(s);
            if !clean.trim().is_empty() {
                push_gopher_info(out, &clean);
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" | "page" | "section" | "card" | "panel" => {
                if let Some(title) = attr_non_empty(attrs, "title") {
                    push_gopher_info(out, &format!("=== {} ===", sanitize_gopher_field(title)));
                }
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "nav" => {
                let title =
                    sanitize_gopher_field(attr_non_empty(attrs, "title").unwrap_or("Navigation"));
                push_gopher_info(out, &format!("=== {title} ==="));
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "heading" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    push_gopher_info(out, &format!("=== {clean} ==="));
                }
            }
            "list" | "split" => {
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "item" => {
                if has_interactive_child(children) {
                    if let Some(t) = text {
                        let clean = sanitize_gopher_field(t);
                        if !clean.trim().is_empty() {
                            push_gopher_info(out, &format!("* {clean}"));
                        }
                    }
                    for child in children {
                        lower_gopher_node_inner(child, opts, base_selector, host, port, out);
                    }
                } else {
                    let mut t = String::new();
                    flatten_text(node, &mut t);
                    let clean = sanitize_gopher_field(&t);
                    if !clean.trim().is_empty() {
                        push_gopher_info(out, &format!("* {clean}"));
                    }
                }
            }
            "table" => {
                let table_caps = parse_table_caps(attrs);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    push_gopher_info(
                        out,
                        &format!("=== Table: {} ===", sanitize_gopher_field(title)),
                    );
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_gopher_node_inner(child, opts, base_selector, host, port, out);
                }
            }
            "row" => {
                let cells: Vec<String> = children
                    .iter()
                    .map(|c| {
                        let mut s = String::new();
                        flatten_text(c, &mut s);
                        sanitize_gopher_field(s.trim())
                    })
                    .collect();
                if !cells.is_empty() {
                    push_gopher_info(out, &format!("| {} |", cells.join(" | ")));
                }
            }
            "cell" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(t.trim());
                if !clean.is_empty() {
                    push_gopher_info(out, &clean);
                }
            }
            "image" => {
                let alt = sanitize_gopher_field(attr_or(attrs, "alt", "image"));
                if let Some(src) = attr(attrs, "src").and_then(sanitize_url) {
                    let is_gif = Path::new(&src)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
                    push_gopher_entry(out, if is_gif { 'g' } else { 'I' }, &alt, &src, host, port);
                } else {
                    push_gopher_info(out, &format!("[Image: {alt}]"));
                }
            }
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let target = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_url)
                    .unwrap_or_else(|| "/".to_owned());
                if target.starts_with("http://") || target.starts_with("https://") {
                    push_gopher_entry(out, 'h', &label, &format!("URL:{target}"), host, port);
                } else {
                    let is_text = Path::new(&target).extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("md")
                    });
                    push_gopher_entry(
                        out,
                        if is_text { '0' } else { '1' },
                        &label,
                        &target,
                        host,
                        port,
                    );
                }
            }
            "form" => {
                let title = attr_or(attrs, "title", "Submit Input");
                let selector = match attr(attrs, "action") {
                    Some(u) if u.starts_with('/') => {
                        sanitize_url(u).unwrap_or_else(|| format!("{base_selector}/input"))
                    }
                    Some(logical) if !logical.trim().is_empty() => {
                        format!("{base_selector}/action/{}", sanitize_route_segment(logical))
                    }
                    _ => format!("{base_selector}/input"),
                };
                push_gopher_entry(out, '7', title, &selector, host, port);
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "field" => {
                let name = attr(attrs, "name")
                    .or_else(|| attr(attrs, "id"))
                    .unwrap_or("input");
                let label = attr_or(attrs, "label", name);
                let sel = format!("{base_selector}/input/{}", sanitize_route_segment(name));
                push_gopher_entry(out, '7', label, &sel, host, port);
            }
            "button" => {
                let label = text
                    .as_deref()
                    .or_else(|| attr(attrs, "label"))
                    .unwrap_or("Submit");
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    push_gopher_info(out, &format!("[Button: {}]", sanitize_gopher_field(label)));
                } else {
                    let sel = format!("{base_selector}/action/{}", sanitize_route_segment(action));
                    push_gopher_entry(out, '1', label, &sel, host, port);
                }
            }
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite_line::lower_gopher_composite(
                    composite_kind,
                    attrs,
                    text.as_deref(),
                    children,
                    opts,
                    base_selector,
                    host,
                    port,
                    out,
                );
            }
            "dialog" => {
                if !is_dialog_open(attrs) {
                    return;
                }
                let title =
                    sanitize_gopher_field(attr_non_empty(attrs, "title").unwrap_or("Dialog"));
                push_gopher_info(out, &format!("=== [Dialog] {title} ==="));
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "menu" | "toolbar" | "sidebar" | "tabs" | "master-detail" | "settings" => {
                let (tag, default) = match kind.as_str() {
                    "menu" => ("Menu", "Menu"),
                    "toolbar" => ("Toolbar", "Toolbar"),
                    "sidebar" => ("Sidebar", "Sidebar"),
                    "tabs" => ("Tabs", "Tabs"),
                    "master-detail" => ("Master-Detail", "Master-Detail"),
                    _ => ("Settings", "Settings"),
                };
                let title =
                    sanitize_gopher_field(attr_non_empty(attrs, "title").unwrap_or(default));
                push_gopher_info(out, &format!("=== [{tag}] {title} ==="));
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "menu-item" => {
                let label = resolve_menu_item_label(attrs, text.as_deref());
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    push_gopher_info(out, &format!("* {}", sanitize_gopher_field(label)));
                } else {
                    let sel = format!("{base_selector}/action/{}", sanitize_route_segment(action));
                    push_gopher_entry(out, '1', label, &sel, host, port);
                }
            }
            "tab" => {
                let label = sanitize_gopher_field(resolve_tab_label(attrs, text.as_deref()));
                let display = format!(
                    "{}{label}",
                    if is_tab_active(attrs) {
                        "[Tab *] "
                    } else {
                        "[Tab] "
                    }
                );
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    push_gopher_info(out, &display);
                } else {
                    let sel = format!("{base_selector}/action/{}", sanitize_route_segment(action));
                    push_gopher_entry(out, '1', &display, &sel, host, port);
                }
                for child in children {
                    lower_gopher_node_inner(child, opts, base_selector, host, port, out);
                }
            }
            "detail" => {
                if let Some(t) = attr_non_empty(attrs, "title") {
                    push_gopher_info(out, &format!("[Detail: {}]", sanitize_gopher_field(t)));
                } else {
                    push_gopher_info(out, "[Detail]");
                }
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
            "preference" => {
                let (name, raw_label, raw_kind, raw_val) = resolve_pref_meta(attrs);
                let label = sanitize_gopher_field(raw_label);
                let pref_kind = sanitize_gopher_field(raw_kind);
                let display_val = if pref_kind == "toggle" {
                    if is_truthy(Some(raw_val)) {
                        "on".to_owned()
                    } else {
                        "off".to_owned()
                    }
                } else {
                    sanitize_gopher_field(raw_val)
                };
                let sel = format!("{base_selector}/input/{}", sanitize_route_segment(name));
                push_gopher_entry(
                    out,
                    '7',
                    &format!("{label} ({pref_kind}: {display_val})"),
                    &sel,
                    host,
                    port,
                );
            }
            "alert" => {
                let alert_kind = sanitize_gopher_field(attr_or(attrs, "kind", "info"));
                let mut t = String::new();
                flatten_text(node, &mut t);
                push_gopher_info(
                    out,
                    &format!("[ALERT:{alert_kind}] {}", sanitize_gopher_field(&t)),
                );
            }
            "note" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    push_gopher_info(out, &format!("Note: {clean}"));
                }
            }
            "text" | "strong" | "emphasis" | "code" | "dim" | "opacity" => {
                if has_interactive_child(children) {
                    lower_gopher_children(
                        text.as_deref(),
                        children,
                        opts,
                        base_selector,
                        host,
                        port,
                        out,
                    );
                } else {
                    let mut t = String::new();
                    flatten_text(node, &mut t);
                    let clean = sanitize_gopher_field(&t);
                    if !clean.trim().is_empty() {
                        push_gopher_info(out, &clean);
                    }
                }
            }
            "strike" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    push_gopher_info(out, &format!("~{clean}~"));
                }
            }
            "mark" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    push_gopher_info(out, &format!("[!{clean}]"));
                }
            }
            "pre" => {
                let mut raw = String::new();
                flatten_raw_multiline(node, &mut raw);
                for raw_line in raw.lines() {
                    push_gopher_info(out, raw_line);
                }
            }
            "divider" => push_gopher_info(out, "---"),
            "status-bar" => {
                let mut t = String::new();
                if let Some(title) = attr_non_empty(attrs, "title") {
                    t.push_str(&sanitize_gopher_field(title));
                    t.push_str(": ");
                }
                flatten_text(node, &mut t);
                push_gopher_info(out, &format!("Status: {}", sanitize_gopher_field(t.trim())));
            }
            "embed-slot" => {
                let app = attr_or(attrs, "app", "app");
                let fb = attr_or(attrs, "fallback", app);
                let sel = format!("/apps/{}", sanitize_route_segment(app));
                push_gopher_entry(out, '1', fb, &sel, host, port);
            }
            _ => {
                let clean_kind = sanitize_gopher_field(kind);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    push_gopher_info(
                        out,
                        &format!("[{clean_kind}] {}", sanitize_gopher_field(title)),
                    );
                }
                lower_gopher_children(text.as_deref(), children, opts, base_selector, host, port, out);
            }
        },
    }
}

// ---------------------------------------------------------------------------
// 4. Gemini (text/gemini) lowerer
// ---------------------------------------------------------------------------

/// Lower a [`SemanticDoc`] into `text/gemini` Gemtext (`#`, `*`, `=>`, `>`,
/// ```` ``` ````) plus extracted `10` (normal) / `11` (sensitive) input prompt
/// definitions with strict anti-smuggling sanitization.
#[must_use]
pub fn lower_semantic_gemini(doc: &SemanticDoc, base_route: &str) -> GeminiLowerOutput {
    let clean_base = sanitize_gemini_base_route(base_route);
    let mut body = String::new();
    let mut input_prompts = Vec::new();
    if !doc.title.trim().is_empty() {
        let _ = writeln!(body, "# {}", strip_ansi_and_ctrl(&doc.title));
        body.push('\n');
    }
    let root = crate::semantic_v2::degrade_cow(&doc.root, crate::semantic_v2::Charset::Unicode);
    lower_gemini_node(&root, &clean_base, &mut body, &mut input_prompts);
    for act in &doc.actions {
        let route = format!(
            "{clean_base}/action/{}",
            sanitize_route_segment(&act.action)
        );
        let _ = writeln!(body, "=> {route} {}", strip_ansi_and_ctrl(&act.label));
    }
    GeminiLowerOutput {
        body,
        input_prompts,
    }
}

fn lower_gemini_children(
    text: Option<&str>,
    children: &[SemanticDocNode],
    clean_base: &str,
    body: &mut String,
    prompts: &mut Vec<(String, String, bool)>,
) {
    if let Some(t) = text {
        let clean = sanitize_gemtext_plain_line(t);
        if !clean.trim().is_empty() {
            let _ = writeln!(body, "{clean}");
        }
    }
    for child in children {
        lower_gemini_node(child, clean_base, body, prompts);
    }
}

pub(super) fn lower_gemini_node(
    node: &SemanticDocNode,
    clean_base: &str,
    body: &mut String,
    prompts: &mut Vec<(String, String, bool)>,
) {
    match node {
        SemanticDocNode::Text(s) => {
            let clean = sanitize_gemtext_plain_line(s);
            if !clean.trim().is_empty() {
                let _ = writeln!(body, "{clean}");
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" | "page" | "section" | "card" | "panel" => {
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = writeln!(body, "## {}", strip_ansi_and_ctrl(title));
                }
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "nav" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Navigation"));
                let _ = writeln!(body, "## {title}");
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "heading" => {
                let lvl = attr(attrs, "level")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(2)
                    .clamp(1, 3);
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "{} {t}", "#".repeat(lvl));
                }
            }
            "list" | "split" => {
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "item" => {
                if has_interactive_child(children) {
                    if let Some(t) = text {
                        let clean = strip_ansi_and_ctrl(t);
                        if !clean.trim().is_empty() {
                            let _ = writeln!(body, "* {clean}");
                        }
                    }
                    for child in children {
                        lower_gemini_node(child, clean_base, body, prompts);
                    }
                } else {
                    let mut t = String::new();
                    flatten_text(node, &mut t);
                    if !t.trim().is_empty() {
                        let _ = writeln!(body, "* {t}");
                    }
                }
            }
            "table" => {
                let table_caps = parse_table_caps(attrs);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = writeln!(body, "### {}", strip_ansi_and_ctrl(title));
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_gemini_node(child, clean_base, body, prompts);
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
                    let _ = writeln!(
                        body,
                        "{}",
                        sanitize_gemtext_plain_line(&format!("| {} |", cells.join(" | ")))
                    );
                }
            }
            "cell" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(t.trim()));
                }
            }
            "image" => {
                let alt = strip_ansi_and_ctrl(attr_or(attrs, "alt", "image"));
                if let Some(src) = attr(attrs, "src").and_then(sanitize_gemini_url) {
                    let _ = writeln!(body, "=> {src} [Image] {alt}");
                } else {
                    let _ = writeln!(
                        body,
                        "{}",
                        sanitize_gemtext_plain_line(&format!("[Image: {alt}]"))
                    );
                }
            }
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let target = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_gemini_url)
                    .unwrap_or_else(|| "/".to_owned());
                let _ = writeln!(body, "=> {target} {label}");
            }
            "form" => {
                if let Some(h) =
                    attr_non_empty(attrs, "title").or_else(|| attr_non_empty(attrs, "action"))
                {
                    let _ = writeln!(body, "### Form: {}", strip_ansi_and_ctrl(h));
                }
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "field" => {
                let name = attr(attrs, "name")
                    .or_else(|| attr(attrs, "id"))
                    .unwrap_or("input");
                let label = strip_ansi_and_ctrl(attr_or(attrs, "label", name));
                let sensitive = matches!(attr(attrs, "kind"), Some("secret" | "password"));
                let route = format!("{clean_base}/input/{}", sanitize_route_segment(name));
                prompts.push((route.clone(), label.clone(), sensitive));
                let tag = if sensitive { " [sensitive]" } else { "" };
                let _ = writeln!(body, "=> {route} Input: {label}{tag}");
            }
            "button" => {
                let label = strip_ansi_and_ctrl(
                    text.as_deref()
                        .or_else(|| attr(attrs, "label"))
                        .unwrap_or("Submit"),
                );
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    let _ = writeln!(body, "[Button: {label}]");
                } else {
                    let _ = writeln!(
                        body,
                        "=> {clean_base}/action/{} {label}",
                        sanitize_route_segment(action)
                    );
                }
            }
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite_line::lower_gemini_composite(
                    composite_kind,
                    attrs,
                    text.as_deref(),
                    children,
                    clean_base,
                    body,
                    prompts,
                );
            }
            "dialog" => {
                if !is_dialog_open(attrs) {
                    return;
                }
                let title = strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Dialog"));
                let _ = writeln!(body, "## [Dialog] {title}");
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        let _ = writeln!(body, "> {clean}");
                    }
                }
                for child in children {
                    lower_gemini_node(child, clean_base, body, prompts);
                }
            }
            "menu" | "toolbar" | "sidebar" | "tabs" | "master-detail" | "settings" => {
                let (tag, default) = match kind.as_str() {
                    "menu" => ("Menu", "Menu"),
                    "toolbar" => ("Toolbar", "Toolbar"),
                    "sidebar" => ("Sidebar", "Sidebar"),
                    "tabs" => ("Tabs", "Tabs"),
                    "master-detail" => ("Master-Detail", "Master-Detail"),
                    _ => ("Settings", "Settings"),
                };
                let title = strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or(default));
                let _ = writeln!(body, "## [{tag}] {title}");
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "menu-item" => {
                let label = strip_ansi_and_ctrl(resolve_menu_item_label(attrs, text.as_deref()));
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    let _ = writeln!(body, "* {label}");
                } else {
                    let _ = writeln!(
                        body,
                        "=> {clean_base}/action/{} {label}",
                        sanitize_route_segment(action)
                    );
                }
            }
            "tab" => {
                let label = strip_ansi_and_ctrl(resolve_tab_label(attrs, text.as_deref()));
                let mark = if is_tab_active(attrs) { " *" } else { "" };
                let action = attr_or(attrs, "action", "");
                if action.trim().is_empty() {
                    let _ = writeln!(body, "### [Tab{mark}] {label}");
                } else {
                    let _ = writeln!(
                        body,
                        "=> {clean_base}/action/{} [Tab{mark}] {label}",
                        sanitize_route_segment(action)
                    );
                }
                for child in children {
                    lower_gemini_node(child, clean_base, body, prompts);
                }
            }
            "detail" => {
                if let Some(t) = attr_non_empty(attrs, "title") {
                    let _ = writeln!(body, "### [Detail] {}", strip_ansi_and_ctrl(t));
                } else {
                    body.push_str("### [Detail]\n");
                }
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
            "preference" => {
                let (name, raw_label, raw_kind, raw_val) = resolve_pref_meta(attrs);
                let label = strip_ansi_and_ctrl(raw_label);
                let pref_kind = strip_ansi_and_ctrl(raw_kind);
                let display_val = if pref_kind == "toggle" {
                    if is_truthy(Some(raw_val)) {
                        "on".to_owned()
                    } else {
                        "off".to_owned()
                    }
                } else {
                    strip_ansi_and_ctrl(raw_val)
                };
                let route = format!("{clean_base}/input/{}", sanitize_route_segment(name));
                prompts.push((route.clone(), label.clone(), false));
                let _ = writeln!(
                    body,
                    "=> {route} Preference: {label} ({pref_kind}: {display_val})"
                );
            }
            "alert" => {
                let alert_kind = strip_ansi_and_ctrl(attr_or(attrs, "kind", "info"));
                let mut t = String::new();
                flatten_text(node, &mut t);
                let _ = writeln!(body, "> [ALERT:{alert_kind}] {t}");
            }
            "note" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "> {t}");
                }
            }
            "text" | "strong" | "emphasis" | "dim" | "opacity" => {
                if has_interactive_child(children) {
                    lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
                } else {
                    let mut t = String::new();
                    flatten_text(node, &mut t);
                    if !t.trim().is_empty() {
                        let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(&t));
                    }
                }
            }
            "strike" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(&format!("~{t}~")));
                }
            }
            "mark" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(&format!("[!{t}]")));
                }
            }
            "code" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(&format!("`{t}`")));
                }
            }
            "pre" => {
                let mut raw = String::new();
                flatten_raw_multiline(node, &mut raw);
                body.push_str("```\n");
                for raw_line in raw.lines() {
                    let _ = writeln!(body, "{}", sanitize_gemtext_pre_line(raw_line));
                }
                body.push_str("```\n");
            }
            "divider" => body.push_str("---\n"),
            "status-bar" => {
                let mut t = String::new();
                if let Some(title) = attr_non_empty(attrs, "title") {
                    t.push_str(&strip_ansi_and_ctrl(title));
                    t.push_str(": ");
                }
                flatten_text(node, &mut t);
                let _ = writeln!(body, "> Status: {}", t.trim());
            }
            "embed-slot" => {
                let app = attr_or(attrs, "app", "app");
                let fb = strip_ansi_and_ctrl(attr_or(attrs, "fallback", app));
                let _ = writeln!(body, "=> /apps/{} {fb}", sanitize_route_segment(app));
            }
            _ => {
                let clean_kind = strip_ansi_and_ctrl(kind);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = writeln!(body, "## [{clean_kind}] {}", strip_ansi_and_ctrl(title));
                }
                lower_gemini_children(text.as_deref(), children, clean_base, body, prompts);
            }
        },
    }
}
