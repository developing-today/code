//! Property-based audit tests for `id_store::removal_visibility`.
//!
//! Validates IDEA-0285 content-on-removal visibility invariants:
//! - truth-table equivalence `visibility() == Hidden <=> concurrent_with_removal && hide.is_some()`
//! - strict orthogonality between `MembershipState` and reader visibility
//! - `RemovalVisibility::kept` constructor defaults
//! - JSON serde round-trip fidelity, `hide` omission when `None`, missing-`hide` default decoding,
//!   and `#[serde(deny_unknown_fields)]` rejection for arbitrary injected keys
//! - fail-closed rejection of invalid `ContentKind` and `MembershipState` wire strings
//! - `ContentKind` canonical ordering (`Document < Tag`)
//!
//! Refs #22342, #4405, #8750

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;
use serde_json::{Map, Value};

fn kind_strategy() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn membership_strategy() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn directive_strategy() -> impl Strategy<Value = HideDirective> {
    (".*", ".*").prop_map(|(issued_by, reason)| HideDirective { issued_by, reason })
}

fn record_strategy() -> impl Strategy<Value = RemovalVisibility> {
    (
        ".*",
        kind_strategy(),
        any::<bool>(),
        membership_strategy(),
        prop::option::of(directive_strategy()),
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

fn unknown_key_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}".prop_filter("must not collide with known fields", |key| {
        !matches!(
            key.as_str(),
            "content_id"
                | "kind"
                | "concurrent_with_removal"
                | "membership"
                | "hide"
                | "issued_by"
                | "reason"
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn visibility_matches_exact_truth_table_and_is_independent_of_membership(
        record in record_strategy(),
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
    fn kept_constructor_always_produces_concurrent_visible_record(
        content_id in ".*",
        kind in kind_strategy(),
        membership in membership_strategy(),
    ) {
        let rec = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert_eq!(&rec.content_id, &content_id);
        prop_assert_eq!(rec.kind, kind);
        prop_assert!(rec.concurrent_with_removal);
        prop_assert_eq!(rec.membership, membership);
        prop_assert!(rec.hide.is_none());
        prop_assert_eq!(rec.visibility(), Visibility::Visible);
        prop_assert!(rec.is_visible());
    }

    #[test]
    fn serde_round_trip_preserves_record_visibility_and_hide_skip_semantics(
        record in record_strategy(),
    ) {
        let json = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize record: {err}")))?;
        let val: Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("parse json value: {err}")))?;
        let obj = val
            .as_object()
            .ok_or_else(|| TestCaseError::fail("expected JSON object"))?;

        if record.hide.is_none() {
            prop_assert!(!obj.contains_key("hide"));
        } else {
            prop_assert!(obj.contains_key("hide"));
        }

        let expected_kind = match record.kind {
            ContentKind::Document => "document",
            ContentKind::Tag => "tag",
        };
        prop_assert_eq!(obj.get("kind").and_then(Value::as_str), Some(expected_kind));

        let expected_membership = match record.membership {
            MembershipState::Active => "active",
            MembershipState::Voided => "voided",
        };
        prop_assert_eq!(
            obj.get("membership").and_then(Value::as_str),
            Some(expected_membership)
        );

        let decoded: RemovalVisibility = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize record: {err}")))?;
        prop_assert_eq!(&decoded, &record);
        prop_assert_eq!(decoded.visibility(), record.visibility());
        prop_assert_eq!(decoded.is_visible(), record.is_visible());

        // Explicitly omitting `hide` decodes to `None` via #[serde(default)].
        let mut without_hide = obj.clone();
        without_hide.remove("hide");
        let decoded_no_hide: RemovalVisibility =
            serde_json::from_value(Value::Object(without_hide))
                .map_err(|err| TestCaseError::fail(format!("deserialize without hide: {err}")))?;
        prop_assert!(decoded_no_hide.hide.is_none());
        prop_assert_eq!(decoded_no_hide.visibility(), Visibility::Visible);
    }

    #[test]
    fn deny_unknown_fields_rejects_arbitrary_injected_keys(
        record in record_strategy(),
        directive in directive_strategy(),
        extra_key in unknown_key_strategy(),
        extra_bool in any::<bool>(),
    ) {
        let mut rec_val = serde_json::to_value(&record)
            .map_err(|err| TestCaseError::fail(format!("to_value record: {err}")))?;
        if let Some(map) = rec_val.as_object_mut() {
            map.insert(extra_key.clone(), Value::Bool(extra_bool));
        }
        prop_assert!(serde_json::from_value::<RemovalVisibility>(rec_val).is_err());

        let mut dir_val = serde_json::to_value(&directive)
            .map_err(|err| TestCaseError::fail(format!("to_value directive: {err}")))?;
        if let Some(map) = dir_val.as_object_mut() {
            map.insert(extra_key, Value::Bool(extra_bool));
        }
        prop_assert!(serde_json::from_value::<HideDirective>(dir_val).is_err());
    }

    #[test]
    fn invalid_enum_wire_values_are_rejected_fail_closed(
        bad_kind in ".*".prop_filter("not valid ContentKind", |s| {
            s != "document" && s != "tag"
        }),
        bad_membership in ".*".prop_filter("not valid MembershipState", |s| {
            s != "active" && s != "voided"
        }),
    ) {
        prop_assert!(serde_json::from_value::<ContentKind>(Value::String(bad_kind.clone())).is_err());
        prop_assert!(
            serde_json::from_value::<MembershipState>(Value::String(bad_membership.clone()))
                .is_err()
        );

        let mut obj = Map::new();
        obj.insert(String::from("content_id"), Value::String(String::from("c1")));
        obj.insert(String::from("kind"), Value::String(bad_kind));
        obj.insert(String::from("concurrent_with_removal"), Value::Bool(true));
        obj.insert(String::from("membership"), Value::String(String::from("active")));
        prop_assert!(serde_json::from_value::<RemovalVisibility>(Value::Object(obj)).is_err());

        let mut obj2 = Map::new();
        obj2.insert(String::from("content_id"), Value::String(String::from("c1")));
        obj2.insert(String::from("kind"), Value::String(String::from("document")));
        obj2.insert(String::from("concurrent_with_removal"), Value::Bool(true));
        obj2.insert(String::from("membership"), Value::String(bad_membership));
        prop_assert!(serde_json::from_value::<RemovalVisibility>(Value::Object(obj2)).is_err());
    }

    #[test]
    fn content_kind_ordering_is_strict_and_deterministic(
        a in kind_strategy(),
        b in kind_strategy(),
    ) {
        prop_assert!(ContentKind::Document < ContentKind::Tag);
        prop_assert_eq!(a == b, a.cmp(&b).is_eq());
    }
}
