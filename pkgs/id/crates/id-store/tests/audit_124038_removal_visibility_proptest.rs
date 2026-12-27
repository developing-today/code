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
    ("[a-zA-Z0-9_-]{1,24}", "[a-zA-Z0-9 _.,-]{1,48}").prop_map(|(issued_by, reason)| {
        HideDirective { issued_by, reason }
    })
}

fn arb_record() -> impl Strategy<Value = RemovalVisibility> {
    (
        "[a-zA-Z0-9_-]{1,24}",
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
    fn prop_visibility_oracle_exact_conjunction_and_membership_independence(
        record in arb_record(),
    ) {
        let expected = if record.concurrent_with_removal && record.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };

        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);

        let mut flipped = record.clone();
        flipped.membership = match record.membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        prop_assert_eq!(flipped.visibility(), record.visibility());
        prop_assert_eq!(flipped.is_visible(), record.is_visible());
    }

    #[test]
    fn prop_kept_constructor_defaults_to_concurrent_visible_without_hide(
        content_id in "[a-zA-Z0-9_-]{1,24}",
        kind in arb_content_kind(),
        membership in arb_membership_state(),
    ) {
        let record = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(record.content_id.clone(), content_id);
        prop_assert_eq!(record.kind, kind);
        prop_assert!(record.concurrent_with_removal);
        prop_assert_eq!(record.membership, membership);
        prop_assert!(record.hide.is_none());
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());
    }

    #[test]
    fn prop_serde_json_roundtrip_preserves_equality_and_visibility(
        record in arb_record(),
    ) {
        let json = serde_json::to_string(&record).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let obj = value.as_object().unwrap();
        if record.hide.is_none() {
            prop_assert!(!obj.contains_key("hide"));
        } else {
            prop_assert!(obj.contains_key("hide"));
        }

        let back: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &record);
        prop_assert_eq!(back.visibility(), record.visibility());
        prop_assert_eq!(back.is_visible(), record.is_visible());
    }

    #[test]
    fn prop_serde_rejects_unknown_fields_on_record_and_directive(
        record in arb_record(),
        directive in arb_hide_directive(),
        extra_key in "extra_[a-z]{1,12}",
    ) {
        let mut rec_val = serde_json::to_value(&record).unwrap();
        rec_val
            .as_object_mut()
            .unwrap()
            .insert(extra_key.clone(), serde_json::json!("unexpected"));
        prop_assert!(serde_json::from_value::<RemovalVisibility>(rec_val).is_err());

        let mut dir_val = serde_json::to_value(&directive).unwrap();
        dir_val
            .as_object_mut()
            .unwrap()
            .insert(extra_key, serde_json::json!(42));
        prop_assert!(serde_json::from_value::<HideDirective>(dir_val).is_err());
    }
}
