//! Property-based tests for `federation::slices::b04_signature_suites` and
//! `federation::slices::b15_peer_priority` (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b04_signature_suites::{
    ED25519_PUBLIC_KEY_LEN, ED25519_SIGNATURE_LEN, KNOWN_SUITES, SIGNATURE_DOMAIN_PREFIX,
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::federation::slices::b15_peer_priority::{
    RemoteEntry, RoutingAdvice, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

#[test]
fn b04_and_b15_constants_and_labels_are_stable() {
    assert_eq!(SUITE_ED25519_DET_CBOR_V1, 1);
    assert_eq!(ED25519_PUBLIC_KEY_LEN, 32);
    assert_eq!(ED25519_SIGNATURE_LEN, 64);
    assert_eq!(SIGNATURE_DOMAIN_PREFIX, b"id/atlas/sig/v1");
    assert!(!KNOWN_SUITES.is_empty());
    assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

    let v1 = SuiteRegistry::v1();
    assert!(!v1.is_empty());
    assert_eq!(v1.len(), 1);
    assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
    assert_eq!(v1.allowed(), &[SUITE_ED25519_DET_CBOR_V1]);

    let closed = SuiteRegistry::with_allowlist(&[]);
    assert!(closed.is_empty());
    assert_eq!(closed.len(), 0);
    assert!(!closed.allows(SUITE_ED25519_DET_CBOR_V1));

    assert_eq!(SkipReason::NoPolicy.as_str(), "no_policy");
    assert_eq!(SkipReason::PolicyNotInForce.as_str(), "policy_not_in_force");
    assert_eq!(
        SkipReason::ClassForbidsQuery.as_str(),
        "class_forbids_query"
    );
    assert_eq!(SkipReason::Disabled.as_str(), "disabled");
    assert_eq!(SkipReason::DuplicateEntry.as_str(), "duplicate_entry");

    assert_eq!(StopReason::LimitReached.as_str(), "limit_reached");
    assert_eq!(StopReason::Exhausted.as_str(), "exhausted");
    assert_eq!(StopReason::Deadline.as_str(), "deadline");
}

proptest! {
    #[test]
    fn b04_signing_preimage_format_and_unknown_suite_fail_closed(
        body_a in prop::collection::vec(any::<u8>(), 0..64),
        body_b in prop::collection::vec(any::<u8>(), 0..64),
        suite_id in 2u16..=u16::MAX,
        pubkey in any::<[u8; 32]>(),
    ) {
        let pre_a = signing_preimage(&body_a);
        prop_assert_eq!(
            pre_a.len(),
            SIGNATURE_DOMAIN_PREFIX.len() + 1 + body_a.len()
        );
        prop_assert!(pre_a.starts_with(SIGNATURE_DOMAIN_PREFIX));
        prop_assert_eq!(pre_a[SIGNATURE_DOMAIN_PREFIX.len()], 0u8);
        prop_assert_eq!(&pre_a[SIGNATURE_DOMAIN_PREFIX.len() + 1..], body_a.as_slice());

        if body_a != body_b {
            prop_assert_ne!(pre_a, signing_preimage(&body_b));
        }

        let v1 = SuiteRegistry::v1();
        prop_assert!(!v1.allows(suite_id));
        prop_assert!(known_suite(suite_id).is_none());

        // Empty bytes fail closed with a typed CBOR error, never panicking.
        prop_assert!(matches!(v1.verify(&[], &pubkey), Err(SuiteError::Cbor(_))));
    }

    #[test]
    fn b15_plan_partitions_remotes_and_flags_duplicates_and_missing_policies(
        req_bytes in any::<[u8; 32]>(),
        peers in prop::collection::vec(("[a-z]{3,8}", any::<u32>()), 0..16),
        now in any::<u64>(),
    ) {
        let remotes: Vec<RemoteEntry> = peers
            .iter()
            .map(|(peer_id, priority)| RemoteEntry {
                peer_id: peer_id.clone(),
                priority: *priority,
            })
            .collect();
        let policies = BTreeMap::new();
        let disabled = BTreeSet::new();
        let advice = RoutingAdvice::default();

        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );

        prop_assert_eq!(p.eligible_count() + p.skipped_count(), remotes.len());
        prop_assert!(p.is_empty());
        prop_assert_eq!(p.skipped_count(), remotes.len());

        let mut seen = BTreeSet::new();
        for (entry, (skipped_peer, reason)) in remotes.iter().zip(p.skipped.iter()) {
            prop_assert_eq!(skipped_peer, &entry.peer_id);
            if seen.insert(entry.peer_id.as_str()) {
                prop_assert_eq!(*reason, SkipReason::NoPolicy);
            } else {
                prop_assert_eq!(*reason, SkipReason::DuplicateEntry);
            }
        }
    }
}
