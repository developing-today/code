//! Property-based tests for `id_store::removal_visibility` policy invariants and serde contracts.
//!
//! Run `195434` (`Gemini` generic runtime, `2026-12-26T19:54:34Z` / `2026-12-26T13:54:34-06:00`).
//! Audits `pkgs/id/crates/id-store/src/removal_visibility.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn arb_content_kind() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn arb_membership_state() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn arb_hide_directive() -> impl Strategy<Value = HideDirective> {
    (".*", ".*").prop_map(|(issued_by, reason)| HideDirective { issued_by, reason })
}

fn arb_removal_visibility() -> impl Strategy<Value = RemovalVisibility> {
    (
        ".*",
        arb_content_kind(),
        any::<bool>(),
        arb_membership_state(),
        prop::option::of(arb_hide_directive()),
    )
        .prop_map(
            |(content_id, kind, concurrent_with_removal, membership, hide)| RemovalVisibility {
                content_id,
                kind,
                concurrent_with_removal,
                membership,
                hide,
            },
        )
}

proptest! {
    #[test]
    fn visibility_matches_exact_policy_oracle(record in arb_removal_visibility()) {
        let expected = if record.concurrent_with_removal && record.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);
    }

    #[test]
    fn membership_state_axis_never_changes_visibility(record in arb_removal_visibility()) {
        let flipped = RemovalVisibility {
            membership: match record.membership {
                MembershipState::Active => MembershipState::Voided,
                MembershipState::Voided => MembershipState::Active,
            },
            ..record.clone()
        };
        prop_assert_eq!(record.visibility(), flipped.visibility());
        prop_assert_eq!(record.is_visible(), flipped.is_visible());
    }

    #[test]
    fn kept_constructor_always_defaults_to_concurrent_visible(
        content_id in ".*",
        kind in arb_content_kind(),
        membership in arb_membership_state(),
    ) {
        let record = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(record.content_id.as_str(), content_id.as_str());
        prop_assert_eq!(record.kind, kind);
        prop_assert!(record.concurrent_with_removal);
        prop_assert_eq!(record.membership, membership);
        prop_assert!(record.hide.is_none());
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());
    }

    #[test]
    fn serde_json_round_trip_preserves_record_and_visibility(record in arb_removal_visibility()) {
        let json = serde_json::to_string(&record).expect("RemovalVisibility must serialize");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        let obj = parsed.as_object().expect("JSON object");
        if record.hide.is_none() {
            prop_assert!(!obj.contains_key("hide"), "hide must be omitted when None");
        } else {
            prop_assert!(obj.contains_key("hide"), "hide must be present when Some");
        }

        let back: RemovalVisibility =
            serde_json::from_str(&json).expect("RemovalVisibility must deserialize");
        prop_assert_eq!(back.clone(), record.clone());
        prop_assert_eq!(back.visibility(), record.visibility());
        prop_assert_eq!(back.is_visible(), record.is_visible());
    }

    #[test]
    fn deny_unknown_fields_rejects_extra_keys(
        record in arb_removal_visibility(),
        extra_key in "[a-z_]{1,16}".prop_filter(
            "must not collide with known RemovalVisibility fields",
            |k| !matches!(k.as_str(), "content_id" | "kind" | "concurrent_with_removal" | "membership" | "hide"),
        ),
    ) {
        let mut value = serde_json::to_value(&record).expect("to_value");
        value
            .as_object_mut()
            .expect("JSON object")
            .insert(extra_key, serde_json::Value::Bool(true));
        let res: Result<RemovalVisibility, _> = serde_json::from_value(value);
        prop_assert!(res.is_err(), "unknown top-level field must fail closed");
    }

    #[test]
    fn hide_directive_deny_unknown_fields_rejects_extra_keys(
        directive in arb_hide_directive(),
        extra_key in "[a-z_]{1,16}".prop_filter(
            "must not collide with known HideDirective fields",
            |k| !matches!(k.as_str(), "issued_by" | "reason"),
        ),
    ) {
        let mut value = serde_json::to_value(&directive).expect("to_value");
        value
            .as_object_mut()
            .expect("JSON object")
            .insert(extra_key, serde_json::Value::String("extra".to_owned()));
        let res: Result<HideDirective, _> = serde_json::from_value(value);
        prop_assert!(res.is_err(), "unknown HideDirective field must fail closed");
    }
}

#[test]
fn content_kind_ordering_and_snake_case_serde_are_stable() {
    assert!(ContentKind::Document < ContentKind::Tag);
    assert_eq!(
        serde_json::to_string(&ContentKind::Document).expect("serialize"),
        "\"document\""
    );
    assert_eq!(
        serde_json::to_string(&ContentKind::Tag).expect("serialize"),
        "\"tag\""
    );
    assert_eq!(
        serde_json::to_string(&MembershipState::Active).expect("serialize"),
        "\"active\""
    );
    assert_eq!(
        serde_json::to_string(&MembershipState::Voided).expect("serialize"),
        "\"voided\""
    );
}
