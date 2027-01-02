//! Cross-platform parity and contract tests for `id_render::web_table` and `lower` (Refs #5851).
//!
//! Verifies #5851 §2 fixed element rows, variant tag and input-type resolution,
//! live-region alert roles, §3.3 generative spacing classes, role-row lookup,
//! and deterministic web lowering with non-web target rejection.

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec};
use id_render::{compose_document, lower_document, parse_and_validate, web_table};

const SAMPLE_DOC: &str = r#"<document version="1">
  <page title="Workspace">
    <heading level="1">Workspace</heading>
    <form action="save-workspace">
      <field kind="text" label="Name" bind="workspace.name" required></field>
      <field kind="choice" label="Region" bind="workspace.region" options="state.regions"></field>
      <alert kind="error" show="workspace.errors.name">Name is required.</alert>
      <button action="save-workspace">Save</button>
    </form>
  </page>
</document>"#;

fn target(name: &str) -> TargetSpec {
    TargetSpec {
        name: name.to_string(),
        form_factor: "desktop".to_string(),
        capabilities: BTreeSet::new(),
    }
}

#[test]
fn web_element_rows_are_unique_and_retrievable() {
    let mut seen = BTreeSet::new();
    for row in web_table::ELEMENT_ROWS {
        assert!(!row.kind.is_empty());
        assert!(seen.insert(row.kind));
        assert_eq!(web_table::element_row(row.kind), Some(row));
    }
    assert_eq!(web_table::element_row("nonexistent-element"), None);
}

#[test]
fn variant_tag_field_input_type_and_alert_role_cover_all_variants() {
    for (level, tag) in [
        ("1", "h1"),
        ("2", "h2"),
        ("3", "h3"),
        ("4", "h4"),
        ("5", "h5"),
        ("6", "h6"),
    ] {
        assert_eq!(web_table::variant_tag("heading", Some(level)), Some(tag));
    }
    assert_eq!(web_table::variant_tag("heading", Some("7")), None);

    assert_eq!(
        web_table::variant_tag("list", Some("unordered")),
        Some("ul")
    );
    assert_eq!(web_table::variant_tag("list", Some("ordered")), Some("ol"));
    assert_eq!(
        web_table::variant_tag("list", Some("description")),
        Some("dl")
    );

    for field_kind in ["text", "password", "number", "date", "checkbox", "file"] {
        assert_eq!(
            web_table::variant_tag("field", Some(field_kind)),
            Some("input")
        );
        assert_eq!(
            web_table::field_input_type(Some(field_kind)),
            Some(field_kind)
        );
    }
    assert_eq!(
        web_table::variant_tag("field", Some("choice")),
        Some("select")
    );
    assert_eq!(web_table::field_input_type(Some("choice")), None);
    assert_eq!(web_table::field_input_type(None), None);

    for pref_kind in ["toggle", "text", "number"] {
        assert_eq!(
            web_table::variant_tag("preference", Some(pref_kind)),
            Some("input")
        );
    }
    assert_eq!(
        web_table::variant_tag("preference", Some("choice")),
        Some("select")
    );

    assert_eq!(web_table::variant_tag("alert", Some("error")), Some("div"));
    assert_eq!(web_table::variant_tag("alert", Some("info")), Some("div"));
    assert_eq!(web_table::alert_role(Some("error")), "alert");
    assert_eq!(web_table::alert_role(Some("info")), "status");
    assert_eq!(web_table::alert_role(None), "status");

    assert_eq!(web_table::variant_tag("cell", Some("header")), Some("th"));
    assert_eq!(web_table::variant_tag("cell", Some("data")), Some("td"));
    assert_eq!(web_table::variant_tag("cell", Some("other")), None);
}

#[test]
fn spacing_class_and_role_rows_cover_valid_and_invalid_tokens() {
    for n in 0..=8 {
        let token = format!("space-{n}");
        assert_eq!(
            web_table::spacing_class("pad", &token),
            Some(format!("p-space-{n}"))
        );
        assert_eq!(
            web_table::spacing_class("gap", &token),
            Some(format!("gap-space-{n}"))
        );
    }
    assert_eq!(web_table::spacing_class("pad", "space-9"), None);
    assert_eq!(web_table::spacing_class("gap", "space-10"), None);
    assert_eq!(web_table::spacing_class("tone", "space-2"), None);

    assert!(!web_table::ROLE_ROWS.is_empty());
    for row in web_table::ROLE_ROWS {
        assert_eq!(web_table::role_row(row.property, row.token), Some(row));
    }
    assert_eq!(web_table::role_row("unknown-prop", "unknown-token"), None);
}

#[test]
fn lower_document_is_deterministic_for_web_and_rejects_native_targets() {
    let parsed = parse_and_validate(SAMPLE_DOC);
    assert!(parsed.is_ok());
    let Ok(doc) = parsed else {
        return;
    };

    let data = ComposeData::default();
    let web_composed = compose_document(&doc, &target("web"), &data);
    let mac_composed = compose_document(&doc, &target("mac"), &data);
    assert!(web_composed.is_ok());
    assert!(mac_composed.is_ok());

    if let (Ok(c_web), Ok(c_mac)) = (web_composed, mac_composed) {
        let first = lower_document(&doc, &c_web);
        let second = lower_document(&doc, &c_web);
        assert!(first.is_ok());
        assert_eq!(first, second);
        assert!(lower_document(&doc, &c_mac).is_err());
    }
}
