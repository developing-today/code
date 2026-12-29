#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::removal_visibility` (audit batch 2026-12-26T15:52:33Z).
//!
//! Covers:
//! - Exact biconditional visibility oracle (`Hidden` iff `concurrent_with_removal && hide.is_some()`)
//! - Independence of visibility from `MembershipState` and `ContentKind`
//! - `RemovalVisibility::kept` constructor defaults
//! - JSON serialization round-trip and `deny_unknown_fields` rejection

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn kind_strategy() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn membership_strategy() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn directive_strategy() -> impl Strategy<Value = Option<HideDirective>> {
    prop::option::of(
        ("[a-z0-9_-]{1,16}", "[a-zA-Z0-9 _.-]{1,32}")
            .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason }),
    )
}

proptest! {
    #[test]
    fn visibility_matches_biconditional_oracle_across_all_axes(
        content_id in "[a-z0-9_-]{1,24}",
        kind in kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        membership in membership_strategy(),
        hide in directive_strategy(),
    ) {
        let rec = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide: hide.clone(),
        };

        let expected = if concurrent_with_removal && hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };

        prop_assert_eq!(rec.visibility(), expected);
        prop_assert_eq!(rec.is_visible(), expected == Visibility::Visible);

        let flipped_membership = RemovalVisibility {
            membership: match membership {
                MembershipState::Active => MembershipState::Voided,
                MembershipState::Voided => MembershipState::Active,
            },
            ..rec.clone()
        };
        prop_assert_eq!(flipped_membership.visibility(), rec.visibility());
    }

    #[test]
    fn kept_constructor_always_defaults_to_visible_concurrent_record(
        content_id in "[a-z0-9_-]{1,24}",
        kind in kind_strategy(),
        membership in membership_strategy(),
    ) {
        let rec = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(rec.content_id.clone(), content_id);
        prop_assert_eq!(rec.kind, kind);
        prop_assert!(rec.concurrent_with_removal);
        prop_assert_eq!(rec.membership, membership);
        prop_assert!(rec.hide.is_none());
        prop_assert_eq!(rec.visibility(), Visibility::Visible);
        prop_assert!(rec.is_visible());
    }

    #[test]
    fn serde_json_roundtrip_and_unknown_field_rejection(
        content_id in "[a-z0-9_-]{1,24}",
        kind in kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        membership in membership_strategy(),
        hide in directive_strategy(),
    ) {
        let rec = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide,
        };
        let encoded = serde_json::to_string(&rec).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, rec);

        let mut val: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_extra_field".to_owned(), serde_json::Value::Bool(true));
        }
        let tampered = serde_json::to_string(&val).unwrap();
        prop_assert!(serde_json::from_str::<RemovalVisibility>(&tampered).is_err());
    }
}
