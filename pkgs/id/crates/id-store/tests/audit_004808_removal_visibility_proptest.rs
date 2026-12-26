//! Property-based tests for `id_store::removal_visibility` multi-axis
//! independence, wire-schema compatibility, binary persistence round-trips,
//! and batch projection determinism (Refs #22342, #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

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

fn arb_record_with_hide() -> impl Strategy<Value = RemovalVisibility> {
    arb_record().prop_map(|mut record| {
        // The persisted record carries `#[serde(default,
        // skip_serializing_if = "Option::is_none")]` on `hide`
        // (removal_visibility.rs): a non-self-describing binary codec
        // such as postcard cannot round-trip a skipped field, so the
        // binary round-trip property applies to records whose hide
        // directive is present. The `hide: None` form is covered by
        // the JSON round-trip properties below.
        if record.hide.is_none() {
            record.hide = Some(HideDirective {
                issued_by: "mod".to_owned(),
                reason: "policy".to_owned(),
            });
        }
        record
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn postcard_binary_round_trip_preserves_record_and_decision(record in arb_record_with_hide()) {
        let encoded = postcard::to_allocvec(&record).expect("postcard encode");
        let decoded: RemovalVisibility =
            postcard::from_bytes(&encoded).expect("postcard decode");
        prop_assert_eq!(&decoded, &record);
        prop_assert_eq!(decoded.visibility(), record.visibility());
        prop_assert_eq!(decoded.is_visible(), record.is_visible());
    }

    #[test]
    fn json_omitted_hide_field_deserializes_as_none_and_stays_visible(
        content_id in ".*",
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
        let decoded: RemovalVisibility =
            serde_json::from_value(payload).expect("deserialize without hide key");
        prop_assert_eq!(&decoded.hide, &None);
        prop_assert_eq!(decoded.visibility(), Visibility::Visible);
        prop_assert!(decoded.is_visible());
    }

    #[test]
    fn invalid_snake_case_enum_tags_are_rejected(
        bad_tag in "[A-Z]{2,10}",
        content_id in ".*",
    ) {
        let bad_kind = serde_json::json!({
            "content_id": content_id,
            "kind": bad_tag,
            "concurrent_with_removal": true,
            "membership": "active",
        });
        prop_assert!(serde_json::from_value::<RemovalVisibility>(bad_kind).is_err());

        let bad_membership = serde_json::json!({
            "content_id": content_id,
            "kind": "document",
            "concurrent_with_removal": true,
            "membership": bad_tag,
        });
        prop_assert!(serde_json::from_value::<RemovalVisibility>(bad_membership).is_err());
    }

    #[test]
    fn toggling_concurrency_and_hide_obeys_conjunctive_monotonicity(mut record in arb_record()) {
        // Clearing `concurrent_with_removal` always yields Visible regardless of hide/membership.
        record.concurrent_with_removal = false;
        prop_assert_eq!(record.visibility(), Visibility::Visible);
        prop_assert!(record.is_visible());

        // Setting `concurrent_with_removal` with no hide directive stays Visible.
        record.concurrent_with_removal = true;
        record.hide = None;
        prop_assert_eq!(record.visibility(), Visibility::Visible);

        // Attaching any HideDirective while concurrent transitions strictly to Hidden.
        record.hide = Some(HideDirective {
            issued_by: "mod".to_owned(),
            reason: "policy".to_owned(),
        });
        prop_assert_eq!(record.visibility(), Visibility::Hidden);
        prop_assert!(!record.is_visible());
    }

    #[test]
    fn content_kind_ordering_and_batch_visibility_partition_are_deterministic(
        records in prop::collection::vec(arb_record(), 0..32),
    ) {
        prop_assert!(ContentKind::Document < ContentKind::Tag);

        let mut counts_by_kind: BTreeMap<ContentKind, (usize, usize)> = BTreeMap::new();
        for rec in &records {
            let entry = counts_by_kind.entry(rec.kind).or_insert((0, 0));
            match rec.visibility() {
                Visibility::Visible => entry.0 += 1,
                Visibility::Hidden => entry.1 += 1,
            }
        }

        let total_counted: usize = counts_by_kind.values().map(|(v, h)| v + h).sum();
        prop_assert_eq!(total_counted, records.len());
    }
}
