//! Property-based tests for `id_sync::federation::slices::b07_conflict_report` (#10248).
//!
//! Covers `VersionHeader` canonical encode/decode round-trips, parent sorting
//! and deduplication, malformed payload rejection (wrong domain, bad resolves
//! tag, truncation, non-strictly-ascending parents), `conflict_key` set
//! invariance, and `ConflictReport` canonical addressing.

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    conflict_key, ConflictKey, ConflictReport, Digest32, ObjectId, VersionHeader, VersionRef,
    VERSION_DOMAIN,
};
use id_sync::federation::slices::b32_ingest_gate::{EventId, IngressPath};
use proptest::prelude::*;

fn sample_version_ref(event_id: EventId, object_id: ObjectId, body_digest: Digest32) -> VersionRef {
    VersionRef {
        event_id,
        object_id,
        parents: Vec::new(),
        resolves: None,
        signer: "alice".to_owned(),
        verifying_key: [7u8; 32],
        path: IngressPath::Remote,
        source: "peer-1".to_owned(),
        scope: "scope-main".to_owned(),
        issued_at: 1_000,
        body_digest,
        body_len: 16,
    }
}

proptest! {
    #[test]
    fn version_header_encode_decode_round_trips_and_canonicalizes_parents(
        object_id in any::<ObjectId>(),
        resolves in prop::option::of(any::<ConflictKey>()),
        parents in prop::collection::vec(any::<EventId>(), 0..=8),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        let expected_parents: Vec<EventId> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        prop_assert_eq!(
            decoded,
            Some(VersionHeader {
                object_id,
                resolves,
                parents: expected_parents,
                body,
            })
        );
    }

    #[test]
    fn version_header_decode_rejects_bad_domain_tag_truncation_and_unsorted_parents(
        object_id in any::<ObjectId>(),
        parent_a in any::<EventId>(),
        parent_b in any::<EventId>(),
        bad_tag in 2u8..=u8::MAX,
    ) {
        // Wrong domain prefix is rejected.
        let mut wrong_domain = b"wrong-domain/v1".to_vec();
        wrong_domain.extend_from_slice(&object_id);
        wrong_domain.push(0);
        wrong_domain.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Unknown resolves tag (>= 2) is rejected.
        let mut bad_resolves = VERSION_DOMAIN.to_vec();
        bad_resolves.extend_from_slice(&object_id);
        bad_resolves.push(bad_tag);
        bad_resolves.extend_from_slice(&0u32.to_be_bytes());
        prop_assert_eq!(VersionHeader::decode(&bad_resolves), None);

        // Truncated parent list is rejected.
        let mut truncated = VERSION_DOMAIN.to_vec();
        truncated.extend_from_slice(&object_id);
        truncated.push(0);
        truncated.extend_from_slice(&2u32.to_be_bytes());
        truncated.extend_from_slice(&parent_a);
        prop_assert_eq!(VersionHeader::decode(&truncated), None);

        // Duplicate or descending parents are rejected.
        let (hi, lo) = if parent_a >= parent_b {
            (parent_a, parent_b)
        } else {
            (parent_b, parent_a)
        };
        let mut non_ascending = VERSION_DOMAIN.to_vec();
        non_ascending.extend_from_slice(&object_id);
        non_ascending.push(0);
        non_ascending.extend_from_slice(&2u32.to_be_bytes());
        non_ascending.extend_from_slice(&hi);
        non_ascending.extend_from_slice(&lo);
        prop_assert_eq!(VersionHeader::decode(&non_ascending), None);
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_invariant(
        ids in prop::collection::vec(any::<EventId>(), 1..=8),
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let k1 = conflict_key(&ids);
        let k2 = conflict_key(&reversed);
        let k3 = conflict_key(&duplicated);
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1, k3);
    }

    #[test]
    fn conflict_report_address_is_deterministic_and_sensitive_to_metadata(
        object_id in any::<ObjectId>(),
        e1 in any::<EventId>(),
        e2 in any::<EventId>(),
        d1 in any::<Digest32>(),
        d2 in any::<Digest32>(),
        policy_digest in any::<Digest32>(),
        detected_at in 0u64..=100_000,
        retain_for in 1u64..=10_000,
    ) {
        prop_assume!(e1 != e2);
        let (lo, hi) = if e1 < e2 { (e1, e2) } else { (e2, e1) };

        let report = ConflictReport {
            object_id,
            versions: vec![
                sample_version_ref(lo, object_id, d1),
                sample_version_ref(hi, object_id, d2),
            ],
            base: Vec::new(),
            scopes: vec!["scope-main".to_owned()],
            policy_digest,
            detected_at,
            expires_at: detected_at + retain_for,
            supersedes: None,
        };

        prop_assert_eq!(report.resolution_parents(), vec![lo, hi]);
        prop_assert_eq!(report.conflict_key(), conflict_key(&[hi, lo]));
        prop_assert_eq!(report.report_id(), report.clone().report_id());

        let mut shifted = report.clone();
        shifted.detected_at = detected_at + 1;
        prop_assert_ne!(report.canonical_bytes(), shifted.canonical_bytes());
        prop_assert_ne!(report.report_id(), shifted.report_id());
    }
}
