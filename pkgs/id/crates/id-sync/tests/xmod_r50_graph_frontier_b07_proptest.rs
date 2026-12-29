//! Run 50 cross-module property-based tests for `graph_frontier`
//! and `federation::slices::b07_conflict_report` (`Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::federation::slices::b07_conflict_report::{
    RetentionPolicy, VersionHeader, conflict_key, policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, SignerAuthorization};
use id_sync::graph_frontier::GraphFrontier;
/// Local copy of the crate's `pub(crate)` hex encoder (identical
/// algorithm): lower-case hex, two characters per byte. The module is
/// crate-private, so the test carries its own copy.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

proptest! {
    #[test]
    fn graph_frontier_fail_closed_on_malformed_and_empty_store_inputs(
        author_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        bad_origin in "[^0-9a-fA-F]{1,20}",
        bad_group in "[^0-9a-fA-F]{1,20}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        let valid_origin = hex_encode(&author_bytes);
        let valid_group = hex_encode(&group_bytes);

        prop_assert!(!frontier.is_authorized(&bad_origin, &valid_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &bad_group));
        prop_assert!(!frontier.is_authorized(&valid_origin, &valid_group));
    }

    #[test]
    fn b07_version_header_encode_decode_canonicalizes_and_dedups_parents(
        object_id in any::<[u8; 32]>(),
        resolves in proptest::option::of(any::<[u8; 32]>()),
        parents in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        body in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical header must decode");

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Corrupt domain prefix -> None.
        let mut corrupted = encoded;
        corrupted[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&corrupted), None);
    }

    #[test]
    fn b07_conflict_key_is_permutation_and_duplicate_invariant(
        ids in proptest::collection::vec(any::<[u8; 32]>(), 1..8),
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut doubled = ids.clone();
        doubled.extend_from_slice(&ids);

        let k1 = conflict_key(&ids);
        let k2 = conflict_key(&reversed);
        let k3 = conflict_key(&doubled);
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1, k3);
    }

    #[test]
    fn b07_policy_digest_is_signer_order_invariant_and_sensitive_to_retention(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        max_age in 1u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
        retain_for in 1u64..10_000u64,
    ) {
        let s1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key_a,
            scopes: ["scope-a".to_owned()].into_iter().collect(),
        };
        let s2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: key_b,
            scopes: ["scope-b".to_owned()].into_iter().collect(),
        };
        let fw = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let ret = RetentionPolicy { retain_for };
        let d_ab = policy_digest(&[s1.clone(), s2.clone()], fw, ret);
        let d_ba = policy_digest(&[s2, s1], fw, ret);
        prop_assert_eq!(d_ab, d_ba);

        let ret_diff = RetentionPolicy {
            retain_for: retain_for + 1,
        };
        let d_diff = policy_digest(
            &[
                SignerAuthorization {
                    identity: "alice".to_owned(),
                    verifying_key: key_a,
                    scopes: ["scope-a".to_owned()].into_iter().collect(),
                },
                SignerAuthorization {
                    identity: "bob".to_owned(),
                    verifying_key: key_b,
                    scopes: ["scope-b".to_owned()].into_iter().collect(),
                },
            ],
            fw,
            ret_diff,
        );
        prop_assert_ne!(d_ab, d_diff);
    }
}
