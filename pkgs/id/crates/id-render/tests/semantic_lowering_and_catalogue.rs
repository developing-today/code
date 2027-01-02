#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Comprehensive integration suite for R12-M4 (`Refs #18437`, Pass 3B):
//! - Live 3-way 39-element vocabulary bijection (`id-core` `ALLOWED_SEMANTIC_KINDS`
//!   ↔ `id-render` `vocabulary::REGISTRY` ↔ `id-render` `translatability::CATALOGUE`),
//! - Complete `web_table` / `native_table` / `gui_table` table coverage,
//! - Exhaustive lowering of all 10 fallthrough elements + `settings` + all 39
//!   portable kinds across HTML5, Terminal (ANSI + Plain), Gopher, and Gemini,
//! - Adversarial XSS, ANSI/CSI/OSC/C1, RFC 1436 Gopher, and Gemtext smuggling tests,
//! - Full 39 × 7 = 273 Component Translatability Catalogue query & audit checks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use id_render::lower_semantic::{
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode,
    TerminalLowerOptions, lower_semantic_gemini, lower_semantic_gopher, lower_semantic_html,
    lower_semantic_terminal,
};
use id_render::translatability::{
    self, CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT,
};
use id_render::{gui_table, native_table, parse_and_validate, vocabulary, web_table};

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

fn doc_with_root(title: &str, root: SemanticDocNode) -> SemanticDoc {
    SemanticDoc {
        title: title.to_owned(),
        root,
        actions: Vec::new(),
    }
}

/// Strict RFC 1436 Gopher menu structural & security validator.
fn assert_strict_gopher_menu(raw: &str) {
    assert!(
        !raw.contains('\x1b'),
        "Gopher output leaked raw ESC (0x1B): {raw:?}"
    );
    assert!(
        !raw.contains('\u{009b}'),
        "Gopher output leaked 8-bit CSI (U+009B): {raw:?}"
    );
    assert!(
        raw.ends_with(".\r\n"),
        "Gopher menu must terminate with .\\r\\n: {raw:?}"
    );

    let without_term = raw.strip_suffix(".\r\n").unwrap();
    if without_term.is_empty() {
        return;
    }
    assert!(
        without_term.ends_with("\r\n"),
        "Non-empty Gopher menu must end each line with CRLF: {raw:?}"
    );

    // Ensure zero bare CR or bare LF anywhere.
    let bytes = raw.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'\r' {
            assert_eq!(
                bytes.get(idx + 1).copied(),
                Some(b'\n'),
                "bare CR at byte {idx} in Gopher output"
            );
        }
        if b == b'\n' {
            assert!(
                idx > 0 && bytes[idx - 1] == b'\r',
                "bare LF at byte {idx} in Gopher output"
            );
        }
    }

    let valid_types = ['i', '0', '1', '3', '7', 'g', 'h', 'I', '9'];
    for line in without_term.strip_suffix("\r\n").unwrap().split("\r\n") {
        assert_ne!(line, ".", "interior '.' terminator smuggling detected");
        assert!(
            !line.is_empty(),
            "empty interior line in Gopher menu: {raw:?}"
        );
        let item_type = line.chars().next().unwrap();
        assert!(
            valid_types.contains(&item_type),
            "unexpected Gopher item type {item_type:?} in line {line:?}"
        );
        let fields: Vec<&str> = line[item_type.len_utf8()..].split('\t').collect();
        assert_eq!(
            fields.len(),
            4,
            "Gopher line must have exactly 4 tab-separated fields: {line:?}"
        );
        let port: u16 = fields[3]
            .parse()
            .unwrap_or_else(|_| panic!("invalid Gopher port in line {line:?}"));
        if item_type == 'i' {
            assert_eq!(port, 0);
        }
    }
}

fn parse_allowed_semantic_kinds_from_id_core() -> Vec<String> {
    let semantic_rs =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../id-core/src/world_presentation/semantic.rs");
    let source = std::fs::read_to_string(&semantic_rs).unwrap_or_else(|err| {
        panic!(
            "failed to read semantic.rs at {}: {err}",
            semantic_rs.display()
        )
    });

    let start = source
        .find("pub const ALLOWED_SEMANTIC_KINDS: &[&str] = &[")
        .expect("ALLOWED_SEMANTIC_KINDS declaration missing in semantic.rs");
    let rest = &source[start..];
    let end = rest
        .find("\n];")
        .expect("ALLOWED_SEMANTIC_KINDS closing delimiter missing in semantic.rs");
    let body = &rest[..end];

    let mut kinds = Vec::new();
    for raw_line in body.lines().skip(1) {
        let uncommented = raw_line.split("//").next().unwrap_or("");
        let mut cursor = uncommented;
        while let Some(open) = cursor.find('"') {
            let after_open = &cursor[open + 1..];
            let close = after_open
                .find('"')
                .expect("unterminated string literal in ALLOWED_SEMANTIC_KINDS");
            kinds.push(after_open[..close].to_owned());
            cursor = &after_open[close + 1..];
        }
    }
    kinds
}

// ===========================================================================
// Group 1: Live 3-Way 39-Element Bijection & Table Coverage
// ===========================================================================

#[test]
fn three_way_39_element_vocabulary_bijection_and_table_coverage() {
    assert_eq!(translatability::validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(CATALOGUE.len(), 39);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(vocabulary::REGISTRY.len(), 41);
    assert_eq!(vocabulary::NON_PORTABLE_KINDS, &["conditional", "raw"]);
    assert!(!vocabulary::is_portable_kind("conditional"));
    assert!(!vocabulary::is_portable_kind("raw"));
    assert!(!vocabulary::is_portable_kind("nonexistent"));

    let allowed_vec = parse_allowed_semantic_kinds_from_id_core();
    assert_eq!(
        allowed_vec.len(),
        39,
        "ALLOWED_SEMANTIC_KINDS must have exactly 39 entries"
    );
    let allowed_set: BTreeSet<String> = allowed_vec.iter().cloned().collect();
    assert_eq!(
        allowed_set.len(),
        allowed_vec.len(),
        "ALLOWED_SEMANTIC_KINDS must contain zero duplicates"
    );

    let registry_portable: BTreeSet<String> = vocabulary::REGISTRY
        .iter()
        .filter(|spec| vocabulary::is_portable_kind(spec.name))
        .map(|spec| spec.name.to_owned())
        .collect();
    let catalogue_set: BTreeSet<String> = CATALOGUE.iter().map(|r| r.kind.to_owned()).collect();

    assert_eq!(registry_portable.len(), 39);
    assert_eq!(catalogue_set.len(), 39);
    assert_eq!(
        allowed_set, registry_portable,
        "id-core ALLOWED_SEMANTIC_KINDS must equal id-render vocabulary::REGISTRY portable kinds"
    );
    assert_eq!(
        registry_portable, catalogue_set,
        "vocabulary::REGISTRY portable kinds must equal translatability::CATALOGUE kinds"
    );

    // Every single one of the 39 portable kinds must resolve cleanly in web_table
    // and native_table without silent defaults.
    for kind in &catalogue_set {
        let web_mapped = web_table::element_row(kind).is_some()
            || web_table::variant_tag(kind, Some("1")).is_some()
            || web_table::variant_tag(kind, Some("unordered")).is_some()
            || web_table::variant_tag(kind, Some("text")).is_some()
            || web_table::variant_tag(kind, Some("info")).is_some()
            || web_table::variant_tag(kind, Some("data")).is_some();
        assert!(
            web_mapped,
            "portable kind {kind:?} is unmapped in web_table"
        );

        let native_mapped = native_table::control_row(kind).is_some()
            || native_table::variant_control(kind, Some("text"), "mac").is_some();
        assert!(
            native_mapped,
            "portable kind {kind:?} is unmapped in native_table"
        );
    }

    // gui_table multi-state & default-state contracts across reconciled kinds.
    assert_eq!(
        gui_table::state_set("preference"),
        &["default", "hover", "focus", "active", "disabled", "error"]
    );
    assert_eq!(
        gui_table::state_set("embed-slot"),
        &["default", "focus", "disabled"]
    );
    for non_interactive in ["code", "pre", "divider", "panel", "split", "status-bar"] {
        assert_eq!(
            gui_table::state_set(non_interactive),
            gui_table::DEFAULT_STATES,
            "{non_interactive} should resolve to DEFAULT_STATES"
        );
    }

    // parse_and_validate accepts all 7 reconciled kinds including split dir + direction.
    let doc_src = r#"<document version="1">
      <page title="Reconciled">
        <code>id --version</code>
        <pre lang="rust">fn main() {}</pre>
        <divider></divider>
        <panel title="Pane"><text>Hello</text></panel>
        <split dir="h"><panel title="A"></panel><panel title="B"></panel></split>
        <split direction="v"><panel title="Top"></panel></split>
        <status-bar title="Mode">Ready</status-bar>
        <embed-slot kind="wasm" app="chess" slot="main" mode="embed" fallback="Chess"></embed-slot>
      </page>
    </document>"#;
    parse_and_validate(doc_src).expect("reconciled 7 runtime elements must parse and validate");
}

// ===========================================================================
// Group 2: Exhaustive Lowering of All 11 Target Elements & All 39 Portable Kinds
// ===========================================================================

#[test]
fn eleven_target_elements_lower_cleanly_across_all_four_targets() {
    let root = el(
        "page",
        &[("title", "Workspace")],
        None,
        vec![
            el(
                "dialog",
                &[
                    ("title", "Confirm Delete"),
                    ("show", "confirm.open"),
                    ("open", "true"),
                ],
                Some("Are you sure?"),
                vec![el(
                    "button",
                    &[("action", "confirm_delete")],
                    Some("Delete"),
                    vec![],
                )],
            ),
            el(
                "dialog",
                &[
                    ("title", "Hidden Modal"),
                    ("show", "hidden.open"),
                    ("open", "false"),
                ],
                Some("Should not show in non-HTML"),
                vec![],
            ),
            el(
                "menu",
                &[("title", "File Menu")],
                None,
                vec![
                    el(
                        "menu-item",
                        &[("action", "file.save")],
                        Some("Save"),
                        vec![],
                    ),
                    el(
                        "menu-item",
                        &[("action", "file.export"), ("disabled", "true")],
                        Some("Export"),
                        vec![],
                    ),
                ],
            ),
            el(
                "toolbar",
                &[("title", "Quick Actions")],
                None,
                vec![el(
                    "button",
                    &[("action", "refresh")],
                    Some("Refresh"),
                    vec![],
                )],
            ),
            el(
                "sidebar",
                &[("title", "Channels")],
                None,
                vec![el(
                    "link",
                    &[("to", "/channels/general")],
                    Some("#general"),
                    vec![],
                )],
            ),
            el(
                "tabs",
                &[("title", "Views")],
                None,
                vec![
                    el(
                        "tab",
                        &[
                            ("title", "Overview"),
                            ("active", "true"),
                            ("action", "tab.overview"),
                        ],
                        None,
                        vec![el("text", &[], Some("Overview Body"), vec![])],
                    ),
                    el(
                        "tab",
                        &[
                            ("title", "Activity"),
                            ("active", "false"),
                            ("action", "tab.activity"),
                        ],
                        None,
                        vec![el("text", &[], Some("Activity Body"), vec![])],
                    ),
                ],
            ),
            el(
                "master-detail",
                &[("title", "Inbox")],
                None,
                vec![
                    el(
                        "list",
                        &[("kind", "unordered")],
                        None,
                        vec![el("item", &[], Some("Message 1"), vec![])],
                    ),
                    el(
                        "detail",
                        &[("title", "Message 1 Details")],
                        Some("Full message body"),
                        vec![],
                    ),
                ],
            ),
            el(
                "settings",
                &[("title", "User Settings")],
                None,
                vec![
                    el(
                        "preference",
                        &[
                            ("kind", "toggle"),
                            ("label", "Dark Mode"),
                            ("bind", "ui.dark"),
                            ("value", "true"),
                        ],
                        None,
                        vec![],
                    ),
                    el(
                        "preference",
                        &[
                            ("kind", "choice"),
                            ("label", "Density"),
                            ("bind", "ui.density"),
                            ("value", "compact"),
                            ("options", "comfortable,compact"),
                        ],
                        None,
                        vec![],
                    ),
                    el(
                        "preference",
                        &[
                            ("kind", "number"),
                            ("label", "Font Size"),
                            ("bind", "ui.font_size"),
                            ("value", "14"),
                        ],
                        None,
                        vec![],
                    ),
                    el(
                        "preference",
                        &[
                            ("kind", "text"),
                            ("label", "Nickname"),
                            ("bind", "profile.nick"),
                            ("value", "alice"),
                        ],
                        None,
                        vec![],
                    ),
                ],
            ),
        ],
    );
    let doc = doc_with_root("Control Room", root);

    // 1. HTML5 + ARIA
    let html = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/native/control".to_owned(),
            full_document: false,
            wasm_embed_script: None,
        },
    );
    assert!(
        !html.contains("data-kind="),
        "none of the 11 target elements may hit the generic data-kind fallback: {html}"
    );
    // The native renderer supplies a non-modal dialog and native menu
    // controls. Both tab panels remain reachable without JavaScript.
    assert!(html.contains(
        r#"<dialog open class="id-dialog" aria-label="Confirm Delete"><h2>Confirm Delete</h2>"#
    ));
    assert!(!html.contains("Hidden Modal"));
    assert!(html.contains(r#"<form class="id-menu" method="post" action="/native/control"><menu aria-label="File Menu">"#));
    assert!(
        html.contains(r#"<button type="submit" name="action" value="file.save">Save</button>"#)
    );
    assert!(html.contains(
        r#"<button type="submit" name="action" value="file.export" disabled>Export</button>"#
    ));
    assert!(html.contains(r#"<div class="id-toolbar" role="toolbar" aria-label="Quick Actions">"#));
    assert!(html.contains(r#"<aside class="id-sidebar" aria-label="Channels">"#));
    assert!(html.contains(r#"<nav class="id-tab-list" aria-label="Views">"#));
    assert!(html.contains(r##"<a href="#id-tabs-views-0" aria-current="page">Overview</a>"##));
    assert!(html.contains(r##"<a href="#id-tabs-views-1">Activity</a>"##));
    assert!(html.contains(r#"<section class="id-tab" id="id-tabs-views-0" aria-label="Overview"><h3>Overview</h3><p>Overview Body</p>"#));
    assert!(html.contains(r#"<section class="id-tab" id="id-tabs-views-1" aria-label="Activity"><h3>Activity</h3><p>Activity Body</p>"#));
    assert!(html.contains(r#"<section class="id-master-detail" aria-label="Inbox">"#));
    assert!(html.contains(r#"<section class="id-detail" role="region" aria-label="Message 1 Details">Full message body</section>"#));
    assert!(
        html.contains(r#"<section class="id-settings" role="region" aria-label="User Settings">"#)
    );
    assert!(html.contains(r#"<label for="id-pref-ui-dark">Dark Mode</label><input id="id-pref-ui-dark" type="checkbox" name="ui.dark" value="true" checked>"#));
    assert!(html.contains(r#"<label for="id-pref-ui-density">Density</label><select id="id-pref-ui-density" name="ui.density"><option value="comfortable">comfortable</option><option value="compact" selected>compact</option></select>"#));
    assert!(html.contains(r#"<label for="id-pref-ui-font_size">Font Size</label><input id="id-pref-ui-font_size" type="number" name="ui.font_size" value="14">"#));
    assert!(html.contains(r#"<label for="id-pref-profile-nick">Nickname</label><input id="id-pref-profile-nick" type="text" name="profile.nick" value="alice">"#));

    // 2. Terminal ANSI & Plain
    let ansi = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: true,
            unicode: true,
        },
    );
    let plain = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: false,
            unicode: true,
        },
    );
    assert!(!plain.text.contains('\x1b'));
    assert!(!plain.text.contains('\u{009b}'));
    assert!(ansi.text.contains("╔═ Confirm Delete ═╗"));
    assert!(plain.text.contains("+= Confirm Delete =+"));
    assert!(ansi.text.contains("▌ Channels"));
    assert!(plain.text.contains("| Channels"));
    assert!(ansi.text.contains("┌─ Inbox ─┐"));
    assert!(plain.text.contains("+- Inbox -+"));
    assert!(plain.text.contains("+- Settings: User Settings -+"));
    for output in [&ansi.text, &plain.text] {
        assert!(!output.contains("Hidden Modal"));
        for expected in [
            "== File Menu ==",
            "< Save >",
            "< Export > (disabled)",
            "[ Quick Actions ]",
            "== Views ==",
            "1) * Overview  2) Activity",
            "-- 1) Overview --",
            "-- 2) Activity --",
            "> Message 1 Details",
            "Settings: User Settings",
            "[x] Dark Mode",
            "Density: [compact] (comfortable | compact)",
            "Font Size: [14]",
            "Nickname: [alice]",
        ] {
            assert!(
                output.contains(expected),
                "missing {expected:?} in {output:?}"
            );
        }
    }

    // 3. Gopher RFC 1436
    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "gopher.local".to_owned(),
            port: 7070,
            base_selector: "/apps/control".to_owned(),
        },
    );
    assert_strict_gopher_menu(&gopher);
    assert!(gopher.contains("i+= Confirm Delete =+"));
    assert!(!gopher.contains("Hidden Modal"));
    assert!(gopher.contains("i< Export > (disabled)"));
    assert!(!gopher.contains("/action/file.export"));
    assert!(gopher.contains("i[x] Dark Mode"));
    assert!(gopher.contains("iDensity: [compact] (comfortable | compact)"));
    assert!(gopher.contains("i== File Menu =="));
    assert!(gopher.contains("1Save\t/apps/control/action/file.save\tgopher.local\t7070\r\n"));
    assert!(gopher.contains("i[ Quick Actions ]"));
    assert!(gopher.contains("i| Channels"));
    assert!(gopher.contains("i== Views =="));
    assert!(
        gopher.contains(
            "1[Tab *] Overview\t/apps/control/action/tab.overview\tgopher.local\t7070\r\n"
        )
    );
    assert!(gopher.contains("i+- Inbox -+"));
    assert!(gopher.contains("i> Message 1 Details"));
    assert!(gopher.contains("i=== [Settings] User Settings ==="));
    assert!(gopher.contains("7Set Dark Mode\t/apps/control/input/ui.dark\tgopher.local\t7070\r\n"));
    assert!(
        gopher.contains("7Set Density\t/apps/control/input/ui.density\tgopher.local\t7070\r\n")
    );

    // 4. Gemini Gemtext + input_prompts
    let gemini = lower_semantic_gemini(&doc, "/apps/control");
    assert!(gemini.body.contains("## Confirm Delete\n"));
    assert!(!gemini.body.contains("Hidden Modal"));
    assert!(gemini.body.contains("* Export (disabled)"));
    assert!(!gemini.body.contains("/action/file.export"));
    assert!(gemini.body.contains("## File Menu\n"));
    assert!(
        gemini
            .body
            .contains("=> /apps/control/action/file.save Save\n")
    );
    assert!(gemini.body.contains("### Quick Actions\n"));
    assert!(gemini.body.contains("## Channels\n"));
    assert!(gemini.body.contains("## Views\n"));
    assert!(
        gemini
            .body
            .contains("=> /apps/control/action/tab.overview [Tab *] Overview\n")
    );
    assert!(gemini.body.contains("## Inbox\n"));
    assert!(gemini.body.contains("### Message 1 Details\n"));
    assert!(gemini.body.contains("## [Settings] User Settings\n"));
    assert!(
        gemini
            .body
            .contains("=> /apps/control/input/ui.dark Set: [x] Dark Mode\n")
    );
    assert_eq!(
        gemini.input_prompts,
        vec![
            (
                "/apps/control/input/ui.dark".to_owned(),
                "[x] Dark Mode".to_owned(),
                false
            ),
            (
                "/apps/control/input/ui.density".to_owned(),
                "Density: [compact] (comfortable | compact)".to_owned(),
                false
            ),
            (
                "/apps/control/input/ui.font_size".to_owned(),
                "Font Size: [14]".to_owned(),
                false
            ),
            (
                "/apps/control/input/profile.nick".to_owned(),
                "Nickname: [alice]".to_owned(),
                false
            ),
        ]
    );
}

#[test]
fn all_39_portable_kinds_have_dedicated_lowering_and_zero_fallthrough() {
    let sample_node_for_kind = |kind: &str| -> SemanticDocNode {
        match kind {
            "document" => el("document", &[("version", "1")], Some("DocText"), vec![]),
            "page" => el("page", &[("title", "PageTitle")], Some("PageBody"), vec![]),
            "section" => el("section", &[("title", "SecTitle")], Some("SecBody"), vec![]),
            "nav" => el(
                "nav",
                &[("title", "MainNav")],
                None,
                vec![el("link", &[("to", "/home")], Some("Home"), vec![])],
            ),
            "heading" => el("heading", &[("level", "2")], Some("HeadingText"), vec![]),
            "card" => el("card", &[("title", "CardTitle")], Some("CardBody"), vec![]),
            "list" => el(
                "list",
                &[("kind", "description")],
                None,
                vec![el("item", &[], Some("ListItem"), vec![])],
            ),
            "item" => el("item", &[], Some("ItemText"), vec![]),
            "table" => el(
                "table",
                &[("title", "Scores")],
                None,
                vec![el(
                    "row",
                    &[],
                    None,
                    vec![el("cell", &[("kind", "data")], Some("42"), vec![])],
                )],
            ),
            "row" => el(
                "row",
                &[],
                None,
                vec![el("cell", &[("kind", "header")], Some("Col"), vec![])],
            ),
            "cell" => el("cell", &[("kind", "data")], Some("CellVal"), vec![]),
            "image" => el(
                "image",
                &[("src", "/img/logo.png"), ("alt", "LogoAlt")],
                None,
                vec![],
            ),
            "link" => el("link", &[("to", "/docs")], Some("DocsLink"), vec![]),
            "master-detail" => el(
                "master-detail",
                &[("title", "MDTitle")],
                Some("MDBody"),
                vec![],
            ),
            "detail" => el(
                "detail",
                &[("title", "DetailTitle")],
                Some("DetailBody"),
                vec![],
            ),
            "text" => el("text", &[], Some("ParagraphText"), vec![]),
            "strong" => el("strong", &[], Some("StrongText"), vec![]),
            "emphasis" => el("emphasis", &[], Some("EmText"), vec![]),
            "form" => el(
                "form",
                &[("action", "submit_it"), ("title", "SubmitForm")],
                None,
                vec![el(
                    "field",
                    &[("name", "q"), ("label", "Query")],
                    None,
                    vec![],
                )],
            ),
            "field" => el(
                "field",
                &[("name", "user"), ("label", "Username"), ("value", "bob")],
                None,
                vec![],
            ),
            "alert" => el("alert", &[("kind", "warning")], Some("Careful"), vec![]),
            "button" => el("button", &[("action", "go")], Some("GoNow"), vec![]),
            "dialog" => el(
                "dialog",
                &[("title", "DlgTitle"), ("show", "d.open")],
                Some("DlgBody"),
                vec![],
            ),
            "menu" => el(
                "menu",
                &[("title", "MenuTitle")],
                None,
                vec![el(
                    "menu-item",
                    &[("action", "m.act")],
                    Some("MAct"),
                    vec![],
                )],
            ),
            "menu-item" => el(
                "menu-item",
                &[("action", "act1")],
                Some("MenuItemLabel"),
                vec![],
            ),
            "toolbar" => el(
                "toolbar",
                &[("title", "ToolTitle")],
                Some("ToolBody"),
                vec![],
            ),
            "sidebar" => el(
                "sidebar",
                &[("title", "SideTitle")],
                Some("SideBody"),
                vec![],
            ),
            "tabs" => el(
                "tabs",
                &[("title", "TabsTitle")],
                None,
                vec![el(
                    "tab",
                    &[("title", "T1"), ("active", "true")],
                    None,
                    vec![],
                )],
            ),
            "tab" => el(
                "tab",
                &[("title", "TabTitle"), ("action", "tab.one")],
                None,
                vec![el("text", &[], Some("TabBody"), vec![])],
            ),
            "settings" => el(
                "settings",
                &[("title", "SetTitle")],
                Some("SetBody"),
                vec![],
            ),
            "preference" => el(
                "preference",
                &[
                    ("kind", "toggle"),
                    ("label", "Sounds"),
                    ("bind", "audio.on"),
                    ("value", "true"),
                ],
                None,
                vec![],
            ),
            "note" => el("note", &[], Some("NoteText"), vec![]),
            "code" => el("code", &[], Some("id --version"), vec![]),
            "pre" => el("pre", &[], Some("line A\nline B"), vec![]),
            "divider" => el("divider", &[], None, vec![]),
            "panel" => el(
                "panel",
                &[("title", "PanelTitle")],
                Some("PanelBody"),
                vec![],
            ),
            "split" => el(
                "split",
                &[("dir", "v")],
                None,
                vec![el("panel", &[("title", "Top")], Some("TopBody"), vec![])],
            ),
            "status-bar" => el("status-bar", &[("title", "Net")], Some("Online"), vec![]),
            "embed-slot" => el(
                "embed-slot",
                &[
                    ("kind", "wasm"),
                    ("app", "chess"),
                    ("slot", "main"),
                    ("mode", "embed"),
                    ("fallback", "ChessApp"),
                ],
                None,
                vec![],
            ),
            other => panic!("unexpected portable kind {other:?}"),
        }
    };

    let html_opts = HtmlLowerOptions {
        action_route: "/native/test".to_owned(),
        full_document: false,
        wasm_embed_script: None,
    };
    let gopher_opts = GopherLowerOptions {
        host: "127.0.0.1".to_owned(),
        port: 70,
        base_selector: "/apps/test".to_owned(),
    };

    for row in CATALOGUE {
        let node = sample_node_for_kind(row.kind);
        let doc = doc_with_root("", node);

        let html = lower_semantic_html(&doc, &html_opts);
        assert!(
            !html.is_empty(),
            "HTML output for portable kind {:?} must not be empty",
            row.kind
        );
        assert!(
            !html.contains("data-kind="),
            "portable kind {:?} fell through to generic HTML fallback: {html}",
            row.kind
        );

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
                unicode: true,
            },
        );
        assert!(
            !plain.text.trim().is_empty(),
            "Terminal plain output for portable kind {:?} must not silently drop content",
            row.kind
        );
        assert!(!plain.text.contains('\x1b'));
        assert!(!plain.text.contains('\u{009b}'));

        if row.kind == "status-bar" {
            assert_eq!(plain.text, "[Status] Net: Online");
        }

        let gopher = lower_semantic_gopher(&doc, &gopher_opts);
        assert_strict_gopher_menu(&gopher);
        assert!(
            gopher.len() > ".\r\n".len(),
            "Gopher output for portable kind {:?} must not silently drop content: {gopher:?}",
            row.kind
        );

        let gemini = lower_semantic_gemini(&doc, "/apps/test");
        assert!(
            !gemini.body.trim().is_empty(),
            "Gemini output for portable kind {:?} must not silently drop content",
            row.kind
        );
    }

    // Specific correctness checks: list kind="description" -> <dl>, split dir="v", form children in Gopher.
    let dl_html = lower_semantic_html(&doc_with_root("", sample_node_for_kind("list")), &html_opts);
    assert!(dl_html.starts_with("<dl>") && dl_html.ends_with("</dl>"));

    let split_html = lower_semantic_html(
        &doc_with_root("", sample_node_for_kind("split")),
        &html_opts,
    );
    assert!(split_html.contains(r#"data-direction="v""#));

    let form_gopher = lower_semantic_gopher(
        &doc_with_root("", sample_node_for_kind("form")),
        &gopher_opts,
    );
    assert!(form_gopher.contains("7SubmitForm\t/apps/test/action/submit_it\t"));
    assert!(form_gopher.contains("7Query\t/apps/test/input/q\t"));

    // Unknown future kind safely falls back without panicking or leaking raw HTML.
    let future_doc = doc_with_root(
        "Future",
        el("x-future-widget", &[("title", "Fut")], Some("Body"), vec![]),
    );
    let future_html = lower_semantic_html(&future_doc, &html_opts);
    assert!(future_html.contains(r#"<section data-kind="x-future-widget">"#));
    let future_gopher = lower_semantic_gopher(&future_doc, &gopher_opts);
    assert_strict_gopher_menu(&future_gopher);
}

// ===========================================================================
// Group 3: Adversarial Escaping & Injection Hardening Tests
// ===========================================================================

#[test]
fn adversarial_html_xss_and_url_injection_blocked() {
    let xss = r#"" onclick="evil()"><script>alert(1)</script>'&"#;
    let doc = SemanticDoc {
        title: xss.to_owned(),
        root: el(
            "page",
            &[("title", xss)],
            None,
            vec![
                el("link", &[("to", "javascript:alert(1)")], Some(xss), vec![]),
                el(
                    "form",
                    &[("action", "javascript:alert(2)")],
                    None,
                    vec![el(
                        "field",
                        &[("name", xss), ("label", xss), ("value", xss)],
                        None,
                        vec![],
                    )],
                ),
                el(
                    "dialog",
                    &[("title", xss), ("show", xss)],
                    Some(xss),
                    vec![],
                ),
                el(
                    "menu",
                    &[("title", xss)],
                    None,
                    vec![el("menu-item", &[("action", xss)], Some(xss), vec![])],
                ),
                el("toolbar", &[("title", xss)], Some(xss), vec![]),
                el("sidebar", &[("title", xss)], Some(xss), vec![]),
                el(
                    "tabs",
                    &[("title", xss)],
                    None,
                    vec![el("tab", &[("title", xss), ("action", xss)], None, vec![])],
                ),
                el(
                    "master-detail",
                    &[("title", xss)],
                    None,
                    vec![el("detail", &[("title", xss)], Some(xss), vec![])],
                ),
                el(
                    "settings",
                    &[("title", xss)],
                    None,
                    vec![el(
                        "preference",
                        &[
                            ("kind", "choice"),
                            ("label", xss),
                            ("bind", xss),
                            ("value", xss),
                            ("options", xss),
                        ],
                        None,
                        vec![],
                    )],
                ),
                el(
                    "embed-slot",
                    &[
                        ("kind", "wasm"),
                        ("app", "../evil\n<script>"),
                        ("src", "javascript:alert(3)"),
                        ("fallback", xss),
                    ],
                    None,
                    vec![],
                ),
            ],
        ),
        actions: vec![SemanticDocAction {
            id: "a1".to_owned(),
            action: xss.to_owned(),
            label: xss.to_owned(),
        }],
    };

    let html = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "javascript:alert(9)".to_owned(),
            full_document: true,
            wasm_embed_script: Some("javascript:alert(10)".to_owned()),
        },
    );
    assert!(!html.contains("<script>"), "raw <script> leaked: {html}");
    assert!(
        !html.contains("<script "),
        "hostile embed script leaked: {html}"
    );
    assert!(
        !html.contains("javascript:"),
        "javascript: URL leaked: {html}"
    );
    assert!(
        !html.contains("\" onclick="),
        "attribute breakout leaked: {html}"
    );
    assert!(html.contains(r#"<form method="post" action="/">"#));
    assert!(
        html.contains(r#"src="/apps/evil-script/evil-script-web.wasm""#),
        "embed-slot src must strip path traversal and control bytes: {html}"
    );
}

#[test]
fn adversarial_terminal_plain_strips_ansi_csi_osc_c1_and_masks_secrets() {
    let payload = "\x1b[31mRED\x1b[0m \x1b]0;TITLE\x07 \x1b]2;EVIL\x1b\\ \u{009b}2J \x1bPignored\x1b\\ ok\r\nnext";
    let root = el(
        "page",
        &[("title", payload)],
        None,
        vec![
            el(
                "dialog",
                &[("title", payload), ("show", "s")],
                Some(payload),
                vec![],
            ),
            el(
                "menu",
                &[("title", payload)],
                None,
                vec![el("menu-item", &[("action", "a")], Some(payload), vec![])],
            ),
            el("toolbar", &[("title", payload)], Some(payload), vec![]),
            el("sidebar", &[("title", payload)], Some(payload), vec![]),
            el(
                "tabs",
                &[("title", payload)],
                None,
                vec![el(
                    "tab",
                    &[("title", payload), ("active", "true")],
                    None,
                    vec![],
                )],
            ),
            el(
                "master-detail",
                &[("title", payload)],
                None,
                vec![el("detail", &[("title", payload)], Some(payload), vec![])],
            ),
            el(
                "settings",
                &[("title", payload)],
                None,
                vec![el(
                    "preference",
                    &[
                        ("kind", "text"),
                        ("label", payload),
                        ("bind", "k"),
                        ("value", payload),
                    ],
                    None,
                    vec![],
                )],
            ),
            el(
                "field",
                &[
                    ("name", "pw"),
                    ("label", "Password"),
                    ("kind", "password"),
                    ("value", "s3cr3t-pass"),
                ],
                None,
                vec![],
            ),
            el(
                "field",
                &[
                    ("name", "pin"),
                    ("label", "PIN"),
                    ("kind", "secret"),
                    ("value", "987654"),
                ],
                None,
                vec![],
            ),
            el(
                "pre",
                &[],
                Some("\x1b[31mCODE\x1b[0m\n\u{009b}2Jclean"),
                vec![],
            ),
        ],
    );
    let doc = doc_with_root(payload, root);

    let plain = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: false,
            unicode: true,
        },
    );
    assert!(!plain.text.contains('\x1b'), "ESC leaked in plain mode");
    assert!(
        !plain.text.contains('\u{009b}'),
        "8-bit CSI leaked in plain mode"
    );
    assert!(!plain.text.contains('\x07'), "BEL leaked in plain mode");
    assert!(
        !plain.text.contains("[31m"),
        "CSI parameter residue leaked: {}",
        plain.text
    );
    assert!(
        !plain.text.contains("[0m"),
        "CSI reset residue leaked: {}",
        plain.text
    );
    assert!(
        !plain.text.contains("]0;TITLE"),
        "OSC BEL payload leaked: {}",
        plain.text
    );
    assert!(
        !plain.text.contains("]2;EVIL"),
        "OSC ST payload leaked: {}",
        plain.text
    );
    assert!(
        !plain.text.contains("2J"),
        "C1 CSI residue leaked: {}",
        plain.text
    );
    assert!(
        !plain.text.contains("ignored"),
        "DCS payload leaked: {}",
        plain.text
    );
    assert!(plain.text.contains("RED"));
    assert!(plain.text.contains("CODE"));
    assert!(plain.text.contains("clean"));

    // Password & secret masking in both plain and ANSI terminal modes.
    assert!(
        !plain.text.contains("s3cr3t-pass"),
        "password value leaked in plain mode"
    );
    assert!(
        !plain.text.contains("987654"),
        "secret value leaked in plain mode"
    );
    assert!(plain.text.contains("Password: [***]"));
    assert!(plain.text.contains("PIN: [***]"));

    let ansi = lower_semantic_terminal(
        &doc,
        TerminalLowerOptions {
            width: 80,
            ansi: true,
            unicode: true,
        },
    );
    assert!(
        !ansi.text.contains("s3cr3t-pass"),
        "password value leaked in ANSI mode"
    );
    assert!(
        !ansi.text.contains("987654"),
        "secret value leaked in ANSI mode"
    );
    assert!(
        !ansi.text.contains("]0;TITLE"),
        "OSC payload leaked in ANSI mode"
    );
}

#[test]
fn adversarial_gopher_injection_produces_strict_rfc1436_menu() {
    let hostile =
        "Safe\t/forged\tevil.host\t70\r\n.\r\n1Fake\t/pwn\tevil\t70\r\n\x1b[31mRED\x1b[0m";
    let doc = SemanticDoc {
        title: hostile.to_owned(),
        root: el(
            "page",
            &[("title", hostile)],
            None,
            vec![
                el(
                    "dialog",
                    &[("title", hostile), ("show", "d")],
                    Some(hostile),
                    vec![],
                ),
                el(
                    "menu",
                    &[("title", hostile)],
                    None,
                    vec![el(
                        "menu-item",
                        &[("action", hostile)],
                        Some(hostile),
                        vec![],
                    )],
                ),
                el("toolbar", &[("title", hostile)], None, vec![]),
                el("sidebar", &[("title", hostile)], None, vec![]),
                el(
                    "tabs",
                    &[("title", hostile)],
                    None,
                    vec![el(
                        "tab",
                        &[("title", hostile), ("action", hostile)],
                        None,
                        vec![],
                    )],
                ),
                el(
                    "master-detail",
                    &[("title", hostile)],
                    None,
                    vec![el("detail", &[("title", hostile)], Some(hostile), vec![])],
                ),
                el(
                    "settings",
                    &[("title", hostile)],
                    None,
                    vec![el(
                        "preference",
                        &[
                            ("kind", "text"),
                            ("label", hostile),
                            ("bind", hostile),
                            ("value", hostile),
                        ],
                        None,
                        vec![],
                    )],
                ),
                el("pre", &[], Some(".\nline2\r\n.\r\n\x1b[31mred"), vec![]),
                el(
                    "image",
                    &[("src", "/a.png"), ("alt", hostile)],
                    None,
                    vec![],
                ),
                el("divider", &[], None, vec![]),
            ],
        ),
        actions: vec![SemanticDocAction {
            id: "a".to_owned(),
            action: hostile.to_owned(),
            label: hostile.to_owned(),
        }],
    };

    let gopher = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "good.host\tbad\r\n".to_owned(),
            port: 70,
            base_selector: "/app\t/forged\r\n.\r\n1Pwn\t/x\tevil\t70".to_owned(),
        },
    );
    assert_strict_gopher_menu(&gopher);
    assert!(
        !gopher.contains("[31m"),
        "CSI residue leaked in Gopher output"
    );
}

#[test]
fn adversarial_gemini_blocks_link_smuggling_sigil_injection_and_fence_breakout() {
    let doc = SemanticDoc {
        title: "Vault\n=> gemini://evil.example PWN".to_owned(),
        root: el(
            "page",
            &[("title", "Home")],
            None,
            vec![
                el(
                    "link",
                    &[("to", "https://evil.example Fake Label")],
                    Some("Click"),
                    vec![],
                ),
                el(
                    "text",
                    &[],
                    Some("=> gemini://evil.example Forged Link"),
                    vec![],
                ),
                el(
                    "text",
                    &[],
                    Some("   => gemini://evil.example Indented Forged"),
                    vec![],
                ),
                el("text", &[], Some("```rust"), vec![]),
                el("text", &[], Some("# Forged Heading"), vec![]),
                el("text", &[], Some("* Forged Bullet"), vec![]),
                el("text", &[], Some("> Forged Quote"), vec![]),
                el(
                    "pre",
                    &[],
                    Some("safe line\n```\n=> gemini://evil.example Escaped Fence\n   ```alt\nend"),
                    vec![],
                ),
                el(
                    "field",
                    &[
                        ("name", "user name\n=> gemini://evil PWN"),
                        ("label", "User\n=> evil"),
                    ],
                    None,
                    vec![],
                ),
                el(
                    "preference",
                    &[
                        ("kind", "text"),
                        ("bind", "pref key\n=> gemini://evil PWN"),
                        ("label", "Pref"),
                        ("value", "val"),
                    ],
                    None,
                    vec![],
                ),
                el(
                    "embed-slot",
                    &[
                        ("kind", "wasm"),
                        ("app", "chess evil"),
                        ("fallback", "Chess"),
                    ],
                    None,
                    vec![],
                ),
            ],
        ),
        actions: vec![SemanticDocAction {
            id: "a".to_owned(),
            action: "run cmd\n=> gemini://evil PWN".to_owned(),
            label: "Run".to_owned(),
        }],
    };

    let gemini = lower_semantic_gemini(&doc, "/apps/vault\n=> gemini://evil.example PWN");
    assert!(!gemini.body.contains('\x1b'));
    assert!(!gemini.body.contains('\u{009b}'));

    let mut fence_count = 0usize;
    let mut in_pre = false;
    for line in gemini.body.lines() {
        if line.starts_with("```") {
            fence_count += 1;
            in_pre = !in_pre;
            continue;
        }
        if !in_pre && line.starts_with("=> ") {
            assert!(
                !line.starts_with("=> gemini://evil.example"),
                "forged Gemini link line smuggled: {line:?}"
            );
            let rest = line.strip_prefix("=> ").unwrap();
            let (url, _label) = rest.split_once(' ').unwrap_or((rest, ""));
            assert!(
                !url.chars().any(char::is_whitespace),
                "Gemini URL token must contain zero whitespace: {line:?}"
            );
        }
        if !in_pre {
            assert!(
                !line.trim_start().starts_with("=> gemini://evil.example"),
                "indented forged Gemini link line: {line:?}"
            );
            assert!(
                line != "# Forged Heading" && line != "* Forged Bullet" && line != "> Forged Quote",
                "Gemtext sigil not neutralized: {line:?}"
            );
        }
    }
    assert_eq!(
        fence_count, 2,
        "preformatted block must have exactly opening and closing ``` fences (no breakout): {}",
        gemini.body
    );

    // Every input prompt route must be whitespace-free and appear verbatim in body.
    assert_eq!(gemini.input_prompts.len(), 2);
    for (route, _label, _sensitive) in &gemini.input_prompts {
        assert!(!route.chars().any(char::is_whitespace));
        assert!(
            gemini.body.contains(&format!("=> {route} ")),
            "input prompt route {route:?} must match emitted Gemtext link"
        );
    }
}

// ===========================================================================
// Group 4: Component Translatability Catalogue Completeness & Query API
// ===========================================================================

#[test]
fn translatability_catalogue_query_apis_and_273_cell_invariants() {
    assert_eq!(PlatformFamily::ALL.len(), PlatformFamily::COUNT);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(FidelityGrade::ALL.len(), 4);

    for &grade in &FidelityGrade::ALL {
        assert_eq!(grade.to_string(), grade.as_str());
        assert_eq!(grade.requires_degradation_contract(), !grade.is_native());
    }

    let mut total_cells = 0usize;
    for &platform in &PlatformFamily::ALL {
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(platform.to_string(), platform.as_str());

        let summary = translatability::summary_for_platform(platform);
        assert_eq!(summary.total(), 39);
        total_cells += summary.total();

        let native_kinds = translatability::kinds_with_grade(platform, FidelityGrade::Native);
        let sd_kinds =
            translatability::kinds_with_grade(platform, FidelityGrade::StructuredDegradation);
        let tf_kinds = translatability::kinds_with_grade(platform, FidelityGrade::TextFallback);
        let lb_kinds = translatability::kinds_with_grade(platform, FidelityGrade::LinkBridge);

        assert_eq!(native_kinds.len(), summary.native);
        assert_eq!(sd_kinds.len(), summary.structured_degradation);
        assert_eq!(tf_kinds.len(), summary.text_fallback);
        assert_eq!(lb_kinds.len(), summary.link_bridge);

        let degraded = translatability::degraded_cells(platform);
        assert_eq!(
            degraded.len(),
            summary.structured_degradation + summary.text_fallback + summary.link_bridge
        );
        for (kind, cell) in degraded {
            assert!(!cell.grade.is_native());
            let contract = cell
                .degradation_contract
                .expect("degraded cell must carry a contract");
            assert_ne!(contract.trim(), "");
            assert_eq!(
                translatability::degradation_contract(kind, platform),
                Some(contract)
            );
            assert_eq!(translatability::grade(kind, platform), Some(cell.grade));
        }
    }
    assert_eq!(total_cells, 273);

    // Spot-check key contracts across all 7 platforms.
    assert_eq!(
        translatability::grade("embed-slot", PlatformFamily::Wasm),
        Some(FidelityGrade::Native)
    );
    assert_eq!(
        translatability::degradation_contract("embed-slot", PlatformFamily::Wasm),
        None
    );
    assert_eq!(
        translatability::grade("embed-slot", PlatformFamily::WebHtml),
        Some(FidelityGrade::StructuredDegradation)
    );
    assert!(
        translatability::degradation_contract("embed-slot", PlatformFamily::WebHtml)
            .unwrap()
            .contains("<noscript>")
    );
    assert_eq!(
        translatability::grade("preference", PlatformFamily::Gemini),
        Some(FidelityGrade::LinkBridge)
    );
    assert_eq!(
        translatability::grade("preference", PlatformFamily::Gopher),
        Some(FidelityGrade::LinkBridge)
    );
    assert_eq!(
        translatability::grade("settings", PlatformFamily::WebHtml),
        Some(FidelityGrade::Native)
    );
    assert_eq!(translatability::lookup("conditional"), None);
    assert_eq!(translatability::lookup("raw"), None);
    assert_eq!(
        translatability::cell("unknown", PlatformFamily::WebHtml),
        None
    );

    // Every single cell in CATALOGUE satisfies the strict contract bijection.
    let mut seen_kinds = BTreeMap::new();
    for row in CATALOGUE {
        assert_eq!(seen_kinds.insert(row.kind, true), None);
        for &platform in &PlatformFamily::ALL {
            let cell = row.cell(platform);
            assert_eq!(cell.platform, platform);
            if cell.grade.is_native() {
                assert_eq!(cell.degradation_contract, None);
            } else {
                assert!(
                    cell.degradation_contract
                        .is_some_and(|c| !c.trim().is_empty())
                );
            }
        }
    }
}
