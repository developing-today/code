#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::removal_visibility` policy invariants
//! and durable JSON round-trips (IDEA-0285, #22342, #4405).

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

fn arb_record() -> impl Strategy<Value = RemovalVisibility> {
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
    fn visibility_matches_exact_policy_truth_table(record in arb_record()) {
        let expected = if record.concurrent_with_removal && record.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);
    }

    #[test]
    fn visibility_is_invariant_under_membership_state_flip(mut record in arb_record()) {
        let before = record.visibility();
        record.membership = match record.membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        prop_assert_eq!(record.visibility(), before);
    }

    #[test]
    fn kept_constructor_defaults_to_concurrent_visible_without_hide_directive(
        content_id in ".*",
        kind in arb_content_kind(),
        membership in arb_membership_state(),
    ) {
        let record = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(&record.content_id, &content_id);
        prop_assert_eq!(record.kind, kind);
        prop_assert!(record.concurrent_with_removal);
        prop_assert_eq!(record.membership, membership);
        prop_assert!(record.hide.is_none());
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());
    }

    #[test]
    fn json_round_trip_preserves_record_and_omits_none_hide_field(record in arb_record()) {
        let serialized = serde_json::to_string(&record).unwrap();
        let raw_value: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        if record.hide.is_none() {
            prop_assert!(raw_value.get("hide").is_none());
        } else {
            prop_assert!(raw_value.get("hide").is_some());
        }

        let decoded: RemovalVisibility = serde_json::from_str(&serialized).unwrap();
        prop_assert_eq!(&decoded, &record);
        prop_assert_eq!(decoded.visibility(), record.visibility());
        prop_assert_eq!(decoded.is_visible(), record.is_visible());
    }

    #[test]
    fn serde_accepts_json_without_hide_key_as_none(
        content_id in "[a-zA-Z0-9_-]{0,32}",
        kind in arb_content_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership_state(),
    ) {
        let kind_str = match kind {
            ContentKind::Document => "document",
            ContentKind::Tag => "tag",
        };
        let membership_str = match membership {
            MembershipState::Active => "active",
            MembershipState::Voided => "voided",
        };
        let payload = serde_json::json!({
            "content_id": content_id,
            "kind": kind_str,
            "concurrent_with_removal": concurrent_with_removal,
            "membership": membership_str,
        });
        let decoded: RemovalVisibility = serde_json::from_value(payload).unwrap();
        prop_assert!(decoded.hide.is_none());
        prop_assert_eq!(decoded.visibility(), Visibility::Visible);
    }
}
