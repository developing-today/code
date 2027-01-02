//! Native HTML for the ten `semantic/1` composite kinds that used to fall
//! through to a generic `<section data-kind>` (#21535): `dialog`, `menu`,
//! `menu-item`, `toolbar`, `sidebar`, `tabs`, `tab`, `master-detail`,
//! `detail` and `preference`.
//!
//! Every form works without script. A `dialog` is an open `<dialog>`
//! whose `show` slot decides whether it renders at all (#5849 §8:
//! false means not rendered). A `menu` posts its items' actions through
//! the same action route a `form` uses. `tabs` lists its tabs as in-page
//! links above every panel, so each panel is reachable without a click
//! handler. A `preference` is a native control named by its `bind` slot.
//!
//! The terminal forms follow the same rules in text: a box-drawn dialog,
//! menu items as buttons, numbered tabs, and a preference as one prompt
//! line.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::{
    HtmlLowerContext, SemanticDocNode, TerminalLowerOptions, escape_html, lower_html_node,
    lower_term_node, strip_ansi_and_ctrl,
};

/// The composite kinds this module lowers.
pub(super) const COMPOSITE_KINDS: &[&str] = &[
    "dialog",
    "menu",
    "menu-item",
    "toolbar",
    "sidebar",
    "tabs",
    "tab",
    "master-detail",
    "detail",
    "preference",
];

/// Whether a binding slot's value reads as false: the element it gates
/// is then not rendered or not enabled.
pub(super) fn slot_is_false(value: Option<&String>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "false" | "0" | "no" | "off" | ""))
}

/// Whether a binding slot's value reads as true.
pub(super) fn slot_is_true(value: Option<&String>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "true" | "1" | "yes" | "on"))
}

pub(super) fn dialog_hidden(attrs: &BTreeMap<String, String>) -> bool {
    slot_is_false(attrs.get("show")) || slot_is_false(attrs.get("open"))
}

pub(super) fn is_disabled(attrs: &BTreeMap<String, String>) -> bool {
    slot_is_true(attrs.get("disabled-when")) || slot_is_true(attrs.get("disabled"))
}

pub(super) fn active_tab(attrs: &BTreeMap<String, String>) -> bool {
    slot_is_true(attrs.get("active").or_else(|| attrs.get("selected")))
}

/// An HTML id fragment from free text: ASCII letters, digits, `-` and
/// `_` kept, everything else folded to `-`.
fn slug(raw: &str) -> String {
    let folded: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if folded.is_empty() {
        "x".to_owned()
    } else {
        folded
    }
}

/// The text and children of a node, lowered in order.
fn lower_body(
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    if let Some(t) = text {
        out.push_str(&escape_html(t));
    }
    for child in children {
        lower_html_node(child, opts, out);
    }
}

/// The `title` attribute, or `fallback` when it is missing.
pub(super) fn title_or<'a>(attrs: &'a BTreeMap<String, String>, fallback: &'a str) -> &'a str {
    attrs.get("title").map_or(fallback, String::as_str)
}

/// Lowers one composite kind. The caller dispatches only names in
/// [`COMPOSITE_KINDS`]; anything else is lowered as a plain group.
pub(super) fn lower_html_composite(
    kind: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    match kind {
        "dialog" => lower_dialog(attrs, text, children, opts, out),
        "menu" => lower_menu(attrs, text, children, opts, out),
        "menu-item" => lower_menu_item(attrs, text, out),
        "toolbar" => {
            let label = title_or(attrs, "Toolbar");
            let _ = write!(
                out,
                "<div class=\"id-toolbar\" role=\"toolbar\" aria-label=\"{}\">",
                escape_html(label)
            );
            lower_body(text, children, opts, out);
            out.push_str("</div>");
        }
        "sidebar" => {
            let label = title_or(attrs, "Sidebar");
            let _ = write!(
                out,
                "<aside class=\"id-sidebar\" aria-label=\"{0}\"><h2>{0}</h2>",
                escape_html(label)
            );
            lower_body(text, children, opts, out);
            out.push_str("</aside>");
        }
        "tabs" => lower_tabs(attrs, text, children, opts, out),
        "tab" => lower_tab_panel(attrs, text, children, opts, out, None),
        "master-detail" => {
            let label = title_or(attrs, "Details");
            let _ = write!(
                out,
                "<section class=\"id-master-detail\" aria-label=\"{0}\"><h2>{0}</h2>",
                escape_html(label)
            );
            lower_body(text, children, opts, out);
            out.push_str("</section>");
        }
        "detail" => {
            let label = title_or(attrs, "Detail");
            let _ = write!(
                out,
                "<section class=\"id-detail\" role=\"region\" aria-label=\"{}\">",
                escape_html(label)
            );
            lower_body(text, children, opts, out);
            out.push_str("</section>");
        }
        "preference" => lower_preference(attrs, children, out),
        _ => {
            out.push_str("<div>");
            lower_body(text, children, opts, out);
            out.push_str("</div>");
        }
    }
}

/// `dialog`: an open, non-modal `<dialog>` labelled by its title, or
/// nothing when its `show` slot is false.
fn lower_dialog(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    if dialog_hidden(attrs) {
        return;
    }
    let title = title_or(attrs, "Dialog").trim();
    let title = if title.is_empty() { "Dialog" } else { title };
    // The visible heading and accessible name have the same source. Name
    // this element directly: a title-derived id can collide across dialogs.
    let _ = write!(
        out,
        "<dialog open class=\"id-dialog\" aria-label=\"{0}\"><h2>{0}</h2>",
        escape_html(title)
    );
    lower_body(text, children, opts, out);
    out.push_str("</dialog>");
}

/// `menu`: a `<menu>` of commands inside a form that posts to the
/// document's action route, so each item's button submits its action.
fn lower_menu(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    let label = title_or(attrs, "Menu");
    let action_route = opts.safe_action_route();
    let _ = write!(
        out,
        "<form class=\"id-menu\" method=\"post\" action=\"{}\"><menu aria-label=\"{}\">",
        escape_html(&action_route),
        escape_html(label)
    );
    if let Some(t) = text {
        let _ = write!(out, "<li>{}</li>", escape_html(t));
    }
    for child in children {
        match child {
            SemanticDocNode::Element { kind, .. } if kind == "menu-item" => {
                lower_html_node(child, opts, out);
            }
            SemanticDocNode::Text(s) if s.trim().is_empty() => {}
            other => {
                out.push_str("<li>");
                lower_html_node(other, opts, out);
                out.push_str("</li>");
            }
        }
    }
    out.push_str("</menu></form>");
}

/// `menu-item`: one command as a submit button carrying its action,
/// disabled when its `disabled-when` slot is true.
fn lower_menu_item(attrs: &BTreeMap<String, String>, text: Option<&str>, out: &mut String) {
    let action = attrs.get("action").map_or("", String::as_str);
    let label = text
        .or_else(|| attrs.get("label").map(String::as_str))
        .filter(|l| !l.is_empty())
        .unwrap_or(action);
    let disabled = if is_disabled(attrs) { " disabled" } else { "" };
    let _ = write!(
        out,
        "<li><button type=\"submit\" name=\"action\" value=\"{}\"{disabled}>{}</button></li>",
        escape_html(action),
        escape_html(label)
    );
}

/// `tabs`: in-page links to every tab panel, then the panels in order.
/// Without script each panel stays visible and every link jumps to it.
fn lower_tabs(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    let label = title_or(attrs, "Tabs");
    let _ = write!(
        out,
        "<section class=\"id-tabs\" aria-label=\"{0}\"><h2>{0}</h2>",
        escape_html(label)
    );
    if let Some(t) = text {
        out.push_str(&escape_html(t));
    }
    let tabs: Vec<(usize, &SemanticDocNode)> = children
        .iter()
        .filter(|child| matches!(child, SemanticDocNode::Element { kind, .. } if kind == "tab"))
        .enumerate()
        .collect();
    let base = if tabs.is_empty() {
        String::new()
    } else {
        opts.tab_anchor_base(slug(label))
    };
    if !tabs.is_empty() {
        out.push_str("<nav class=\"id-tab-list\" aria-label=\"");
        out.push_str(&escape_html(label));
        out.push_str("\"><ul>");
        for (index, tab) in &tabs {
            if let SemanticDocNode::Element { attrs, .. } = tab {
                let tab_title = title_or(attrs, "Tab");
                let current = if active_tab(attrs) {
                    r#" aria-current="page""#
                } else {
                    ""
                };
                let _ = write!(
                    out,
                    "<li><a href=\"#{base}-{index}\"{current}>{}</a></li>",
                    escape_html(tab_title)
                );
            }
        }
        out.push_str("</ul></nav>");
    }
    let mut index = 0_usize;
    for child in children {
        match child {
            SemanticDocNode::Element {
                kind,
                attrs: tab_attrs,
                text: tab_text,
                children: tab_children,
            } if kind == "tab" => {
                let id = format!("{base}-{index}");
                lower_tab_panel(
                    tab_attrs,
                    tab_text.as_deref(),
                    tab_children,
                    opts,
                    out,
                    Some(&id),
                );
                index += 1;
            }
            other => lower_html_node(other, opts, out),
        }
    }
    out.push_str("</section>");
}

/// `tab`: one panel headed by its title, with an anchor id when it sits
/// inside `tabs`.
fn lower_tab_panel(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
    id: Option<&str>,
) {
    let title = title_or(attrs, "Tab");
    match id {
        Some(id) => {
            let _ = write!(
                out,
                "<section class=\"id-tab\" id=\"{}\" aria-label=\"{1}\"><h3>{1}</h3>",
                escape_html(id),
                escape_html(title)
            );
        }
        None => {
            let _ = write!(
                out,
                "<section class=\"id-tab\" aria-label=\"{0}\"><h3>{0}</h3>",
                escape_html(title)
            );
        }
    }
    lower_body(text, children, opts, out);
    out.push_str("</section>");
}

/// The allowed values of a `choice` preference: its `item` children's
/// text, or else its `options` attribute split on commas.
fn choice_options(attrs: &BTreeMap<String, String>, children: &[SemanticDocNode]) -> Vec<String> {
    let from_items: Vec<String> = children
        .iter()
        .filter_map(|child| match child {
            SemanticDocNode::Element { kind, text, .. } if kind == "item" => {
                text.as_deref().map(str::to_owned)
            }
            _ => None,
        })
        .collect();
    if !from_items.is_empty() {
        return from_items;
    }
    attrs
        .get("options")
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// `preference`: a labelled native control named by the `bind` slot. A
/// toggle is a checkbox, a choice a select, a text or number an input
/// carrying its length or range constraints.
fn lower_preference(
    attrs: &BTreeMap<String, String>,
    children: &[SemanticDocNode],
    out: &mut String,
) {
    let bind = attrs.get("bind").map_or("preference", String::as_str);
    let label = attrs.get("label").map_or(bind, String::as_str);
    let value = attrs.get("value").map_or("", String::as_str);
    let id = format!("id-pref-{}", slug(bind));
    let disabled = if is_disabled(attrs) { " disabled" } else { "" };
    let _ = write!(
        out,
        "<div class=\"id-preference\"><label for=\"{}\">{}</label>",
        escape_html(&id),
        escape_html(label)
    );
    match attrs.get("kind").map(String::as_str) {
        Some("toggle") => {
            let checked = if slot_is_true(attrs.get("value")) {
                " checked"
            } else {
                ""
            };
            let _ = write!(
                out,
                "<input id=\"{}\" type=\"checkbox\" name=\"{}\" value=\"true\"{checked}{disabled}>",
                escape_html(&id),
                escape_html(bind)
            );
        }
        Some("choice") => {
            let multiple = if slot_is_true(attrs.get("multiple")) {
                " multiple"
            } else {
                ""
            };
            let _ = write!(
                out,
                "<select id=\"{}\" name=\"{}\"{multiple}{disabled}>",
                escape_html(&id),
                escape_html(bind)
            );
            for option in choice_options(attrs, children) {
                let selected = if option == value { " selected" } else { "" };
                let _ = write!(
                    out,
                    "<option value=\"{0}\"{selected}>{0}</option>",
                    escape_html(&option)
                );
            }
            out.push_str("</select>");
        }
        Some("number") => {
            let _ = write!(
                out,
                "<input id=\"{}\" type=\"number\" name=\"{}\" value=\"{}\"",
                escape_html(&id),
                escape_html(bind),
                escape_html(value)
            );
            push_numeric_attr(out, "min", attrs.get("min"));
            push_numeric_attr(out, "max", attrs.get("max"));
            let _ = write!(out, "{disabled}>");
        }
        _ => {
            let _ = write!(
                out,
                "<input id=\"{}\" type=\"text\" name=\"{}\" value=\"{}\"",
                escape_html(&id),
                escape_html(bind),
                escape_html(value)
            );
            push_numeric_attr(out, "minlength", attrs.get("min-length"));
            push_numeric_attr(out, "maxlength", attrs.get("max-length"));
            let _ = write!(out, "{disabled}>");
        }
    }
    out.push_str("</div>");
}

/// Appends ` name="value"` when `value` parses as a number; anything else
/// is dropped rather than echoed into markup.
fn push_numeric_attr(out: &mut String, name: &str, value: Option<&String>) {
    if let Some(v) = value.map(|v| v.trim())
        && v.parse::<f64>().is_ok_and(f64::is_finite)
    {
        let _ = write!(out, " {name}=\"{}\"", escape_html(v));
    }
}

/// Lowers one composite kind for the terminal: box-drawn dialogs, menu
/// items as buttons, numbered tabs, and preferences as filled-in prompts.
/// Plain mode (`ansi = false`) keeps to ASCII.
#[allow(clippy::too_many_arguments)]
pub(super) fn lower_term_composite(
    kind: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    depth: usize,
    opts: TerminalLowerOptions,
    links: &mut Vec<(usize, String)>,
    lines: &mut Vec<String>,
) {
    let pad = "  ".repeat(depth.min(6));
    let title = |fallback: &'static str| strip_ansi_and_ctrl(title_or(attrs, fallback));
    let body = |lines: &mut Vec<String>, links: &mut Vec<(usize, String)>| {
        if let Some(t) = text
            && !t.trim().is_empty()
        {
            lines.push(format!("{pad}  {}", strip_ansi_and_ctrl(t)));
        }
        for child in children {
            lower_term_node(child, depth + 1, opts, links, lines);
        }
    };
    match kind {
        "dialog" => {
            if dialog_hidden(attrs) {
                return;
            }
            let t = title("Dialog");
            if opts.ansi && opts.unicode {
                lines.push(format!("{pad}╔═ {t} ═╗"));
            } else {
                lines.push(format!("{pad}+= {t} =+"));
            }
            body(lines, links);
            lines.push(format!(
                "{pad}{}",
                if opts.ansi && opts.unicode {
                    "╚═══╝"
                } else {
                    "+===+"
                }
            ));
        }
        "menu" => {
            lines.push(format!("{pad}== {} ==", title("Menu")));
            body(lines, links);
        }
        "menu-item" => {
            let action = attrs.get("action").map_or("", String::as_str);
            let label = text
                .or_else(|| attrs.get("label").map(String::as_str))
                .filter(|l| !l.is_empty())
                .unwrap_or(action);
            let disabled = if is_disabled(attrs) {
                " (disabled)"
            } else {
                ""
            };
            lines.push(format!("{pad}< {} >{disabled}", strip_ansi_and_ctrl(label)));
        }
        "toolbar" => {
            lines.push(format!("{pad}[ {} ]", title("Toolbar")));
            body(lines, links);
        }
        "sidebar" => {
            let marker = if opts.ansi && opts.unicode {
                "▌"
            } else {
                "|"
            };
            lines.push(format!("{pad}{marker} {}", title("Sidebar")));
            body(lines, links);
        }
        "tabs" => {
            lines.push(format!("{pad}== {} ==", title("Tabs")));
            let names: Vec<String> = children
                .iter()
                .filter_map(|child| match child {
                    SemanticDocNode::Element { kind, attrs, .. } if kind == "tab" => {
                        let title = strip_ansi_and_ctrl(title_or(attrs, "Tab"));
                        Some(if active_tab(attrs) {
                            format!("* {title}")
                        } else {
                            title
                        })
                    }
                    _ => None,
                })
                .enumerate()
                .map(|(i, name)| format!("{}) {name}", i + 1))
                .collect();
            if !names.is_empty() {
                lines.push(format!("{pad}  {}", names.join("  ")));
            }
            if let Some(t) = text
                && !t.trim().is_empty()
            {
                lines.push(format!("{pad}  {}", strip_ansi_and_ctrl(t)));
            }
            let mut index = 0_usize;
            for child in children {
                match child {
                    SemanticDocNode::Element {
                        kind,
                        attrs: tab_attrs,
                        text: tab_text,
                        children: tab_children,
                    } if kind == "tab" => {
                        index += 1;
                        let inner = "  ".repeat((depth + 1).min(6));
                        lines.push(format!(
                            "{inner}-- {index}) {} --",
                            strip_ansi_and_ctrl(title_or(tab_attrs, "Tab"))
                        ));
                        if let Some(t) = tab_text
                            && !t.trim().is_empty()
                        {
                            lines.push(format!("{inner}  {}", strip_ansi_and_ctrl(t)));
                        }
                        for grandchild in tab_children {
                            lower_term_node(grandchild, depth + 2, opts, links, lines);
                        }
                    }
                    other => lower_term_node(other, depth + 1, opts, links, lines),
                }
            }
        }
        "tab" => {
            lines.push(format!("{pad}-- {} --", title("Tab")));
            body(lines, links);
        }
        "master-detail" => {
            let t = title("Details");
            if opts.ansi && opts.unicode {
                lines.push(format!("{pad}┌─ {t} ─┐"));
            } else {
                lines.push(format!("{pad}+- {t} -+"));
            }
            body(lines, links);
        }
        "detail" => {
            lines.push(format!("{pad}> {}", title("Detail")));
            body(lines, links);
        }
        "preference" => lines.push(format!("{pad}{}", term_preference(attrs, children))),
        _ => body(lines, links),
    }
}

/// One terminal line for a `preference`: a checkbox for a toggle, the
/// chosen value and its options for a choice, a bracketed value with any
/// range for text and number.
pub(super) fn term_preference(
    attrs: &BTreeMap<String, String>,
    children: &[SemanticDocNode],
) -> String {
    let bind = attrs.get("bind").map_or("preference", String::as_str);
    let label = strip_ansi_and_ctrl(attrs.get("label").map_or(bind, String::as_str));
    let value = strip_ansi_and_ctrl(attrs.get("value").map_or("", String::as_str));
    let disabled = if is_disabled(attrs) {
        " (disabled)"
    } else {
        ""
    };
    match attrs.get("kind").map(String::as_str) {
        Some("toggle") => {
            let mark = if slot_is_true(attrs.get("value")) {
                "x"
            } else {
                " "
            };
            format!("[{mark}] {label}{disabled}")
        }
        Some("choice") => {
            let options: Vec<String> = choice_options(attrs, children)
                .into_iter()
                .map(|o| strip_ansi_and_ctrl(&o))
                .collect();
            format!("{label}: [{value}] ({}){disabled}", options.join(" | "))
        }
        Some("number") => {
            let range = match (numeric(attrs.get("min")), numeric(attrs.get("max"))) {
                (Some(lo), Some(hi)) => format!(" ({lo} to {hi})"),
                (Some(lo), None) => format!(" (at least {lo})"),
                (None, Some(hi)) => format!(" (at most {hi})"),
                (None, None) => String::new(),
            };
            format!("{label}: [{value}]{range}{disabled}")
        }
        _ => {
            let limit = numeric(attrs.get("max-length"))
                .map(|max| format!(" (up to {max} characters)"))
                .unwrap_or_default();
            format!("{label}: [{value}]{limit}{disabled}")
        }
    }
}

/// A constraint value when it parses as a finite number.
fn numeric(value: Option<&String>) -> Option<&str> {
    value
        .map(|v| v.trim())
        .filter(|v| v.parse::<f64>().is_ok_and(f64::is_finite))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::super::{SemanticDoc, lower_semantic_html, lower_semantic_terminal};
    use super::*;

    fn el(
        kind: &str,
        attrs: &[(&str, &str)],
        text: Option<&str>,
        children: Vec<SemanticDocNode>,
    ) -> SemanticDocNode {
        SemanticDocNode::Element {
            kind: kind.to_owned(),
            attrs: attrs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            text: text.map(str::to_owned),
            children,
        }
    }

    fn html(node: SemanticDocNode) -> String {
        let doc = SemanticDoc {
            title: "T".to_owned(),
            root: node,
            actions: vec![],
        };
        let opts = super::super::HtmlLowerOptions {
            action_route: "/native/app".to_owned(),
            full_document: false,
            wasm_embed_script: None,
        };
        lower_semantic_html(&doc, &opts)
    }

    #[test]
    fn no_composite_kind_falls_through_to_the_generic_section() {
        for kind in COMPOSITE_KINDS {
            let out = html(el(kind, &[("title", "X"), ("show", "true")], None, vec![]));
            assert!(!out.contains("data-kind="), "{kind}: {out}");
        }
    }

    #[test]
    fn dialog_renders_open_and_hides_when_show_is_false() {
        let shown = html(el(
            "dialog",
            &[("title", "Delete note?"), ("show", "true")],
            Some("This cannot be undone."),
            vec![],
        ));
        assert!(shown.contains("<dialog open class=\"id-dialog\" aria-label=\"Delete note?\">"));
        assert!(shown.contains("<h2>Delete note?</h2>This cannot be undone.</dialog>"));
        let hidden = html(el(
            "dialog",
            &[("title", "Gone"), ("show", "false")],
            Some("x"),
            vec![],
        ));
        assert!(!hidden.contains("<dialog"), "{hidden}");
    }

    #[test]
    fn dialogs_have_independent_names_even_when_titles_cannot_form_distinct_ids() {
        let out = html(el(
            "section",
            &[],
            None,
            vec![
                el("dialog", &[("title", "設定")], None, vec![]),
                el("dialog", &[("title", "説明")], None, vec![]),
                el("dialog", &[("title", "設定")], None, vec![]),
                el("dialog", &[("title", "  \t ")], None, vec![]),
                el("dialog", &[("title", " A \"quote\" & B ")], None, vec![]),
            ],
        ));
        assert_eq!(out.matches("aria-label=\"設定\"><h2>設定</h2>").count(), 2);
        assert!(out.contains("aria-label=\"説明\"><h2>説明</h2>"));
        assert!(out.contains("aria-label=\"Dialog\"><h2>Dialog</h2>"));
        assert!(out.contains(
            "aria-label=\"A &quot;quote&quot; &amp; B\"><h2>A &quot;quote&quot; &amp; B</h2>"
        ));
        assert!(!out.contains("aria-labelledby="));
        assert!(!out.contains("id=\"id-dialog-"));
    }

    #[test]
    fn menu_posts_item_actions_and_honours_disabled_when() {
        let out = html(el(
            "menu",
            &[("title", "File")],
            None,
            vec![
                el("menu-item", &[("action", "save")], Some("Save"), vec![]),
                el(
                    "menu-item",
                    &[("action", "delete"), ("disabled-when", "true")],
                    Some("Delete"),
                    vec![],
                ),
            ],
        ));
        assert!(out.contains("<form class=\"id-menu\" method=\"post\" action=\"/native/app\"><menu aria-label=\"File\">"));
        assert!(out.contains(
            "<li><button type=\"submit\" name=\"action\" value=\"save\">Save</button></li>"
        ));
        assert!(out.contains("value=\"delete\" disabled>Delete</button>"));
        assert!(out.ends_with("</menu></form>") || out.contains("</menu></form>"));
    }

    #[test]
    fn tabs_link_every_panel_and_keep_panels_visible() {
        let out = html(el(
            "tabs",
            &[("title", "Views")],
            None,
            vec![
                el("tab", &[("title", "Board")], Some("b"), vec![]),
                el("tab", &[("title", "List")], Some("l"), vec![]),
            ],
        ));
        assert!(out.contains("<a href=\"#id-tabs-views-0\">Board</a>"));
        assert!(out.contains("<a href=\"#id-tabs-views-1\">List</a>"));
        assert!(out.contains("<section class=\"id-tab\" id=\"id-tabs-views-0\" aria-label=\"Board\"><h3>Board</h3>b</section>"));
        assert!(out.contains("id=\"id-tabs-views-1\""));
    }

    #[test]
    fn tab_links_reach_only_their_own_repeated_or_normalized_group() {
        let nested = el(
            "tabs",
            &[("title", "Views!")],
            None,
            vec![el("tab", &[("title", "Nested")], Some("inner"), vec![])],
        );
        let root = el(
            "document",
            &[],
            None,
            vec![
                el(
                    "tabs",
                    &[("title", "Views?")],
                    None,
                    vec![el("tab", &[("title", "First")], Some("one"), vec![nested])],
                ),
                el(
                    "tabs",
                    &[("title", "Views?")],
                    None,
                    vec![el("tab", &[("title", "Last")], Some("three"), vec![])],
                ),
            ],
        );
        let out = html(root.clone());
        assert_eq!(out, html(root));
        for (anchor, title, body) in [
            ("id-tabs-views--0", "First", "one"),
            ("id-tab-group-views--2-0", "Nested", "inner"),
            ("id-tab-group-views--3-0", "Last", "three"),
        ] {
            assert_eq!(out.matches(&format!(r#"id="{anchor}""#)).count(), 1);
            assert!(out.contains(&format!(r##"<a href="#{anchor}">{title}</a>"##)));
            assert!(out.contains(&format!(
                r#"<section class="id-tab" id="{anchor}" aria-label="{title}"><h3>{title}</h3>{body}"#
            )));
        }
    }

    #[test]
    fn landmarks_for_toolbar_sidebar_and_master_detail() {
        assert!(
            html(el("toolbar", &[("title", "Edit")], None, vec![]))
                .contains("role=\"toolbar\" aria-label=\"Edit\"")
        );
        assert!(
            html(el("sidebar", &[("title", "Rooms")], None, vec![])).contains(
                "<aside class=\"id-sidebar\" aria-label=\"Rooms\"><h2>Rooms</h2></aside>"
            )
        );
        let md = html(el(
            "master-detail",
            &[("title", "Mail")],
            None,
            vec![el("detail", &[], Some("body"), vec![])],
        ));
        assert!(md.contains("<section class=\"id-master-detail\" aria-label=\"Mail\">"));
        assert!(md.contains(
            "<section class=\"id-detail\" role=\"region\" aria-label=\"Detail\">body</section>"
        ));
    }

    #[test]
    fn preferences_lower_to_native_controls() {
        let toggle = html(el(
            "preference",
            &[
                ("kind", "toggle"),
                ("label", "Dark mode"),
                ("bind", "ui.dark"),
                ("value", "true"),
            ],
            None,
            vec![],
        ));
        assert!(toggle.contains("<label for=\"id-pref-ui-dark\">Dark mode</label><input id=\"id-pref-ui-dark\" type=\"checkbox\" name=\"ui.dark\" value=\"true\" checked>"));
        let choice = html(el(
            "preference",
            &[
                ("kind", "choice"),
                ("label", "Lang"),
                ("bind", "ui.lang"),
                ("options", "en, fr"),
                ("value", "fr"),
            ],
            None,
            vec![],
        ));
        assert!(choice.contains("<select id=\"id-pref-ui-lang\" name=\"ui.lang\"><option value=\"en\">en</option><option value=\"fr\" selected>fr</option></select>"));
        let number = html(el(
            "preference",
            &[
                ("kind", "number"),
                ("label", "Size"),
                ("bind", "ui.size"),
                ("min", "8"),
                ("max", "x\"><script>"),
            ],
            None,
            vec![],
        ));
        assert!(
            number.contains("type=\"number\" name=\"ui.size\" value=\"\" min=\"8\">"),
            "{number}"
        );
        assert!(!number.contains("<script>"));
        let text = html(el(
            "preference",
            &[
                ("kind", "text"),
                ("label", "Name"),
                ("bind", "me.name"),
                ("max-length", "40"),
            ],
            None,
            vec![],
        ));
        assert!(text.contains("type=\"text\" name=\"me.name\" value=\"\" maxlength=\"40\">"));
    }

    #[test]
    fn titles_and_actions_are_escaped() {
        let out = html(el(
            "menu",
            &[("title", "<b>")],
            None,
            vec![el("menu-item", &[("action", "a\"b")], Some("<x>"), vec![])],
        ));
        assert!(out.contains("aria-label=\"&lt;b&gt;\""));
        assert!(out.contains("value=\"a&quot;b\">&lt;x&gt;</button>"));
    }

    fn term(node: SemanticDocNode, ansi: bool) -> String {
        let doc = SemanticDoc {
            title: String::new(),
            root: node,
            actions: vec![],
        };
        lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 40,
                ansi,
                unicode: true,
            },
        )
        .text
    }

    #[test]
    fn terminal_lowers_every_composite_kind_without_escapes_in_plain_mode() {
        for kind in COMPOSITE_KINDS {
            let out = term(
                el(
                    kind,
                    &[
                        ("title", "X"),
                        ("show", "true"),
                        ("kind", "toggle"),
                        ("label", "X"),
                        ("bind", "x"),
                        ("action", "x"),
                    ],
                    None,
                    vec![],
                ),
                false,
            );
            assert!(!out.contains('\u{1b}'), "{kind}: {out}");
            assert!(!out.trim().is_empty(), "{kind} rendered nothing");
        }
    }

    #[test]
    fn terminal_dialog_menu_and_tabs() {
        let dialog = term(
            el(
                "dialog",
                &[("title", "Delete?"), ("show", "true")],
                Some("Sure?"),
                vec![],
            ),
            false,
        );
        assert_eq!(dialog, "+= Delete? =+\n  Sure?\n+===+");
        assert_eq!(
            term(
                el(
                    "dialog",
                    &[("title", "Gone"), ("show", "false")],
                    None,
                    vec![]
                ),
                false
            ),
            ""
        );
        let menu = term(
            el(
                "menu",
                &[("title", "File")],
                None,
                vec![
                    el("menu-item", &[("action", "save")], Some("Save"), vec![]),
                    el(
                        "menu-item",
                        &[("action", "rm"), ("disabled-when", "true")],
                        Some("Delete"),
                        vec![],
                    ),
                ],
            ),
            false,
        );
        assert_eq!(menu, "== File ==\n  < Save >\n  < Delete > (disabled)");
        let tabs = term(
            el(
                "tabs",
                &[("title", "Views")],
                None,
                vec![
                    el("tab", &[("title", "Board")], Some("b"), vec![]),
                    el("tab", &[("title", "List")], Some("l"), vec![]),
                ],
            ),
            false,
        );
        assert_eq!(
            tabs,
            "== Views ==\n  1) Board  2) List\n  -- 1) Board --\n    b\n  -- 2) List --\n    l"
        );
    }

    #[test]
    fn terminal_preferences_are_one_prompt_line() {
        let line = |attrs: &[(&str, &str)]| term(el("preference", attrs, None, vec![]), false);
        assert_eq!(
            line(&[
                ("kind", "toggle"),
                ("label", "Dark"),
                ("bind", "d"),
                ("value", "true")
            ]),
            "[x] Dark"
        );
        assert_eq!(
            line(&[
                ("kind", "choice"),
                ("label", "Lang"),
                ("bind", "l"),
                ("options", "en,fr"),
                ("value", "fr")
            ]),
            "Lang: [fr] (en | fr)"
        );
        assert_eq!(
            line(&[
                ("kind", "number"),
                ("label", "Size"),
                ("bind", "s"),
                ("min", "8"),
                ("max", "nope")
            ]),
            "Size: [] (at least 8)"
        );
        assert_eq!(
            line(&[
                ("kind", "text"),
                ("label", "Name"),
                ("bind", "n"),
                ("max-length", "40"),
                ("disabled-when", "true")
            ]),
            "Name: [] (up to 40 characters) (disabled)"
        );
    }
}
