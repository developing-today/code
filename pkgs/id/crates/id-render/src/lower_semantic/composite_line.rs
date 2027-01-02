//! Gopher and Gemini forms for the ten `semantic/1` composite kinds
//! (#21535 slice 3), next to the HTML and terminal forms in
//! [`super::composite`].
//!
//! Both protocols are line based and have no widgets, so each kind keeps
//! the shape the terminal form gives it and maps its commands onto the
//! one interactive primitive the protocol has:
//!
//! - A `menu-item` becomes a link to the document's action route, the
//!   same `…/action/<name>` route the document's own actions use. A
//!   disabled item, or one with no action, is plain text.
//! - A `preference` shows its current value as one line, then offers a
//!   Gopher search item (type `7`) or a Gemini input prompt on
//!   `…/input/<bind>`, the route a `field` already uses. A disabled
//!   preference offers no prompt.
//! - A `dialog` whose `show` slot is false is not rendered.
//! - `tabs` lists its tabs by number, then every panel in order.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::composite::{active_tab, dialog_hidden, is_disabled, term_preference, title_or};
use super::protocols::{lower_gemini_node, lower_gopher_node};
use super::{
    SemanticDocNode, sanitize_gemtext_plain_line, sanitize_gopher_field, sanitize_route_segment,
    strip_ansi_and_ctrl,
};

/// A `menu-item`'s label: its text, else its `label` attribute, else its
/// action name.
fn item_label<'a>(attrs: &'a BTreeMap<String, String>, text: Option<&'a str>) -> &'a str {
    let action = attrs.get("action").map_or("", String::as_str);
    text.or_else(|| attrs.get("label").map(String::as_str))
        .filter(|l| !l.is_empty())
        .unwrap_or(action)
}

/// The titles of the `tab` children of a `tabs`, numbered from 1.
fn numbered_tabs(children: &[SemanticDocNode]) -> Vec<String> {
    children
        .iter()
        .filter_map(|child| match child {
            SemanticDocNode::Element { kind, attrs, .. } if kind == "tab" => {
                Some(title_or(attrs, "Tab"))
            }
            _ => None,
        })
        .enumerate()
        .map(|(i, name)| format!("{}) {name}", i + 1))
        .collect()
}

/// A route under `base` for one action or input name.
fn route(base: &str, segment: &str, name: &str) -> String {
    format!(
        "{}/{segment}/{}",
        base.trim_end_matches('/'),
        sanitize_route_segment(name)
    )
}

/// Keep explicit tab actions alongside the numbered, readable panels.
fn tab_action(attrs: &BTreeMap<String, String>, base: &str) -> Option<(String, String)> {
    if is_disabled(attrs) {
        return None;
    }
    let action = attrs
        .get("action")
        .filter(|value| !value.trim().is_empty())?;
    let marker = if active_tab(attrs) { " *" } else { "" };
    let label = format!("[Tab{marker}] {}", title_or(attrs, "Tab"));
    Some((route(base, "action", action), label))
}

/// One Gopher informational line (type `i`).
fn info(out: &mut String, line: &str) {
    let clean = sanitize_gopher_field(line);
    let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
}

/// Lowers one composite kind to RFC 1436 menu lines. The caller
/// dispatches only names in [`super::composite::COMPOSITE_KINDS`].
#[allow(clippy::too_many_arguments)]
pub(super) fn lower_gopher_composite(
    kind: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    base_selector: &str,
    host: &str,
    port: u16,
    out: &mut String,
) {
    let body = |out: &mut String| {
        if let Some(t) = text
            && !t.trim().is_empty()
        {
            info(out, t);
        }
        for child in children {
            lower_gopher_node(child, base_selector, host, port, out);
        }
    };
    match kind {
        "dialog" => {
            if dialog_hidden(attrs) {
                return;
            }
            info(out, &format!("+= {} =+", title_or(attrs, "Dialog")));
            body(out);
            info(out, "+===+");
        }
        "menu" => {
            info(out, &format!("== {} ==", title_or(attrs, "Menu")));
            body(out);
        }
        "menu-item" => {
            let action = attrs.get("action").map_or("", String::as_str);
            let label = item_label(attrs, text);
            let disabled = is_disabled(attrs);
            if disabled || action.trim().is_empty() {
                let suffix = if disabled { " (disabled)" } else { "" };
                info(out, &format!("< {label} >{suffix}"));
            } else {
                let selector = route(base_selector, "action", &sanitize_gopher_field(action));
                let _ = write!(
                    out,
                    "1{}\t{selector}\t{host}\t{port}\r\n",
                    sanitize_gopher_field(label)
                );
            }
        }
        "toolbar" => {
            info(out, &format!("[ {} ]", title_or(attrs, "Toolbar")));
            body(out);
        }
        "sidebar" => {
            info(out, &format!("| {}", title_or(attrs, "Sidebar")));
            body(out);
        }
        "tabs" => {
            info(out, &format!("== {} ==", title_or(attrs, "Tabs")));
            let names = numbered_tabs(children);
            if !names.is_empty() {
                info(out, &format!("  {}", names.join("  ")));
            }
            if let Some(t) = text
                && !t.trim().is_empty()
            {
                info(out, t);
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
                        if let Some((target, label)) = tab_action(tab_attrs, base_selector) {
                            let label = sanitize_gopher_field(&label);
                            let _ = write!(out, "1{label}\t{target}\t{host}\t{port}\r\n");
                        }
                        index += 1;
                        info(
                            out,
                            &format!("-- {index}) {} --", title_or(tab_attrs, "Tab")),
                        );
                        if let Some(t) = tab_text
                            && !t.trim().is_empty()
                        {
                            info(out, t);
                        }
                        for grandchild in tab_children {
                            lower_gopher_node(grandchild, base_selector, host, port, out);
                        }
                    }
                    other => lower_gopher_node(other, base_selector, host, port, out),
                }
            }
        }
        "tab" => {
            info(out, &format!("-- {} --", title_or(attrs, "Tab")));
            body(out);
        }
        "master-detail" => {
            info(out, &format!("+- {} -+", title_or(attrs, "Details")));
            body(out);
        }
        "detail" => {
            info(out, &format!("> {}", title_or(attrs, "Detail")));
            body(out);
        }
        "preference" => {
            info(out, &term_preference(attrs, children));
            if !is_disabled(attrs) {
                let bind = attrs.get("bind").map_or("preference", String::as_str);
                let label = attrs.get("label").map_or(bind, String::as_str);
                let selector = route(base_selector, "input", &sanitize_gopher_field(bind));
                let _ = write!(
                    out,
                    "7Set {}\t{selector}\t{host}\t{port}\r\n",
                    sanitize_gopher_field(label)
                );
            }
        }
        _ => body(out),
    }
}

/// Lowers one composite kind to Gemtext, adding an input prompt for each
/// enabled `preference`. The caller dispatches only names in
/// [`super::composite::COMPOSITE_KINDS`].
pub(super) fn lower_gemini_composite(
    kind: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    base_route: &str,
    body: &mut String,
    prompts: &mut Vec<(String, String, bool)>,
) {
    let inner = |body: &mut String, prompts: &mut Vec<(String, String, bool)>| {
        if let Some(t) = text
            && !t.trim().is_empty()
        {
            let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(t));
        }
        for child in children {
            lower_gemini_node(child, base_route, body, prompts);
        }
    };
    let heading = |body: &mut String, level: &str, fallback: &str| {
        let _ = writeln!(
            body,
            "{level} {}",
            strip_ansi_and_ctrl(title_or(attrs, fallback))
        );
    };
    match kind {
        "dialog" => {
            if dialog_hidden(attrs) {
                return;
            }
            heading(body, "##", "Dialog");
            inner(body, prompts);
        }
        "menu" => {
            heading(body, "##", "Menu");
            inner(body, prompts);
        }
        "menu-item" => {
            let action = attrs.get("action").map_or("", String::as_str);
            let label = strip_ansi_and_ctrl(item_label(attrs, text));
            let disabled = is_disabled(attrs);
            if disabled || action.trim().is_empty() {
                let suffix = if disabled { " (disabled)" } else { "" };
                let _ = writeln!(body, "* {label}{suffix}");
            } else {
                let target = route(base_route, "action", &sanitize_route_segment(action));
                let _ = writeln!(body, "=> {target} {label}");
            }
        }
        "toolbar" => {
            heading(body, "###", "Toolbar");
            inner(body, prompts);
        }
        "sidebar" => {
            heading(body, "##", "Sidebar");
            inner(body, prompts);
        }
        "tabs" => {
            heading(body, "##", "Tabs");
            for name in numbered_tabs(children) {
                let _ = writeln!(body, "* {}", strip_ansi_and_ctrl(&name));
            }
            if let Some(t) = text
                && !t.trim().is_empty()
            {
                let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(t));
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
                        if let Some((target, label)) = tab_action(tab_attrs, base_route) {
                            let _ = writeln!(body, "=> {target} {}", strip_ansi_and_ctrl(&label));
                        }
                        index += 1;
                        let _ = writeln!(
                            body,
                            "### {index}) {}",
                            strip_ansi_and_ctrl(title_or(tab_attrs, "Tab"))
                        );
                        if let Some(t) = tab_text
                            && !t.trim().is_empty()
                        {
                            let _ = writeln!(body, "{}", sanitize_gemtext_plain_line(t));
                        }
                        for grandchild in tab_children {
                            lower_gemini_node(grandchild, base_route, body, prompts);
                        }
                    }
                    other => lower_gemini_node(other, base_route, body, prompts),
                }
            }
        }
        "tab" => {
            heading(body, "###", "Tab");
            inner(body, prompts);
        }
        "master-detail" => {
            heading(body, "##", "Details");
            inner(body, prompts);
        }
        "detail" => {
            heading(body, "###", "Detail");
            inner(body, prompts);
        }
        "preference" => {
            let line = term_preference(attrs, children);
            if is_disabled(attrs) {
                let _ = writeln!(body, "* {line}");
            } else {
                let bind = attrs.get("bind").map_or("preference", String::as_str);
                let target = route(base_route, "input", &sanitize_route_segment(bind));
                prompts.push((target.clone(), line.clone(), false));
                let _ = writeln!(body, "=> {target} Set: {line}");
            }
        }
        _ => inner(body, prompts),
    }
}

#[cfg(test)]
mod tests {
    use super::super::composite::COMPOSITE_KINDS;
    use super::super::{
        GopherLowerOptions, SemanticDoc, lower_semantic_gemini, lower_semantic_gopher,
    };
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

    fn doc(node: SemanticDocNode) -> SemanticDoc {
        SemanticDoc {
            title: String::new(),
            root: node,
            actions: vec![],
        }
    }

    fn gopher(node: SemanticDocNode) -> String {
        let opts = GopherLowerOptions {
            host: "example.test".to_owned(),
            port: 70,
            base_selector: "/apps/notes".to_owned(),
        };
        lower_semantic_gopher(&doc(node), &opts)
    }

    fn gemini(node: SemanticDocNode) -> (String, Vec<(String, String, bool)>) {
        let out = lower_semantic_gemini(&doc(node), "/apps/notes");
        (out.body, out.input_prompts)
    }

    fn menu() -> SemanticDocNode {
        el(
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
        )
    }

    fn tabs() -> SemanticDocNode {
        el(
            "tabs",
            &[("title", "Views")],
            None,
            vec![
                el("tab", &[("title", "Inbox")], Some("3 new"), vec![]),
                el("tab", &[("title", "Sent")], None, vec![]),
            ],
        )
    }

    #[test]
    fn every_kind_lowers_to_well_formed_gopher_lines() {
        for kind in COMPOSITE_KINDS {
            let out = gopher(el(kind, &[("title", "X"), ("action", "go")], None, vec![]));
            assert!(out.ends_with(".\r\n"), "{kind}: {out}");
            for line in out.trim_end_matches(".\r\n").split("\r\n") {
                if line.is_empty() {
                    continue;
                }
                assert_eq!(line.matches('\t').count(), 3, "{kind}: {line:?}");
            }
            assert!(out.len() > ".\r\n".len(), "{kind} rendered nothing");
        }
    }

    #[test]
    fn gopher_menu_items_link_to_the_action_route() {
        let out = gopher(menu());
        assert!(out.contains("i== File ==\tfake\t(NULL)\t0\r\n"), "{out}");
        assert!(
            out.contains("1Save\t/apps/notes/action/save\texample.test\t70\r\n"),
            "{out}"
        );
        assert!(out.contains("i< Delete > (disabled)\t"), "{out}");
        assert!(!out.contains("/action/delete"), "{out}");
    }

    #[test]
    fn gopher_tabs_number_every_panel() {
        let out = gopher(tabs());
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[0], "i== Views ==\tfake\t(NULL)\t0");
        assert_eq!(lines[1], "i  1) Inbox  2) Sent\tfake\t(NULL)\t0");
        assert_eq!(lines[2], "i-- 1) Inbox --\tfake\t(NULL)\t0");
        assert_eq!(lines[3], "i3 new\tfake\t(NULL)\t0");
        assert_eq!(lines[4], "i-- 2) Sent --\tfake\t(NULL)\t0");
    }

    #[test]
    fn gopher_preference_offers_a_search_item_unless_disabled() {
        let pref = |extra: &[(&str, &str)]| {
            let mut attrs = vec![
                ("kind", "choice"),
                ("bind", "theme"),
                ("label", "Theme"),
                ("value", "dark"),
                ("options", "light, dark"),
            ];
            attrs.extend_from_slice(extra);
            gopher(el("preference", &attrs, None, vec![]))
        };
        let out = pref(&[]);
        assert!(out.contains("iTheme: [dark] (light | dark)\t"), "{out}");
        assert!(
            out.contains("7Set Theme\t/apps/notes/input/theme\texample.test\t70\r\n"),
            "{out}"
        );
        let off = pref(&[("disabled-when", "true")]);
        assert!(off.contains("(disabled)"), "{off}");
        assert!(!off.contains("\r\n7"), "{off}");
    }

    #[test]
    fn hidden_dialog_renders_nothing_on_either_protocol() {
        let dialog = || {
            el(
                "dialog",
                &[("title", "Confirm"), ("show", "false")],
                Some("Sure?"),
                vec![],
            )
        };
        assert_eq!(gopher(dialog()), ".\r\n");
        assert_eq!(gemini(dialog()).0, "");
        let shown = el("dialog", &[("title", "Confirm")], Some("Sure?"), vec![]);
        assert!(gopher(shown.clone()).contains("i+= Confirm =+\t"));
        assert_eq!(gemini(shown).0, "## Confirm\nSure?\n");
    }

    #[test]
    fn gemini_menu_items_link_to_the_action_route() {
        let (body, prompts) = gemini(menu());
        assert_eq!(
            body,
            "## File\n=> /apps/notes/action/save Save\n* Delete (disabled)\n"
        );
        assert!(prompts.is_empty(), "{prompts:?}");
    }

    #[test]
    fn gemini_tabs_list_then_head_each_panel() {
        let (body, _) = gemini(tabs());
        assert_eq!(
            body,
            "## Views\n* 1) Inbox\n* 2) Sent\n### 1) Inbox\n3 new\n### 2) Sent\n"
        );
    }

    #[test]
    fn gemini_preference_registers_an_input_prompt() {
        let pref = el(
            "preference",
            &[
                ("kind", "number"),
                ("bind", "size"),
                ("label", "Font size"),
                ("value", "12"),
                ("min", "8"),
                ("max", "16"),
            ],
            None,
            vec![],
        );
        let (body, prompts) = gemini(pref);
        assert_eq!(
            body,
            "=> /apps/notes/input/size Set: Font size: [12] (8 to 16)\n"
        );
        assert_eq!(
            prompts,
            vec![(
                "/apps/notes/input/size".to_owned(),
                "Font size: [12] (8 to 16)".to_owned(),
                false
            )]
        );
        let off = el(
            "preference",
            &[
                ("kind", "toggle"),
                ("bind", "dark"),
                ("label", "Dark"),
                ("disabled-when", "yes"),
            ],
            None,
            vec![],
        );
        let (body, prompts) = gemini(off);
        assert_eq!(body, "* [ ] Dark (disabled)\n");
        assert!(prompts.is_empty(), "{prompts:?}");
    }

    #[test]
    fn gopher_fields_drop_tabs_and_control_characters() {
        let out = gopher(el(
            "menu-item",
            &[("action", "a\tb")],
            Some("Bad\tLabel\u{7}"),
            vec![],
        ));
        assert!(
            out.starts_with("1BadLabel\t/apps/notes/action/ab\texample.test\t70\r\n"),
            "{out}"
        );
    }
}
