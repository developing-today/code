//! Property-based tests for `id_store::removal_visibility` content-on-removal
//! policy invariants, axis independence, serde persistence round-trips, and
//! strict schema boundaries.
//!
//! Refs #4405, #5885, #10255, #9115

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;
use serde_json::Value;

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
        proptest::option::of(arb_hide_directive()),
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

#[test]
fn content_kind_ordering_and_snake_case_serde() {
    assert!(ContentKind::Document < ContentKind::Tag);
    assert_eq!(
        serde_json::to_string(&ContentKind::Document)
            .ok()
            .as_deref(),
        Some("\"document\"")
    );
    assert_eq!(
        serde_json::to_string(&ContentKind::Tag).ok().as_deref(),
        Some("\"tag\"")
    );
    assert_eq!(
        serde_json::to_string(&MembershipState::Active)
            .ok()
            .as_deref(),
        Some("\"active\"")
    );
    assert_eq!(
        serde_json::to_string(&MembershipState::Voided)
            .ok()
            .as_deref(),
        Some("\"voided\"")
    );
}

proptest! {
    #[test]
    fn prop_visibility_truth_table_all_axes(record in arb_removal_visibility()) {
        let expected = if record.concurrent_with_removal && record.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);
    }

    #[test]
    fn prop_membership_axis_is_independent_of_visibility(record in arb_removal_visibility()) {
        let flipped_membership = match record.membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        let flipped = RemovalVisibility {
            membership: flipped_membership,
            ..record.clone()
        };
        prop_assert_eq!(record.visibility(), flipped.visibility());
        prop_assert_eq!(record.is_visible(), flipped.is_visible());
    }

    #[test]
    fn prop_kept_constructor_invariants(
        content_id in ".*",
        kind in arb_content_kind(),
        membership in arb_membership_state(),
    ) {
        let record = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(record.content_id.as_str(), content_id.as_str());
        prop_assert_eq!(record.kind, kind);
        prop_assert!(record.concurrent_with_removal);
        prop_assert_eq!(record.membership, membership);
        prop_assert_eq!(&record.hide, &None);
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());
    }

    #[test]
    fn prop_serde_json_round_trip_preserves_record_and_decision(record in arb_removal_visibility()) {
        let encoded = serde_json::to_string(&record);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<RemovalVisibility, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(&back, &record);
                prop_assert_eq!(back.visibility(), record.visibility());
                prop_assert_eq!(back.is_visible(), record.is_visible());
            }
        }
    }

    #[test]
    fn prop_hide_none_omitted_in_json_and_null_deserializes_to_none(
        content_id in "[a-zA-Z0-9_-]{0,64}",
        kind in arb_content_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership_state(),
    ) {
        let record = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide: None,
        };
        let encoded = serde_json::to_value(&record);
        prop_assert!(encoded.is_ok());
        if let Ok(mut val) = encoded {
            if let Some(obj) = val.as_object_mut() {
                prop_assert!(!obj.contains_key("hide"));
                obj.insert("hide".to_owned(), Value::Null);
            }
            let decoded: Result<RemovalVisibility, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(&back, &record);
                prop_assert_eq!(back.visibility(), Visibility::Visible);
            }
        }
    }

    #[test]
    fn prop_deny_unknown_fields_on_removal_visibility_and_hide_directive(
        record in arb_removal_visibility(),
        directive in arb_hide_directive(),
        extra_key in "[a-z_]{1,24}",
    ) {
        let known_rec_keys = [
            "content_id",
            "kind",
            "concurrent_with_removal",
            "membership",
            "hide",
        ];
        if !known_rec_keys.contains(&extra_key.as_str())
            && let Ok(mut val) = serde_json::to_value(&record)
            && let Some(obj) = val.as_object_mut()
        {
            obj.insert(extra_key.clone(), Value::Bool(true));
            prop_assert!(serde_json::from_value::<RemovalVisibility>(val).is_err());
        }

        let known_dir_keys = ["issued_by", "reason"];
        if !known_dir_keys.contains(&extra_key.as_str())
            && let Ok(mut val) = serde_json::to_value(&directive)
            && let Some(obj) = val.as_object_mut()
        {
            obj.insert(extra_key, Value::String("extra".to_owned()));
            prop_assert!(serde_json::from_value::<HideDirective>(val).is_err());
        }
    }

    #[test]
    fn prop_invalid_enum_variants_fail_deserialization(raw in "[a-zA-Z0-9_-]{0,32}") {
        if raw != "document" && raw != "tag" {
            let val = Value::String(raw.clone());
            prop_assert!(serde_json::from_value::<ContentKind>(val).is_err());
        }
        if raw != "active" && raw != "voided" {
            let val = Value::String(raw);
            prop_assert!(serde_json::from_value::<MembershipState>(val).is_err());
        }
    }
}
