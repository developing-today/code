#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Coverage gates for the semantic vocabulary and assertion-role corpus.

use std::{collections::BTreeSet, fs, path::PathBuf};

use id_render::{
    compose::{AssertionInput, ComposeData, Specificity, TargetSpec},
    compose_document,
    lower::lower_web,
    lower_native::lower_native,
    native_table, parse,
    vocabulary::REGISTRY,
    web_table,
};

fn coverage_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/coverage")
}

fn assertion_cases() -> BTreeSet<(String, String)> {
    fs::read_to_string(coverage_dir().join("assertion-roles.txt"))
        .expect("read assertion-role corpus")
        .lines()
        .filter_map(|line| {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                return None;
            }
            let mut fields = line.split_whitespace();
            Some((fields.next()?.to_string(), fields.next()?.to_string()))
        })
        .collect()
}

#[test]
fn every_registered_element_has_a_parser_corpus_case() {
    let dir = coverage_dir();
    let source = fs::read_to_string(dir.join("vocabulary-elements.id"))
        .expect("read vocabulary-element corpus");
    let document = parse(&source).expect("vocabulary-element corpus parses");
    let mut names = BTreeSet::new();
    let mut pending = vec![&document.root];
    while let Some(element) = pending.pop() {
        names.insert(element.name.clone());
        for child in &element.children {
            match child {
                id_render::Node::Element(child) => pending.push(child),
                id_render::Node::Raw(_) => {
                    names.insert("raw".to_string());
                }
                id_render::Node::Text(_) => {}
            }
        }
    }

    let missing = REGISTRY
        .iter()
        .map(|spec| spec.name)
        .filter(|name| !names.contains(*name))
        .collect::<Vec<_>>();
    assert!(
        missing.is_empty(),
        "vocabulary elements without corpus cases: {missing:?}"
    );
}

#[test]
fn every_web_and_native_assertion_role_has_a_corpus_case() {
    let cases = assertion_cases();
    let web_roles = web_table::ROLE_ROWS
        .iter()
        .map(|row| (row.property.to_string(), row.token.to_string()))
        .chain([
            ("density".to_string(), "comfortable".to_string()),
            ("density".to_string(), "compact".to_string()),
        ])
        .chain((0..=8).flat_map(|n| {
            ["gap", "pad"].map(move |property| (property.to_string(), format!("space-{n}")))
        }))
        .collect::<BTreeSet<_>>();
    let native_roles = native_table::ROLE_ROWS
        .iter()
        .map(|row| (row.property.to_string(), row.token.to_string()))
        .chain((0..=8).flat_map(|n| {
            ["gap", "pad"].map(move |property| (property.to_string(), format!("space-{n}")))
        }))
        .collect::<BTreeSet<_>>();

    assert_eq!(
        cases, web_roles,
        "web assertion roles and corpus cases differ"
    );
    assert_eq!(
        cases, native_roles,
        "native assertion roles and corpus cases differ"
    );
}

#[test]
fn assertion_role_corpus_reaches_each_lowering_target() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/target-goldens");
    let source = fs::read_to_string(dir.join("basic.id")).expect("read target corpus source");
    let document = id_render::parse_and_validate(&source).expect("target corpus validates");
    let target = |name: &str| TargetSpec {
        name: name.to_string(),
        form_factor: "desktop".to_string(),
        capabilities: BTreeSet::new(),
    };

    for (property, token) in assertion_cases() {
        let data = ComposeData {
            assertions: vec![AssertionInput {
                element_path: "document/page[0]/button[0]".to_string(),
                property: property.clone(),
                token: token.clone(),
                specificity: Specificity::Instance,
            }],
            ..ComposeData::default()
        };

        let web = compose_document(&document, &target("web"), &data).expect("compose web");
        let (_, web_report) = lower_web(&document, &web).expect("lower web assertion case");
        assert!(
            web_report.defaulted.is_empty()
                && web_report.mapped.len() == 1
                && web_report.mapped[0].property == property
                && web_report.mapped[0].token == token,
            "web assertion case was not mapped: {property}={token}"
        );

        for platform in native_table::PLATFORMS {
            let native = compose_document(&document, &target(platform), &data)
                .expect("compose native target");
            let (_, report) =
                lower_native(&document, &native).expect("lower native assertion case");
            let is_platform_default = native_table::role_row(&property, &token)
                .is_some_and(|row| row.rendering_on(platform).is_none());
            if is_platform_default {
                assert!(
                    report.mapped.is_empty()
                        && report.defaulted.len() == 1
                        && report.defaulted[0].property == property
                        && report.defaulted[0].token == token,
                    "native platform-default case was not reported: {property}={token} on {platform}"
                );
            } else {
                assert!(
                    report.defaulted.is_empty()
                        && report.mapped.len() == 1
                        && report.mapped[0].property == property
                        && report.mapped[0].token == token,
                    "native assertion case was not mapped: {property}={token} on {platform}"
                );
            }
        }
    }
}

#[test]
fn authored_note_keeps_its_non_alert_role_in_the_web_artifact() {
    use id_render::lower::WebNode;

    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Settings"><note>Local settings only.</note></page></document>"#,
    )
    .expect("note document validates");
    let target = TargetSpec {
        name: "web".to_string(),
        form_factor: "desktop".to_string(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
    let (web, report) = lower_web(&document, &composed).unwrap();

    let mut pending = vec![&web.root];
    let note = loop {
        let element = pending.pop().expect("authored note in DOM artifact");
        if element.kind == "note" {
            break element;
        }
        pending.extend(element.children.iter().filter_map(|child| match child {
            WebNode::Element(child) => Some(child),
            _ => None,
        }));
    };
    assert_eq!(note.tag, "div");
    assert_eq!(note.role, "note");
    assert_eq!(note.attributes, [("role".to_owned(), "note".to_owned())]);
    assert_eq!(
        note.children,
        [WebNode::Text("Local settings only.".to_owned())]
    );
    assert!(
        !report
            .element_defaults
            .iter()
            .any(|entry| entry.kind == "note")
    );
}

// Source-to-artefact coverage; this does not exercise a physical OS adapter.
#[test]
fn native_note_uses_a_standard_text_control_and_retains_its_name() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Settings"><note>Local settings only.</note></page></document>"#,
    )
    .expect("note document validates");
    for (platform, expected) in [
        ("mac", "label (Dynamic Type text style)"),
        ("windows", "TextBlock"),
        ("gnome", "label (libadwaita typography style class)"),
    ] {
        let target = TargetSpec {
            name: platform.to_string(),
            form_factor: "desktop".to_string(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let control = native
            .control_sequence
            .iter()
            .find(|entry| entry.kind == "note")
            .expect("note control");
        assert_eq!(control.control, expected, "{platform}");
        let note = &native.a11y.children[0].children[0];
        assert_eq!(note.kind, "note", "{platform}");
        assert_eq!(note.role, "note", "{platform}");
        assert_eq!(note.name, "Local settings only.", "{platform}");
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "note"),
            "{platform}"
        );
    }
}

#[test]
fn native_titled_panel_preserves_the_region_name_and_child_content() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Settings"><panel title="Storage"><text>Local files.</text></panel></page></document>"#,
    )
    .expect("titled panel document validates");
    for (platform, expected) in [
        ("mac", "grouped box composition"),
        ("windows", "card container composition"),
        ("gnome", "card style class composition"),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let panel = &native.a11y.children[0].children[0];
        assert_eq!(panel.kind, "panel", "{platform}");
        assert_eq!(panel.role, "region with label", "{platform}");
        assert_eq!(panel.name, "Storage", "{platform}");
        assert_eq!(panel.children[0].name, "Local files.", "{platform}");
        assert!(
            native
                .control_sequence
                .iter()
                .any(|entry| { entry.kind == "panel" && entry.control == expected }),
            "{platform}"
        );
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "panel"),
            "{platform}"
        );
    }
}

#[test]
fn native_code_and_preformatted_text_use_monospace_descriptors() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Examples"><text>Run <code>id serve</code>.</text><pre>server ready</pre></page></document>"#,
    )
    .expect("code example validates");
    for (platform, expected) in [
        ("mac", "label (Dynamic Type body, monospaced)"),
        ("windows", "TextBlock (monospaced theme font)"),
        ("gnome", "label (libadwaita monospace class)"),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let page = &native.a11y.children[0];
        let inline = &page.children[0].children[0];
        let block = &page.children[1];
        assert_eq!(inline.kind, "code");
        assert_eq!(inline.role, "code");
        assert_eq!(inline.name, "id serve");
        assert_eq!(block.kind, "pre");
        assert_eq!(block.role, "generic (preformatted)");
        assert_eq!(block.name, "server ready");
        for kind in ["code", "pre"] {
            assert!(
                native
                    .control_sequence
                    .iter()
                    .any(|entry| { entry.kind == kind && entry.control == expected }),
                "{platform}: {kind}"
            );
            assert!(
                !report
                    .element_defaults
                    .iter()
                    .any(|entry| entry.kind == kind),
                "{platform}: {kind}"
            );
        }
    }
}

#[test]
fn native_divider_and_status_line_preserve_distinct_semantics() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Example"><divider></divider><status-bar title="Connection">Ready</status-bar><status-bar>Saved</status-bar></page></document>"#,
    )
    .expect("separator and status lines validate");
    for (platform, separator, status) in [
        ("mac", "separator rule", "status text region"),
        ("windows", "separator line", "TextBlock status region"),
        ("gnome", "GtkSeparator", "GtkLabel status region"),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let nodes = &native.a11y.children[0].children;
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].role, "separator");
        assert!(nodes[0].name.is_empty());
        assert_eq!(nodes[1].role, "status (live region)");
        assert_eq!(nodes[1].name, "Connection");
        assert_eq!(nodes[2].role, "status (live region)");
        assert_eq!(nodes[2].name, "Saved");

        for (kind, control, count) in [("divider", separator, 1), ("status-bar", status, 2)] {
            assert_eq!(
                native
                    .control_sequence
                    .iter()
                    .filter(|entry| { entry.kind == kind && entry.control == control })
                    .count(),
                count,
                "{platform}: {kind}",
            );
            assert!(
                !report
                    .element_defaults
                    .iter()
                    .any(|entry| entry.kind == kind),
                "{platform}: {kind}",
            );
        }
    }
}

#[test]
fn native_split_preserves_direction_and_pane_order() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Layout">
            <split><panel title="First"></panel><panel title="Second"></panel></split>
            <split dir="h"><panel title="Left"></panel><panel title="Right"></panel></split>
            <split dir="v"><panel title="Top"></panel><panel title="Bottom"></panel></split>
            <split direction="v"><panel title="Alias top"></panel><panel title="Alias bottom"></panel></split>
            <split dir="h" direction="v"><panel title="Canonical left"></panel><panel title="Canonical right"></panel></split>
        </page></document>"#,
    )
    .expect("split corpus validates");
    for (platform, horizontal, vertical) in [
        ("mac", "HStack", "VStack"),
        ("windows", "horizontal StackPanel", "vertical StackPanel"),
        ("gnome", "horizontal GtkBox", "vertical GtkBox"),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let controls: Vec<_> = native
            .control_sequence
            .iter()
            .filter(|entry| entry.kind == "split")
            .map(|entry| entry.control.as_str())
            .collect();
        assert_eq!(
            controls,
            [horizontal, horizontal, vertical, vertical, horizontal],
            "{platform}"
        );
        let groups = &native.a11y.children[0].children;
        assert_eq!(groups.len(), 5);
        for (group, expected) in groups.iter().zip([
            ["First", "Second"],
            ["Left", "Right"],
            ["Top", "Bottom"],
            ["Alias top", "Alias bottom"],
            ["Canonical left", "Canonical right"],
        ]) {
            assert_eq!(group.role, "group");
            assert_eq!(
                group
                    .children
                    .iter()
                    .map(|pane| pane.name.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "split")
        );
    }
}

#[test]
fn native_preference_kind_selects_a_labelled_control() {
    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Example"><settings title="Display">
            <preference kind="toggle" label="Grid" bind="grid"></preference>
            <preference kind="choice" label="Theme" bind="theme" options="themeOptions"></preference>
            <preference kind="text" label="Name" bind="name"></preference>
            <preference kind="number" label="Width" bind="width"></preference>
        </settings></page></document>"#,
    )
    .expect("all four preference kinds validate");
    let shapes = [
        ("checkbox", "Grid"),
        ("combobox", "Theme"),
        ("textbox", "Name"),
        ("spinbutton", "Width"),
    ];
    for (platform, controls) in [
        (
            "mac",
            ["checkbox", "pop-up button", "text field", "number field"],
        ),
        ("windows", ["CheckBox", "ComboBox", "TextBox", "NumberBox"]),
        (
            "gnome",
            ["GtkCheckButton", "GtkDropDown", "GtkEntry", "GtkSpinButton"],
        ),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&document, &composed).unwrap();
        let actual: Vec<_> = native
            .control_sequence
            .iter()
            .filter(|entry| entry.kind == "preference")
            .map(|entry| entry.control.as_str())
            .collect();
        assert_eq!(actual, controls, "{platform}");
        let group = &native.a11y.children[0].children[0];
        assert_eq!(group.name, "Display");
        assert_eq!(group.children.len(), shapes.len());
        for (entry, (role, name)) in group.children.iter().zip(shapes) {
            assert_eq!((entry.role.as_str(), entry.name.as_str()), (role, name));
        }
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "preference")
        );
    }
}

#[test]
fn web_preference_kind_emits_a_labelled_native_control() {
    use id_render::lower::{WebElement, WebNode};

    fn child_elements(parent: &WebElement) -> impl Iterator<Item = &WebElement> {
        parent.children.iter().filter_map(|child| match child {
            WebNode::Element(element) => Some(element),
            _ => None,
        })
    }

    let document = id_render::parse_and_validate(
        r#"<document version="1"><page title="Example"><settings title="Display">
            <preference kind="toggle" label="Grid" bind="grid"></preference>
            <preference kind="choice" label="Theme" bind="theme" options="themeOptions"></preference>
            <preference kind="text" label="Name" bind="name"></preference>
            <preference kind="number" label="Width" bind="width"></preference>
        </settings></page></document>"#,
    )
    .unwrap();
    let target = TargetSpec {
        name: "web".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed = compose_document(&document, &target, &ComposeData::default()).unwrap();
    let (web, report) = lower_web(&document, &composed).unwrap();
    let page = child_elements(&web.root).next().unwrap();
    let group = child_elements(page).next().unwrap();
    let controls: Vec<_> = child_elements(group).collect();
    let expected = [
        ("input", Some("checkbox"), "checkbox", "Grid"),
        ("select", None, "combobox", "Theme"),
        ("input", Some("text"), "textbox", "Name"),
        ("input", Some("number"), "spinbutton", "Width"),
    ];
    assert_eq!(controls.len(), expected.len());
    for (element, (tag, input_type, role, label)) in controls.iter().zip(expected) {
        let attr = |key| {
            element
                .attributes
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!((element.tag.as_str(), attr("type")), (tag, input_type));
        assert_eq!(
            (element.role.as_str(), attr("aria-label")),
            (role, Some(label))
        );
    }
    assert!(
        !report
            .element_defaults
            .iter()
            .any(|entry| entry.kind == "preference")
    );
}

#[test]
fn web_embed_slot_preserves_inert_fallback_without_a_guest_source() {
    use id_render::lower::{WebElement, WebNode};

    fn only_child(parent: &WebElement) -> &WebElement {
        parent
            .children
            .iter()
            .find_map(|child| match child {
                WebNode::Element(element) => Some(element),
                _ => None,
            })
            .unwrap()
    }

    for (markup, fallback) in [
        (
            r#"<embed-slot kind="wasm" app="chess" slot="main" src="https://example.invalid/chess.wasm" fallback="Chess preview"></embed-slot>"#,
            "Chess preview",
        ),
        (
            r#"<embed-slot app="chess" slot="main"></embed-slot>"#,
            "Interactive content unavailable",
        ),
    ] {
        let source =
            format!(r#"<document version="1"><page title="Example">{markup}</page></document>"#);
        let doc = id_render::parse_and_validate(&source).unwrap();
        let target = TargetSpec {
            name: "web".to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&doc, &target, &ComposeData::default()).unwrap();
        let (web, report) = lower_web(&doc, &composed).unwrap();
        let embed = only_child(only_child(&web.root));
        assert_eq!(embed.kind, "embed-slot");
        assert_eq!(embed.tag, "section");
        assert_eq!(embed.role, "region with label");
        assert_eq!(
            embed.attributes,
            [
                ("aria-label".to_owned(), "chess".to_owned()),
                ("role".to_owned(), "region".to_owned())
            ],
        );
        assert_eq!(embed.children, [WebNode::Text(fallback.to_owned())]);
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "embed-slot")
        );
    }
}

#[test]
fn native_embed_slot_uses_a_labelled_passive_fallback() {
    use id_render::lower_native::{NativeElement, NativeNode, emit_native_json};

    fn children(element: &NativeElement) -> impl Iterator<Item = &NativeElement> {
        element.children.iter().filter_map(|child| match child {
            NativeNode::Element(element) => Some(element),
            _ => None,
        })
    }

    let doc = id_render::parse_and_validate(
        r#"<document version="1"><page title="Example">
            <embed-slot kind="wasm" app="chess" slot="main" src="https://example.invalid/chess.wasm" fallback="Chess preview"></embed-slot>
            <embed-slot app="go" slot="main"></embed-slot>
        </page></document>"#,
    )
    .unwrap();
    for (platform, control) in [
        ("mac", "grouped box fallback"),
        ("windows", "card container fallback"),
        ("gnome", "card style class fallback"),
    ] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&doc, &target, &ComposeData::default()).unwrap();
        let (native, report) = lower_native(&doc, &composed).unwrap();
        let page = children(&native.root).next().unwrap();
        let slots: Vec<_> = children(page).collect();
        let names = &native.a11y.children[0].children;
        assert_eq!(slots.len(), 2);
        assert_eq!(names.len(), 2);
        for ((slot, a11y), (name, fallback)) in slots.into_iter().zip(names).zip([
            ("chess", "Chess preview"),
            ("go", "Interactive content unavailable"),
        ]) {
            assert_eq!(slot.control, control, "{platform}");
            assert_eq!(a11y.name, name, "{platform}");
            assert_eq!(a11y.role, "region with label");
            assert_eq!(slot.children, [NativeNode::Text(fallback.to_string())]);
        }
        assert!(
            !report
                .element_defaults
                .iter()
                .any(|entry| entry.kind == "embed-slot")
        );
        assert!(!emit_native_json(&native, &report).contains("example.invalid"));
    }
}

#[test]
fn preformatted_whitespace_survives_web_and_native_json_artifacts() {
    use id_render::{lower::emit_json, lower_native::emit_native_json};

    let source = concat!(
        r#"<document version="1"><page title="Example"><pre>  first"#,
        "\n\tsecond\n  ",
        r#"</pre><text>  ordinary   prose  </text></page></document>"#,
    );
    let doc = id_render::parse_and_validate(source).unwrap();
    for platform in ["web", "mac", "windows", "gnome"] {
        let target = TargetSpec {
            name: platform.to_owned(),
            form_factor: "desktop".to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose_document(&doc, &target, &ComposeData::default()).unwrap();
        let json = if platform == "web" {
            let (web, report) = lower_web(&doc, &composed).unwrap();
            emit_json(&web, &report)
        } else {
            let (native, report) = lower_native(&doc, &composed).unwrap();
            emit_native_json(&native, &report)
        };
        assert!(
            json.contains(r#""  first\n\tsecond\n  ""#),
            "{platform}: {json}"
        );
        assert!(json.contains(r#""ordinary prose""#), "{platform}: {json}");
    }
}

#[test]
fn split_direction_alias_refuses_unknown_orientation() {
    let source = r#"<document version="1"><page title="Layout">
        <split direction="diagonal"><panel title="A"></panel><panel title="B"></panel></split>
    </page></document>"#;
    assert!(id_render::parse_and_validate(source).is_err());
}
