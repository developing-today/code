//! Cross-platform parity and contract tests for `id_render::native_table` and `lower_native` (Refs #5852).
//!
//! Verifies #5852 §2 OS-standard control rows, variant-driven control mappings,
//! §3.1 explicit platform-default accounting, §3.6 generative spacing units,
//! and #5852 invariant 5 (identical accessibility tree across mac, windows, and gnome).

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec};
use id_render::{compose_document, lower_document_native, native_table, parse_and_validate};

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
fn native_platforms_and_control_rows_are_well_formed() {
    assert_eq!(native_table::PLATFORMS, &["mac", "windows", "gnome"]);
    for platform in native_table::PLATFORMS {
        assert!(native_table::is_platform(platform));
    }
    assert!(!native_table::is_platform("web"));
    assert!(!native_table::is_platform("gui"));

    let mut seen = BTreeSet::new();
    for row in native_table::CONTROL_ROWS {
        assert!(!row.kind.is_empty());
        assert!(seen.insert(row.kind));
        assert_eq!(native_table::control_row(row.kind), Some(row));
        assert!(native_table::supports_kind(row.kind));
        for platform in native_table::PLATFORMS {
            assert!(!row.control_on(platform).is_empty());
        }
    }
}

#[test]
fn variant_control_covers_field_preference_and_split_across_all_platforms() {
    for platform in native_table::PLATFORMS {
        for field_kind in [
            "text", "password", "number", "date", "file", "checkbox", "choice",
        ] {
            assert!(native_table::variant_control("field", Some(field_kind), platform).is_some());
        }
        for pref_kind in ["toggle", "choice", "text", "number"] {
            assert!(
                native_table::variant_control("preference", Some(pref_kind), platform).is_some()
            );
        }
        assert!(native_table::variant_control("split", None, platform).is_some());
        assert!(native_table::variant_control("split", Some("h"), platform).is_some());
        assert!(native_table::variant_control("split", Some("v"), platform).is_some());
        assert_eq!(
            native_table::variant_control("field", Some("unknown"), platform),
            None
        );
        assert_eq!(
            native_table::variant_control("unknown-kind", Some("text"), platform),
            None
        );
    }

    assert!(native_table::supports_kind("field"));
    assert!(native_table::supports_kind("preference"));
    assert!(native_table::supports_kind("split"));
    assert!(!native_table::supports_kind("nonexistent-widget"));
}

#[test]
fn spacing_rendering_and_role_rows_respect_platform_default_contract() {
    for property in ["pad", "gap"] {
        for n in 0..=8 {
            let token = format!("space-{n}");
            assert_eq!(
                native_table::spacing_rendering(property, &token, "mac"),
                Some(format!("space-{n} in points"))
            );
            assert_eq!(
                native_table::spacing_rendering(property, &token, "windows"),
                Some(format!("space-{n} in effective pixels (4-unit grid)"))
            );
            assert_eq!(
                native_table::spacing_rendering(property, &token, "gnome"),
                Some(format!("space-{n} in pixels (libadwaita spacing scale)"))
            );
        }
        assert_eq!(
            native_table::spacing_rendering(property, "space-9", "mac"),
            None
        );
    }
    assert_eq!(
        native_table::spacing_rendering("tone", "space-1", "mac"),
        None
    );

    for platform in native_table::PLATFORMS {
        let manual_defaults = native_table::ROLE_ROWS
            .iter()
            .filter(|row| row.is_platform_default_on(platform))
            .count();
        assert_eq!(
            native_table::platform_default_count(platform),
            manual_defaults
        );
    }

    let tone_rows: Vec<_> = native_table::roles_for_property("tone").collect();
    assert!(!tone_rows.is_empty());
    for row in tone_rows {
        assert_eq!(native_table::role_row(row.property, row.token), Some(row));
    }
}

#[test]
fn lower_document_native_preserves_identical_a11y_tree_across_platforms() {
    let parsed = parse_and_validate(SAMPLE_DOC);
    assert!(parsed.is_ok());
    let Ok(doc) = parsed else {
        return;
    };

    let data = ComposeData::default();
    let mac_composed = compose_document(&doc, &target("mac"), &data);
    let win_composed = compose_document(&doc, &target("windows"), &data);
    let gnome_composed = compose_document(&doc, &target("gnome"), &data);
    let web_composed = compose_document(&doc, &target("web"), &data);

    assert!(mac_composed.is_ok());
    assert!(win_composed.is_ok());
    assert!(gnome_composed.is_ok());
    assert!(web_composed.is_ok());

    if let (Ok(c_mac), Ok(c_win), Ok(c_gnome), Ok(c_web)) =
        (mac_composed, win_composed, gnome_composed, web_composed)
    {
        let lowered_mac = lower_document_native(&doc, &c_mac);
        let lowered_win = lower_document_native(&doc, &c_win);
        let lowered_gnome = lower_document_native(&doc, &c_gnome);
        assert!(lowered_mac.is_ok());
        assert!(lowered_win.is_ok());
        assert!(lowered_gnome.is_ok());
        assert!(lower_document_native(&doc, &c_web).is_err());

        if let (Ok((art_mac, rep_mac)), Ok((art_win, _)), Ok((art_gnome, _))) =
            (lowered_mac, lowered_win, lowered_gnome)
        {
            assert_eq!(art_mac.platform, "mac");
            assert_eq!(art_win.platform, "windows");
            assert_eq!(art_gnome.platform, "gnome");
            // #5852 invariant 5: accessibility tree is identical across platforms.
            assert_eq!(art_mac.a11y, art_win.a11y);
            assert_eq!(art_mac.a11y, art_gnome.a11y);
            assert_eq!(
                art_mac.control_sequence.len(),
                art_win.control_sequence.len()
            );
            assert_eq!(
                art_mac.control_sequence.len(),
                art_gnome.control_sequence.len()
            );
            assert!(rep_mac.element_defaults.is_empty());
        }
    }
}
