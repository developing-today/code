#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{Behavior, CeilingOverride, ConfigDocument, ConfigError, ScopedOverride, Tier};
use serde_json::json;

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-ext",
            "revision": 3,
            "mode": "hosted-tenant",
            "protocol_versions": ["id/3", "id/1", "id/2"],
            "ceilings": {
                "max_hops": 6,
                "max_bytes": 4096,
                "max_time_ms": 10000,
                "max_fan_out": 8
            }
        }"#,
    )
    .unwrap()
}

#[test]
fn unnamespaced_and_invalid_extension_keys_are_rejected() {
    for bad in [
        "plain",
        "",
        ".",
        "/",
        ".leading",
        "trailing.",
        "a..b",
        "a//b",
        "a.b c",
    ] {
        let mut doc = base_doc();
        doc.extensions.insert(bad.to_owned(), json!(true));
        assert!(
            matches!(doc.validate(), Err(ConfigError::UnnamespacedExtension(ref k)) if k == bad),
            "expected UnnamespacedExtension for {bad:?}"
        );
    }
}

#[test]
fn valid_extensions_retained_and_canonical_json_is_order_independent() {
    let mut doc_a = base_doc();
    doc_a
        .extensions
        .insert("example.com/exp".to_owned(), json!({"flag": 1}));
    doc_a
        .extensions
        .insert("org.team.feature".to_owned(), json!("on"));
    doc_a.overrides = vec![
        ScopedOverride {
            scope: "b:scope".to_owned(),
            ceilings: CeilingOverride {
                max_hops: Some(4),
                ..CeilingOverride::default()
            },
            behavior: Behavior {
                tier: Some(Tier::Hot),
                ..Behavior::default()
            },
        },
        ScopedOverride {
            scope: "a:scope".to_owned(),
            ceilings: CeilingOverride {
                max_hops: Some(5),
                ..CeilingOverride::default()
            },
            behavior: Behavior {
                max_hops: Some(2),
                ..Behavior::default()
            },
        },
    ];

    let mut doc_b = doc_a.clone();
    doc_b.protocol_versions.reverse();
    doc_b.overrides.reverse();

    let res_a = doc_a.resolve().unwrap();
    let res_b = doc_b.resolve().unwrap();
    assert_eq!(res_a, res_b);
    assert_eq!(res_a.protocol_versions, vec!["id/1", "id/2", "id/3"]);
    assert_eq!(
        res_a.canonical_json().unwrap(),
        res_b.canonical_json().unwrap()
    );
    assert_eq!(
        res_a.extensions.get("example.com/exp"),
        Some(&json!({"flag": 1}))
    );
}

#[test]
fn empty_and_duplicate_override_scopes_are_rejected() {
    let mut doc = base_doc();
    doc.overrides.push(ScopedOverride {
        scope: "  ".to_owned(),
        ceilings: CeilingOverride::default(),
        behavior: Behavior::default(),
    });
    assert!(matches!(doc.validate(), Err(ConfigError::EmptyScope)));

    let mut doc = base_doc();
    let ov = ScopedOverride {
        scope: "tenant:dup".to_owned(),
        ceilings: CeilingOverride::default(),
        behavior: Behavior::default(),
    };
    doc.overrides.push(ov.clone());
    doc.overrides.push(ov);
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicateScope(ref s)) if s == "tenant:dup"
    ));
}
