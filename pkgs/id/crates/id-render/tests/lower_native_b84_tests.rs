#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_render::lower_native` (Refs #10192).

use std::collections::{BTreeMap, BTreeSet};

use id_render::compose::{ComposeData, TargetSpec, ThemeTables, compose};
use id_render::lower_native::{emit_native_json, lower_native};
use id_render::parse_and_validate;

fn empty_compose() -> ComposeData {
    ComposeData {
        assertions: Vec::new(),
        overrides: Vec::new(),
        theme: ThemeTables {
            base: BTreeMap::new(),
            target: BTreeMap::new(),
            mode: None,
        },
    }
}

fn target(name: &str) -> TargetSpec {
    TargetSpec {
        name: name.to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    }
}

#[test]
fn lower_native_preserves_identical_a11y_tree_across_mac_windows_gnome() {
    let src = r#"<document version="1"><page title="Settings"><text>Preferences</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");

    let mac_c = compose(&doc, &target("mac"), &empty_compose()).expect("mac compose");
    let win_c = compose(&doc, &target("windows"), &empty_compose()).expect("win compose");
    let gnome_c = compose(&doc, &target("gnome"), &empty_compose()).expect("gnome compose");

    let (mac_a, _) = lower_native(&doc, &mac_c).expect("mac lower");
    let (win_a, _) = lower_native(&doc, &win_c).expect("win lower");
    let (gnome_a, _) = lower_native(&doc, &gnome_c).expect("gnome lower");

    assert_eq!(mac_a.platform, "mac");
    assert_eq!(win_a.platform, "windows");
    assert_eq!(gnome_a.platform, "gnome");
    assert_eq!(mac_a.a11y, win_a.a11y);
    assert_eq!(win_a.a11y, gnome_a.a11y);
    assert!(!mac_a.control_sequence.is_empty());
}

#[test]
fn lower_native_rejects_web_target() {
    let src = r#"<document version="1"><page title="Settings"><text>Preferences</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let web_c = compose(&doc, &target("web"), &empty_compose()).expect("web compose");
    assert!(lower_native(&doc, &web_c).is_err());
}

#[test]
fn emit_native_json_is_deterministic() {
    let src = r#"<document version="1"><page title="Settings"><text>Preferences</text></page></document>"#;
    let doc = parse_and_validate(src).expect("valid");
    let mac_c = compose(&doc, &target("mac"), &empty_compose()).expect("mac compose");
    let (art, rep) = lower_native(&doc, &mac_c).expect("mac lower");
    let a = emit_native_json(&art, &rep);
    let b = emit_native_json(&art, &rep);
    assert_eq!(a, b);
    assert!(a.contains("\"platform\": \"mac\""));
}
