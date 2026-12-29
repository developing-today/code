//! Property-based tests for [`id_sync::federation::slices::b07_conflict_report`].
//!
//! Covers [`VersionHeader`] canonical `encode`/`decode` round-trips, parent
//! sorting/deduplication, malformed payload rejection (bad domain, invalid
//! `resolves` tag, truncation, duplicate/descending parents), [`conflict_key`]
//! permutation/duplicate invariance, and [`ConflictReport`] canonical address
//! determinism.

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, VERSION_DOMAIN, VersionHeader, VersionRef, conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::IngressPath;
use proptest::prelude::*;

/// Builds a 32-byte identifier strategy.
fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

/// Builds an arbitrary [`IngressPath`].
fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

/// Builds an arbitrary [`VersionHeader`].
fn arb_version_header() -> impl Strategy<Value = VersionHeader> {
    (
        arb_id32(),
        prop::option::of(arb_id32()),
        prop::collection::vec(arb_id32(), 0..6),
        prop::collection::vec(any::<u8>(), 0..64),
    )
        .prop_map(|(object_id, resolves, parents, body)| VersionHeader {
            object_id,
            resolves,
            parents,
            body,
        })
}

/// Builds an arbitrary [`VersionRef`].
fn arb_version_ref() -> impl Strategy<Value = VersionRef> {
    (
        arb_id32(),
        arb_id32(),
        prop::collection::vec(arb_id32(), 0..4),
        prop::option::of(arb_id32()),
        "[a-z0-9._-]{1,16}",
        arb_id32(),
        arb_ingress_path(),
        "[a-z0-9._-]{1,16}",
        "[a-z0-9:/._-]{1,16}",
        any::<u64>(),
        arb_id32(),
        any::<u64>(),
    )
        .prop_map(
            |(
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            )| VersionRef {
                event_id,
                object_id,
                parents,
                resolves,
                signer,
                verifying_key,
                path,
                source,
                scope,
                issued_at,
                body_digest,
                body_len,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn version_header_canonical_encode_decode_roundtrip_and_dedup(
        header in arb_version_header(),
    ) {
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let Some(decoded) = VersionHeader::decode(&encoded) else {
            return Err(TestCaseError::fail("canonical VersionHeader failed to decode"));
        };

        let expected_parents: Vec<[u8; 32]> = header
            .parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        prop_assert_eq!(decoded.object_id, header.object_id);
        prop_assert_eq!(decoded.resolves, header.resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &header.body);

        // Canonical re-encoding is idempotent.
        prop_assert_eq!(decoded.encode(), encoded.clone());
    }

    #[test]
    fn version_header_decode_rejects_bad_domain_tag_truncation_and_unsorted_parents(
        object_id in arb_id32(),
        p1 in arb_id32(),
        p2 in arb_id32(),
        bad_tag in 2u8..=u8::MAX,
        body in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let canonical = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![p1, p2],
            body: body.clone(),
        }
        .encode();

        // Wrong domain prefix must fail.
        let mut wrong_domain = canonical.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert!(VersionHeader::decode(&wrong_domain).is_none());

        // Unknown resolves tag (>= 2) must fail.
        let tag_offset = VERSION_DOMAIN.len() + 32;
        let mut bad_tag_bytes = canonical.clone();
        bad_tag_bytes[tag_offset] = bad_tag;
        prop_assert!(VersionHeader::decode(&bad_tag_bytes).is_none());

        // Truncated before body must fail.
        let min_len = VERSION_DOMAIN.len() + 32 + 1 + 4;
        for cut in [0usize, VERSION_DOMAIN.len() - 1, tag_offset, min_len - 1] {
            prop_assert!(VersionHeader::decode(&canonical[..cut]).is_none());
        }

        // Duplicate parent must fail.
        let mut dup_payload = VERSION_DOMAIN.to_vec();
        dup_payload.extend_from_slice(&object_id);
        dup_payload.push(0);
        dup_payload.extend_from_slice(&2u32.to_be_bytes());
        dup_payload.extend_from_slice(&p1);
        dup_payload.extend_from_slice(&p1);
        dup_payload.extend_from_slice(&body);
        prop_assert!(VersionHeader::decode(&dup_payload).is_none());

        // Descending parents must fail whenever p1 != p2.
        if p1 != p2 {
            let (hi, lo) = if p1 > p2 { (p1, p2) } else { (p2, p1) };
            let mut desc_payload = VERSION_DOMAIN.to_vec();
            desc_payload.extend_from_slice(&object_id);
            desc_payload.push(0);
            desc_payload.extend_from_slice(&2u32.to_be_bytes());
            desc_payload.extend_from_slice(&hi);
            desc_payload.extend_from_slice(&lo);
            desc_payload.extend_from_slice(&body);
            prop_assert!(VersionHeader::decode(&desc_payload).is_none());
        }
    }

    #[test]
    fn conflict_key_order_and_duplicate_invariance_and_report_id_determinism(
        ids in prop::collection::vec(arb_id32(), 0..8),
        object_id in arb_id32(),
        v1 in arb_version_ref(),
        v2 in arb_version_ref(),
        base in prop::collection::vec(arb_id32(), 0..3),
        scopes in prop::collection::vec("[a-z0-9:/._-]{1,12}", 0..3),
        policy_digest in arb_id32(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in prop::option::of(arb_id32()),
    ) {
        let mut reversed = ids.clone();
        reversed.reverse();
        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);

        let key_orig = conflict_key(&ids);
        prop_assert_eq!(conflict_key(&reversed), key_orig);
        prop_assert_eq!(conflict_key(&duplicated), key_orig);

        let report = ConflictReport {
            object_id,
            versions: vec![v1.clone(), v2.clone()],
            base,
            scopes,
            policy_digest,
            detected_at,
            expires_at,
            supersedes,
        };
        let bytes1 = report.canonical_bytes();
        let bytes2 = report.canonical_bytes();
        prop_assert_eq!(&bytes1, &bytes2);

        let id1 = report.report_id();
        let id2 = report.report_id();
        prop_assert_eq!(id1, id2);

        let parents = report.resolution_parents();
        prop_assert_eq!(parents, vec![v1.event_id, v2.event_id]);
        prop_assert_eq!(report.conflict_key(), conflict_key(&[v1.event_id, v2.event_id]));

        // Mutating detected_at changes the report's canonical bytes and address.
        let mut mutated = report;
        mutated.detected_at = mutated.detected_at.wrapping_add(1);
        prop_assert_ne!(mutated.canonical_bytes(), bytes1);
        prop_assert_ne!(mutated.report_id(), id1);
    }
}
