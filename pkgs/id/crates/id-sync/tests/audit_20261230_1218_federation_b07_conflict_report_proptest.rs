//! Property-based tests for `id_sync::federation::slices::b07_conflict_report`.
//!
//! Covers `VersionHeader` canonical wire codec round-trips and rejection paths,
//! `conflict_key` set-invariance, and `ConflictReport` deterministic addressing
//! and resolution-parent consistency.

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    ConflictKey, ConflictReport, Digest32, ObjectId, VERSION_DOMAIN, VersionHeader, VersionRef,
    conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::{EventId, IngressPath};
use proptest::prelude::*;

fn event_id(tag: u8) -> EventId {
    [tag; 32]
}

fn object_id(tag: u8) -> ObjectId {
    [tag.wrapping_add(50); 32]
}

fn digest32(tag: u8) -> Digest32 {
    [tag.wrapping_add(100); 32]
}

fn make_version_ref(tag: u8, obj: ObjectId, scope: String) -> VersionRef {
    VersionRef {
        event_id: event_id(tag),
        object_id: obj,
        parents: Vec::new(),
        resolves: None,
        signer: format!("signer-{tag}"),
        verifying_key: [tag.wrapping_add(1); 32],
        path: IngressPath::Remote,
        source: format!("peer-{tag}"),
        scope,
        issued_at: u64::from(tag) * 10,
        body_digest: digest32(tag),
        body_len: u64::from(tag),
    }
}

proptest! {
    #[test]
    fn version_header_encode_decode_canonicalizes_parents_and_is_idempotent(
        obj_tag in any::<u8>(),
        resolves_tag in prop::option::of(any::<u8>()),
        parent_tags in prop::collection::vec(0u8..32u8, 0..=10),
        body in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let header = VersionHeader {
            object_id: object_id(obj_tag),
            resolves: resolves_tag.map(digest32),
            parents: parent_tags.iter().copied().map(event_id).collect(),
            body: body.clone(),
        };

        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = match VersionHeader::decode(&encoded) {
            Some(h) => h,
            None => return Err(TestCaseError::fail("canonical VersionHeader failed to decode".to_string())),
        };

        let expected_parents: Vec<EventId> = parent_tags
            .into_iter()
            .map(event_id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        prop_assert_eq!(decoded.object_id, header.object_id);
        prop_assert_eq!(&decoded.resolves, &header.resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);
        prop_assert_eq!(&decoded.encode(), &encoded);
    }

    #[test]
    fn version_header_decode_rejects_bad_domain_tag_truncation_and_unsorted_parents(
        obj_tag in any::<u8>(),
        p1 in 0u8..120u8,
        p2_delta in 1u8..120u8,
        bad_tag in 2u8..=255u8,
        domain_idx in 0usize..VERSION_DOMAIN.len(),
        body in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let id1 = event_id(p1);
        let id2 = event_id(p1 + p2_delta);
        let header = VersionHeader {
            object_id: object_id(obj_tag),
            resolves: None,
            parents: vec![id1, id2],
            body,
        };
        let encoded = header.encode();

        // 1. Corrupted domain prefix is rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[domain_idx] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // 2. Invalid resolves tag (at offset VERSION_DOMAIN.len() + 32) is rejected.
        let tag_offset = VERSION_DOMAIN.len() + 32;
        let mut invalid_tag = encoded.clone();
        invalid_tag[tag_offset] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&invalid_tag), None);

        // 3. Truncating before the end of the parent table is rejected.
        let min_header_len = tag_offset + 1 + 4 + 64;
        prop_assert_eq!(VersionHeader::decode(&encoded[..min_header_len - 1]), None);

        // 4. Swapping the two parents so parents[0] > parents[1] is rejected.
        let parents_offset = tag_offset + 1 + 4;
        let mut unsorted = encoded.clone();
        unsorted[parents_offset..parents_offset + 32].copy_from_slice(&id2);
        unsorted[parents_offset + 32..parents_offset + 64].copy_from_slice(&id1);
        prop_assert_eq!(VersionHeader::decode(&unsorted), None);

        // 5. Duplicating parent 0 into parent 1 (parents[0] == parents[1]) is rejected.
        let mut dup_parent = encoded;
        dup_parent[parents_offset + 32..parents_offset + 64].copy_from_slice(&id1);
        prop_assert_eq!(VersionHeader::decode(&dup_parent), None);
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_insensitive(
        tags in prop::collection::vec(0u8..200u8, 1..=10),
        extra_tag in 200u8..=255u8,
    ) {
        let forward: Vec<EventId> = tags.iter().copied().map(event_id).collect();
        let mut reversed = forward.clone();
        reversed.reverse();
        let mut duplicated = forward.clone();
        duplicated.extend_from_slice(&forward);

        let key_fwd: ConflictKey = conflict_key(&forward);
        prop_assert_eq!(key_fwd, conflict_key(&reversed));
        prop_assert_eq!(key_fwd, conflict_key(&duplicated));

        let mut extended = forward;
        extended.push(event_id(extra_tag));
        prop_assert_ne!(key_fwd, conflict_key(&extended));
    }

    #[test]
    fn conflict_report_addressing_and_conflict_key_are_consistent(
        obj_tag in any::<u8>(),
        v_tags in prop::collection::btree_set(0u8..64u8, 2..=5),
        detected_at in 0u64..=1_000_000u64,
        retain_for in 1u64..=100_000u64,
    ) {
        let obj = object_id(obj_tag);
        let versions: Vec<VersionRef> = v_tags
            .into_iter()
            .map(|t| make_version_ref(t, obj, "scope-a".to_string()))
            .collect();
        let report = ConflictReport {
            object_id: obj,
            versions,
            base: Vec::new(),
            scopes: vec!["scope-a".to_string()],
            policy_digest: digest32(7),
            detected_at,
            expires_at: detected_at + retain_for,
            supersedes: None,
        };

        let id1 = report.report_id();
        let id2 = report.report_id();
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(report.conflict_key(), conflict_key(&report.resolution_parents()));

        let mut shifted = report;
        shifted.detected_at = shifted.detected_at.wrapping_add(1);
        prop_assert_ne!(id1, shifted.report_id());
    }
}
