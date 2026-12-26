//! Cross-module property-based tests for `cap_baseline`, `cap_disclosure`, and
//! `owner_review` (`20261224-100430z`).
//!
//! Verifies:
//! - `CapBaseline` establish/connect/narrow/hold lifecycle and idempotent
//!   `revoke_class` transitions in `BaselineStore`.
//! - `CapabilityDisclosure::from_scan` acceptance of registered provider sets
//!   and `DisclosureError::UnknownRequested` rejection for unknown names.
//! - `owner_review::short_key` deterministic hex prefixing and `ReviewQueue`
//!   fail-closed `NotPending` behavior on unknown request IDs.

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT};
use id_caps::cap_disclosure::{CapabilityDisclosure, DisclosureError};
use id_caps::owner_review::{ReviewError, ReviewQueue, short_key};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_baseline_establish_narrow_and_hold_on_reexpansion(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        rel1 in "rel-[a-z0-9]{1,8}",
        rel2 in "rel2-[a-z0-9]{1,8}",
        rel3 in "rel3-[a-z0-9]{1,8}",
    ) {
        let initial = BTreeSet::from([CLASS_CHAT_READ.to_owned(), CLASS_NET_OUT.to_owned()]);
        let initial_refs = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
        let narrower_refs = BTreeSet::from([CLASS_CHAT_READ]);

        prop_assert!(matches!(
            evaluate_connect(None, &rel1, Some(&initial_refs)),
            ConnectVerdict::FirstConnect { .. }
        ), "expected FirstConnect");

        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel1,
            initial,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T10:04:30Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), &rel1, Some(&initial_refs)),
            ConnectVerdict::SameReleaseAndTable
        );
        prop_assert!(matches!(
            evaluate_connect(Some(&baseline), &rel2, Some(&narrower_refs)),
            ConnectVerdict::Proceed { narrowed: true, .. }
        ), "expected Proceed");

        let narrowed = baseline.narrow(
            &rel2,
            BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-24T10:04:31Z",
        );
        prop_assert!(narrowed);
        prop_assert!(!baseline.message_set().contains(CLASS_NET_OUT));
        prop_assert!(matches!(
            evaluate_connect(Some(&baseline), &rel3, Some(&initial_refs)),
            ConnectVerdict::Hold(_)
        ));
    }

    #[test]
    fn prop_baseline_store_revoke_is_idempotent_and_triggers_diff(
        world_id in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let mut store = BaselineStore::new();
        let mut baseline = CapBaseline::establish(
            &world_id,
            "rel-1",
            BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T10:04:30Z",
        );
        prop_assert!(baseline.revoke_class(CLASS_CHAT_READ, "2026-12-24T10:04:31Z"));
        prop_assert!(!baseline.revoke_class(CLASS_CHAT_READ, "2026-12-24T10:04:32Z"));

        store.insert(baseline);
        prop_assert!(store.get(&world_id).is_some());
        let Some(diff) = store.evaluate(&world_id, &BTreeSet::from([CLASS_CHAT_READ])) else {
            prop_assert!(false, "inserted baseline must evaluate in store");
            return Ok(());
        };
        prop_assert!(diff.triggers());
    }

    #[test]
    fn prop_disclosure_from_scan_accepts_registered_and_rejects_unknown(
        indices in prop::collection::vec(0usize..128usize, 1..=5),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());

        let known_set: BTreeSet<String> = indices
            .iter()
            .map(|idx| entries[idx % entries.len()].name.to_owned())
            .collect();
        let Ok(disclosure) = CapabilityDisclosure::from_scan(known_set.clone(), None) else {
            prop_assert!(false, "registered capability set must build CapabilityDisclosure");
            return Ok(());
        };
        prop_assert_eq!(disclosure.requested_not_observed(), None);

        let mut with_unknown = known_set;
        let fake = format!("unregistered.cap.{unknown_suffix}");
        with_unknown.insert(fake.clone());
        match CapabilityDisclosure::from_scan(with_unknown, None) {
            Err(DisclosureError::UnknownRequested(unknown)) => {
                prop_assert!(unknown.contains(&fake));
            }
            other => {
                prop_assert!(false, "expected UnknownRequested, got {other:?}");
            }
        }
    }

    #[test]
    fn prop_owner_review_queue_fail_closed_and_short_key_hex(
        key in prop::array::uniform32(any::<u8>()),
        ttl_secs in 0u64..=86_400u64,
        request_id in any::<u64>(),
        now in any::<u64>(),
        approver in "[a-z]{1,12}",
    ) {
        let prefix_a = short_key(&key);
        let prefix_b = short_key(&key);
        prop_assert_eq!(&prefix_a, &prefix_b);
        prop_assert!(!prefix_a.is_empty());
        prop_assert!(prefix_a.bytes().all(|byte| byte.is_ascii_hexdigit()));

        let mut queue = ReviewQueue::new(ttl_secs);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert_eq!(queue.request(request_id), None);
        prop_assert!(queue.expire(now).is_empty());
        prop_assert_eq!(
            queue.deny(request_id, &approver, now),
            Err(ReviewError::NotPending { request_id })
        );
    }
}
