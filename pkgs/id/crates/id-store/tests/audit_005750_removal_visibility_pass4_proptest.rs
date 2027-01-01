//! Pass-4 property-based tests for `removal_visibility` reader-view policy
//! truth table, membership-state independence, and strict serde round-trips
//! (Refs #22342).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;
use serde_json::Value as Json;

fn token_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-zA-Z0-9._:/ -]{1,24}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("item-1".to_owned()).boxed())
}

fn kind_strategy() -> BoxedStrategy<ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)].boxed()
}

fn membership_strategy() -> BoxedStrategy<MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)].boxed()
}

fn hide_strategy() -> BoxedStrategy<Option<HideDirective>> {
    proptest::option::of(
        (token_strategy(), token_strategy())
            .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason }),
    )
    .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RemovalVisibility::visibility` must return `Hidden` iff
    /// `concurrent_with_removal && hide.is_some()`, must be completely
    /// invariant to `MembershipState`, and `RemovalVisibility::kept` must
    /// always be visible.
    #[test]
    fn prop_visibility_policy_truth_table_and_membership_independence(
        content_id in token_strategy(),
        kind in kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        membership in membership_strategy(),
        hide in hide_strategy(),
    ) {
        let record = RemovalVisibility {
            content_id: content_id.clone(),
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
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);

        // Flipping MembershipState must never alter visibility.
        let mut flipped = record.clone();
        flipped.membership = match membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        prop_assert_eq!(flipped.visibility(), record.visibility());
        prop_assert_eq!(flipped.is_visible(), record.is_visible());

        // `kept` constructor always produces a concurrent, unhidden, visible record.
        let kept = RemovalVisibility::kept(content_id, kind, membership);
        prop_assert!(kept.concurrent_with_removal);
        prop_assert!(kept.hide.is_none());
        prop_assert_eq!(kept.visibility(), Visibility::Visible);
        prop_assert!(kept.is_visible());
    }

    /// `RemovalVisibility` must round-trip losslessly through JSON, omit the
    /// `"hide"` key when `hide` is `None`, and reject unknown fields on both
    /// `RemovalVisibility` and `HideDirective`.
    #[test]
    fn prop_serde_json_roundtrip_and_deny_unknown_fields(
        content_id in token_strategy(),
        kind in kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        membership in membership_strategy(),
        hide in hide_strategy(),
    ) {
        let record = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide,
        };

        let json_text = serde_json::to_string(&record).expect("serialize record");
        let parsed: RemovalVisibility =
            serde_json::from_str(&json_text).expect("deserialize record");
        prop_assert_eq!(&parsed, &record);

        let mut value: Json = serde_json::from_str(&json_text).expect("parse json value");
        let obj = value.as_object_mut().expect("json object");
        prop_assert_eq!(obj.contains_key("hide"), record.hide.is_some());

        // Injecting an unknown top-level field must fail closed (`deny_unknown_fields`).
        obj.insert("unexpected_extra".to_owned(), Json::Bool(true));
        let bad_top = serde_json::to_string(&value).expect("serialize bad top");
        prop_assert!(serde_json::from_str::<RemovalVisibility>(&bad_top).is_err());

        // Injecting an unknown field inside `hide` must also fail closed.
        if record.hide.is_some() {
            let mut val2: Json = serde_json::from_str(&json_text).expect("parse json value 2");
            if let Some(hide_obj) = val2.get_mut("hide").and_then(Json::as_object_mut) {
                hide_obj.insert("extra_hide_field".to_owned(), Json::from(1));
                let bad_hide = serde_json::to_string(&val2).expect("serialize bad hide");
                prop_assert!(serde_json::from_str::<RemovalVisibility>(&bad_hide).is_err());
            }
        }
    }
}
