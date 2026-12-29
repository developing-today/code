//! Property-based tests for `id_store::removal_visibility` invariants.

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn content_kind_strategy() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn membership_strategy() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn hide_directive_strategy() -> impl Strategy<Value = HideDirective> {
    (".*", ".*").prop_map(|(issued_by, reason)| HideDirective { issued_by, reason })
}

fn removal_visibility_strategy() -> impl Strategy<Value = RemovalVisibility> {
    (
        ".*",
        content_kind_strategy(),
        any::<bool>(),
        membership_strategy(),
        prop::option::of(hide_directive_strategy()),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn visibility_policy_truth_table_and_is_visible_equivalence(
        record in removal_visibility_strategy(),
    ) {
        let expected = if record.concurrent_with_removal && record.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(record.visibility(), expected);
        prop_assert_eq!(record.is_visible(), expected == Visibility::Visible);
    }

    #[test]
    fn membership_state_axis_never_changes_visibility(
        content_id in ".*",
        kind in content_kind_strategy(),
        concurrent_with_removal in any::<bool>(),
        hide in prop::option::of(hide_directive_strategy()),
    ) {
        let active = RemovalVisibility {
            content_id: content_id.clone(),
            kind,
            concurrent_with_removal,
            membership: MembershipState::Active,
            hide: hide.clone(),
        };
        let voided = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership: MembershipState::Voided,
            hide,
        };
        prop_assert_eq!(active.visibility(), voided.visibility());
        prop_assert_eq!(active.is_visible(), voided.is_visible());
    }

    #[test]
    fn kept_constructor_sets_concurrent_default_visible_state(
        content_id in ".*",
        kind in content_kind_strategy(),
        membership in membership_strategy(),
    ) {
        let record = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(&record.content_id, &content_id);
        prop_assert_eq!(record.kind, kind);
        prop_assert!(record.concurrent_with_removal);
        prop_assert_eq!(record.membership, membership);
        prop_assert_eq!(&record.hide, &None);
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());
    }

    #[test]
    fn serde_json_round_trip_preserves_fields_and_skip_serializing_none(
        record in removal_visibility_strategy(),
    ) {
        let json = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: RemovalVisibility = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &record);
        prop_assert_eq!(decoded.visibility(), record.visibility());
        prop_assert_eq!(decoded.is_visible(), record.is_visible());

        let value = serde_json::to_value(&record)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let Some(obj) = value.as_object() else {
            return Err(TestCaseError::fail("expected JSON object"));
        };
        prop_assert_eq!(obj.contains_key("hide"), record.hide.is_some());
    }

    #[test]
    fn serde_deny_unknown_fields_rejects_extra_keys(
        record in removal_visibility_strategy(),
        directive in hide_directive_strategy(),
        extra_key in "[a-z][a-z0-9_]{1,16}",
    ) {
        let rec_known = ["content_id", "kind", "concurrent_with_removal", "membership", "hide"];
        let dir_known = ["issued_by", "reason"];

        if !rec_known.contains(&extra_key.as_str()) {
            let mut val = serde_json::to_value(&record)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            let Some(obj) = val.as_object_mut() else {
                return Err(TestCaseError::fail("expected JSON object"));
            };
            obj.insert(extra_key.clone(), serde_json::Value::Bool(true));
            prop_assert!(serde_json::from_value::<RemovalVisibility>(val).is_err());
        }

        if !dir_known.contains(&extra_key.as_str()) {
            let mut val = serde_json::to_value(&directive)
                .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
            let Some(obj) = val.as_object_mut() else {
                return Err(TestCaseError::fail("expected JSON object"));
            };
            obj.insert(extra_key, serde_json::Value::Bool(true));
            prop_assert!(serde_json::from_value::<HideDirective>(val).is_err());
        }
    }

    #[test]
    fn enum_snake_case_wire_format_and_unknown_variant_rejection(
        bad_variant in "[a-zA-Z0-9_-]{1,20}",
    ) {
        let doc_json = serde_json::to_string(&ContentKind::Document)
            .map_err(|err| TestCaseError::fail(format!("serialize Document failed: {err}")))?;
        let tag_json = serde_json::to_string(&ContentKind::Tag)
            .map_err(|err| TestCaseError::fail(format!("serialize Tag failed: {err}")))?;
        prop_assert_eq!(doc_json, "\"document\"");
        prop_assert_eq!(tag_json, "\"tag\"");

        let active_json = serde_json::to_string(&MembershipState::Active)
            .map_err(|err| TestCaseError::fail(format!("serialize Active failed: {err}")))?;
        let voided_json = serde_json::to_string(&MembershipState::Voided)
            .map_err(|err| TestCaseError::fail(format!("serialize Voided failed: {err}")))?;
        prop_assert_eq!(active_json, "\"active\"");
        prop_assert_eq!(voided_json, "\"voided\"");

        if bad_variant != "document" && bad_variant != "tag" {
            let val = serde_json::Value::String(bad_variant.clone());
            prop_assert!(serde_json::from_value::<ContentKind>(val).is_err());
        }
        if bad_variant != "active" && bad_variant != "voided" {
            let val = serde_json::Value::String(bad_variant);
            prop_assert!(serde_json::from_value::<MembershipState>(val).is_err());
        }
    }
}
