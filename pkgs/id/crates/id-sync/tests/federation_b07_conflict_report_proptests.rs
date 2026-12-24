//! Property-based tests for B07 conflict report wire encoding, decoding error paths,
//! and canonical report identity invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/record_join.rs"]
#[allow(dead_code)]
mod record_join;

#[path = "../src/federation/slices/b07_conflict_report.rs"]
#[allow(dead_code)]
mod b07;

use std::collections::BTreeSet;

use b07::{ConflictKey, ConflictReport, ObjectId, VERSION_DOMAIN, VersionHeader, VersionRef};
use b32_ingest_gate::{EventId, IngressPath};
use proptest::prelude::*;

fn bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn version_ref_strategy(object_id: ObjectId) -> impl Strategy<Value = VersionRef> {
    (
        bytes32(),
        prop::collection::vec(bytes32(), 0..3),
        proptest::option::of(bytes32()),
        "[a-z]{1,10}",
        bytes32(),
        ingress_path(),
        "[a-z0-9-]{1,10}",
        "[a-z]{1,8}",
        any::<u64>(),
        bytes32(),
        any::<u64>(),
    )
        .prop_map(
            move |(
                event_id,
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
    #[test]
    fn version_header_encode_decode_roundtrip_canonicalizes_parents(
        object_id in bytes32(),
        resolves in proptest::option::of(bytes32()),
        parents in prop::collection::vec(bytes32(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).expect("canonical encoding must decode");
        let expected_parents: Vec<EventId> =
            parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Re-encoding a decoded header is byte-for-byte idempotent.
        prop_assert_eq!(decoded.encode(), encoded);
    }

    #[test]
    fn version_header_decode_rejects_corrupted_domain_or_truncation(
        object_id in bytes32(),
        resolves in proptest::option::of(bytes32()),
        parents in prop::collection::vec(bytes32(), 0..3),
        body in prop::collection::vec(any::<u8>(), 0..16),
        domain_flip in 0usize..VERSION_DOMAIN.len(),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents,
            body: body.clone(),
        };
        let encoded = header.encode();

        let mut bad_domain = encoded.clone();
        bad_domain[domain_flip] ^= 0x01;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Any prefix strictly shorter than the header portion (everything before body) must fail.
        let header_len = encoded.len() - body.len();
        for cut in 0..header_len {
            prop_assert_eq!(VersionHeader::decode(&encoded[..cut]), None);
        }
    }

    #[test]
    fn version_header_decode_rejects_unknown_resolves_tag(
        object_id in bytes32(),
        bad_tag in 2u8..=u8::MAX,
        body in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let mut raw = VERSION_DOMAIN.to_vec();
        raw.extend_from_slice(&object_id);
        raw.push(bad_tag);
        raw.extend_from_slice(&0u32.to_be_bytes());
        raw.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&raw), None);
    }

    #[test]
    fn version_header_decode_rejects_duplicate_or_descending_parents(
        object_id in bytes32(),
        resolves in proptest::option::of(bytes32()),
        p_lo in bytes32(),
        p_hi in bytes32(),
        body in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let (first, second) = if p_lo >= p_hi { (p_lo, p_hi) } else { (p_hi, p_lo) };
        let mut raw = VERSION_DOMAIN.to_vec();
        raw.extend_from_slice(&object_id);
        match resolves {
            None => raw.push(0),
            Some(key) => {
                raw.push(1);
                raw.extend_from_slice(&key);
            }
        }
        raw.extend_from_slice(&2u32.to_be_bytes());
        raw.extend_from_slice(&first);
        raw.extend_from_slice(&second);
        raw.extend_from_slice(&body);
        prop_assert_eq!(VersionHeader::decode(&raw), None);
    }

    #[test]
    fn conflict_report_canonical_bytes_and_id_are_deterministic_and_sensitive(
        object_id in bytes32(),
        base in prop::collection::vec(bytes32(), 0..3),
        scopes in prop::collection::vec("[a-z]{1,8}", 0..3),
        policy_digest in bytes32(),
        detected_at in any::<u64>(),
        expires_at in any::<u64>(),
        supersedes in proptest::option::of(bytes32()),
        v1 in version_ref_strategy([1u8; 32]),
        v2 in version_ref_strategy([1u8; 32]),
    ) {
        let mut v1 = v1;
        let mut v2 = v2;
        v1.object_id = object_id;
        v2.object_id = object_id;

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

        prop_assert_eq!(report.canonical_bytes(), report.canonical_bytes());
        let id = report.report_id();
        prop_assert_eq!(id, report.report_id());
        prop_assert_eq!(report.resolution_parents(), vec![v1.event_id, v2.event_id]);

        let mut flipped_obj = report.clone();
        flipped_obj.object_id[0] ^= 0xFF;
        prop_assert_ne!(flipped_obj.report_id(), id);

        let mut flipped_ts = report.clone();
        flipped_ts.detected_at = detected_at.wrapping_add(1);
        prop_assert_ne!(flipped_ts.report_id(), id);

        let mut flipped_sup = report;
        flipped_sup.supersedes = Some(match supersedes {
            Some(mut prev) => {
                prev[0] ^= 0x01;
                prev
            }
            None => ConflictKey::default(),
        });
        prop_assert_ne!(flipped_sup.report_id(), id);
    }
}
