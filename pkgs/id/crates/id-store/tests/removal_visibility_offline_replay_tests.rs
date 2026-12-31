#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_store::removal_visibility`.
//!
//! Pins the visibility truth table, `kept` constructor invariants, canonical
//! `snake_case` JSON wire encoding, `deny_unknown_fields` rejection of smuggled
//! keys, enum case strictness, and current validation boundaries for
//! `RemovalVisibility` and `HideDirective` (`Refs #22342`, `Refs #3447`).

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};

fn sample_hide() -> HideDirective {
    HideDirective {
        issued_by: String::from("admin-peer-1"),
        reason: String::from("concurrent-removal-policy"),
    }
}

#[test]
fn offline_replay_visibility_truth_table_exhaustive() {
    let kinds = [ContentKind::Document, ContentKind::Tag];
    let memberships = [MembershipState::Active, MembershipState::Voided];
    let concurrencies = [false, true];
    let directives = [None, Some(sample_hide())];

    let mut checked = 0usize;
    for kind in kinds {
        for membership in memberships {
            for concurrent_with_removal in concurrencies {
                for hide in &directives {
                    let record = RemovalVisibility {
                        content_id: String::from("content-truth-table"),
                        kind,
                        concurrent_with_removal,
                        membership,
                        hide: hide.clone(),
                    };

                    let expected_hidden = concurrent_with_removal && hide.is_some();
                    let expected_vis = if expected_hidden {
                        Visibility::Hidden
                    } else {
                        Visibility::Visible
                    };

                    assert_eq!(record.visibility(), expected_vis);
                    assert_eq!(record.is_visible(), !expected_hidden);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 16);
}

#[test]
fn offline_replay_kept_constructor_sets_concurrent_visible_defaults() {
    let cases = [
        ("doc-active", ContentKind::Document, MembershipState::Active),
        ("doc-voided", ContentKind::Document, MembershipState::Voided),
        ("tag-active", ContentKind::Tag, MembershipState::Active),
        ("tag-voided", ContentKind::Tag, MembershipState::Voided),
    ];

    for (content_id, kind, membership) in cases {
        let record = RemovalVisibility::kept(content_id, kind, membership);
        assert_eq!(record.content_id, content_id);
        assert_eq!(record.kind, kind);
        assert_eq!(record.membership, membership);
        // kept() records concurrent content (removal_visibility.rs:97).
        assert!(record.concurrent_with_removal);
        assert!(record.hide.is_none());
        assert_eq!(record.visibility(), Visibility::Visible);
        assert!(record.is_visible());

        let json = serde_json::to_string(&record).unwrap();
        assert!(
            !json.contains("\"hide\""),
            "skip_serializing_if must omit hide when None: {json}"
        );
    }
}

#[test]
fn offline_replay_serde_roundtrip_wire_format_and_null_hide() {
    let hidden = RemovalVisibility {
        content_id: String::from("tag-42"),
        kind: ContentKind::Tag,
        concurrent_with_removal: true,
        membership: MembershipState::Voided,
        hide: Some(sample_hide()),
    };

    let encoded = serde_json::to_string(&hidden).unwrap();
    assert!(encoded.contains("\"kind\":\"tag\""));
    assert!(encoded.contains("\"membership\":\"voided\""));
    assert!(encoded.contains("\"issued_by\":\"admin-peer-1\""));

    let decoded: RemovalVisibility = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, hidden);
    assert_eq!(decoded.visibility(), Visibility::Hidden);
    assert!(!decoded.is_visible());

    let omitted_hide_json = r#"{
        "content_id": "doc-null-vs-omitted",
        "kind": "document",
        "concurrent_with_removal": true,
        "membership": "voided"
    }"#;
    let null_hide_json = r#"{
        "content_id": "doc-null-vs-omitted",
        "kind": "document",
        "concurrent_with_removal": true,
        "membership": "voided",
        "hide": null
    }"#;

    let from_omitted: RemovalVisibility = serde_json::from_str(omitted_hide_json).unwrap();
    let from_null: RemovalVisibility = serde_json::from_str(null_hide_json).unwrap();
    assert_eq!(from_omitted, from_null);
    assert!(from_null.hide.is_none());
    assert_eq!(from_null.visibility(), Visibility::Visible);
}

#[test]
fn offline_replay_deny_unknown_fields_rejects_injected_wire_keys() {
    let top_level_smuggled = r#"{
        "content_id": "doc-smuggle-1",
        "kind": "document",
        "concurrent_with_removal": false,
        "membership": "active",
        "forced_visibility": "hidden"
    }"#;
    assert!(serde_json::from_str::<RemovalVisibility>(top_level_smuggled).is_err());

    let top_level_epoch = r#"{
        "content_id": "doc-smuggle-2",
        "kind": "document",
        "concurrent_with_removal": true,
        "membership": "voided",
        "epoch": 99
    }"#;
    assert!(serde_json::from_str::<RemovalVisibility>(top_level_epoch).is_err());

    let nested_hide_smuggled = r#"{
        "content_id": "doc-smuggle-3",
        "kind": "tag",
        "concurrent_with_removal": true,
        "membership": "voided",
        "hide": {
            "issued_by": "admin-peer-1",
            "reason": "policy",
            "signature": "forged-sig"
        }
    }"#;
    assert!(serde_json::from_str::<RemovalVisibility>(nested_hide_smuggled).is_err());
}

#[test]
fn offline_replay_rejects_case_mismatched_enum_variants() {
    let bad_payloads = [
        r#"{"content_id":"d1","kind":"Document","concurrent_with_removal":false,"membership":"active"}"#,
        r#"{"content_id":"d2","kind":"TAG","concurrent_with_removal":false,"membership":"active"}"#,
        r#"{"content_id":"d3","kind":"document","concurrent_with_removal":false,"membership":"Active"}"#,
        r#"{"content_id":"d4","kind":"document","concurrent_with_removal":false,"membership":"VOIDED"}"#,
        r#"{"content_id":"d5","kind":"document","concurrent_with_removal":false,"membership":"revoked"}"#,
        r#"{"content_id":"d6","kind":"blob","concurrent_with_removal":false,"membership":"active"}"#,
    ];

    for payload in bad_payloads {
        assert!(
            serde_json::from_str::<RemovalVisibility>(payload).is_err(),
            "expected enum deserialization failure for payload: {payload}"
        );
    }
}

#[test]
fn offline_replay_pins_unvalidated_empty_hide_directive_and_content_id() {
    // Pins current contract boundary: HideDirective and RemovalVisibility do not
    // reject empty/whitespace-only attribution or empty content_id on deserialize.
    let payload = r#"{
        "content_id": "",
        "kind": "document",
        "concurrent_with_removal": true,
        "membership": "voided",
        "hide": {
            "issued_by": "",
            "reason": "   "
        }
    }"#;

    let decoded: RemovalVisibility = serde_json::from_str(payload).unwrap();
    assert!(decoded.content_id.is_empty());
    assert_eq!(decoded.visibility(), Visibility::Hidden);
    assert!(!decoded.is_visible());

    let hide = decoded.hide.as_ref().unwrap();
    assert!(hide.issued_by.is_empty());
    assert_eq!(hide.reason, "   ");
}

#[test]
fn offline_replay_inert_hide_directive_on_non_concurrent_content_stays_visible() {
    let record = RemovalVisibility {
        content_id: String::from("doc-pre-removal"),
        kind: ContentKind::Document,
        concurrent_with_removal: false,
        membership: MembershipState::Voided,
        hide: Some(sample_hide()),
    };

    let wire = serde_json::to_string(&record).unwrap();
    let replayed: RemovalVisibility = serde_json::from_str(&wire).unwrap();

    // Non-concurrent content remains visible even when a stray HideDirective is persisted.
    assert!(replayed.hide.is_some());
    assert_eq!(replayed.visibility(), Visibility::Visible);
    assert!(replayed.is_visible());
}

#[test]
fn offline_replay_content_kind_ordering_and_snapshot_replay_determinism() {
    assert!(ContentKind::Document < ContentKind::Tag);

    let fixtures = [
        r#"{"content_id":"b-tag","kind":"tag","concurrent_with_removal":true,"membership":"voided","hide":{"issued_by":"mod-1","reason":"concurrent"}}"#,
        r#"{"content_id":"a-doc","kind":"document","concurrent_with_removal":false,"membership":"active"}"#,
        r#"{"content_id":"a-tag","kind":"tag","concurrent_with_removal":true,"membership":"voided"}"#,
        r#"{"content_id":"b-doc","kind":"document","concurrent_with_removal":true,"membership":"voided","hide":{"issued_by":"mod-2","reason":"concurrent"}}"#,
    ];

    let mut forward: Vec<RemovalVisibility> = fixtures
        .iter()
        .map(|raw| serde_json::from_str(raw).unwrap())
        .collect();
    let mut reverse: Vec<RemovalVisibility> = fixtures
        .iter()
        .rev()
        .map(|raw| serde_json::from_str(raw).unwrap())
        .collect();

    let key = |r: &RemovalVisibility| (r.kind, r.content_id.clone());
    forward.sort_by_key(key);
    reverse.sort_by_key(key);

    assert_eq!(forward, reverse);

    let summary: Vec<(&str, Visibility)> = forward
        .iter()
        .map(|r| (r.content_id.as_str(), r.visibility()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("a-doc", Visibility::Visible),
            ("b-doc", Visibility::Hidden),
            ("a-tag", Visibility::Visible),
            ("b-tag", Visibility::Hidden),
        ]
    );
}
