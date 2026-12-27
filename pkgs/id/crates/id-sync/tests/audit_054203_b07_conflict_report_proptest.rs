#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b07_conflict_report`
//! (Run 73 audit, Refs #4406, Refs #20785).

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, RetentionPolicy, VERSION_DOMAIN, VersionHeader, VersionRef, conflict_key,
    policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #[test]
    fn version_header_encode_decode_normalizes_parents_and_is_idempotent(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        body in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        prop_assert!(encoded.starts_with(VERSION_DOMAIN));

        let decoded = VersionHeader::decode(&encoded).expect("canonical header must decode");
        let expected_parents: Vec<[u8; 32]> =
            parents.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(&decoded.parents, &expected_parents);
        prop_assert_eq!(&decoded.body, &body);

        // Re-encoding the decoded header is byte-for-byte identical.
        prop_assert_eq!(decoded.encode(), encoded);
    }

    #[test]
    fn version_header_decode_rejects_corrupt_domain_tag_truncation_and_unsorted_parents(
        object_id in any::<[u8; 32]>(),
        p_a in any::<[u8; 32]>(),
        p_b in any::<[u8; 32]>(),
        bad_tag in 2u8..=255,
    ) {
        let mut raw = VERSION_DOMAIN.to_vec();
        raw.extend_from_slice(&object_id);
        raw.push(bad_tag);
        raw.extend_from_slice(&0u32.to_be_bytes());
        prop_assert!(VersionHeader::decode(&raw).is_none());

        // Truncated header must never panic and must return None.
        let valid = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![p_a],
            body: Vec::new(),
        }
        .encode();
        for cut in 0..valid.len() {
            prop_assert!(VersionHeader::decode(&valid[..cut]).is_none());
        }

        // Duplicate or descending parents must be rejected by decode.
        let (hi, lo) = if p_a >= p_b { (p_a, p_b) } else { (p_b, p_a) };
        let mut unsorted = VERSION_DOMAIN.to_vec();
        unsorted.extend_from_slice(&object_id);
        unsorted.push(0); // resolves = None
        unsorted.extend_from_slice(&2u32.to_be_bytes());
        unsorted.extend_from_slice(&hi);
        unsorted.extend_from_slice(&lo);
        prop_assert!(VersionHeader::decode(&unsorted).is_none());
    }

    #[test]
    fn conflict_key_is_order_and_duplicate_invariant(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
    ) {
        let k1 = conflict_key(&ids);

        let mut reversed = ids.clone();
        reversed.reverse();
        prop_assert_eq!(conflict_key(&reversed), k1);

        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);
        prop_assert_eq!(conflict_key(&duplicated), k1);
    }

    #[test]
    fn conflict_report_id_and_conflict_key_are_deterministic_and_sensitive(
        object_id in any::<[u8; 32]>(),
        ev1 in any::<[u8; 32]>(),
        ev2 in any::<[u8; 32]>(),
        vk in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        path in arb_ingress_path(),
        detected_at in 1u64..=1_000_000,
        expires_at in 1_000_001u64..=2_000_000,
    ) {
        let make_vref = |event_id: [u8; 32]| VersionRef {
            event_id,
            object_id,
            parents: Vec::new(),
            resolves: None,
            signer: "alice".to_owned(),
            verifying_key: vk,
            path,
            source: "peer-1".to_owned(),
            scope: "ns/a".to_owned(),
            issued_at: detected_at,
            body_digest,
            body_len: 42,
        };

        let report = ConflictReport {
            object_id,
            versions: vec![make_vref(ev1), make_vref(ev2)],
            base: Vec::new(),
            scopes: vec!["ns/a".to_owned()],
            policy_digest: [0x55; 32],
            detected_at,
            expires_at,
            supersedes: None,
        };

        let id1 = report.report_id();
        prop_assert_eq!(id1, report.report_id());
        prop_assert_eq!(report.resolution_parents(), vec![ev1, ev2]);
        prop_assert_eq!(report.conflict_key(), conflict_key(&[ev2, ev1]));

        let mut mutated = report;
        mutated.detected_at = detected_at.wrapping_add(1);
        prop_assert_ne!(mutated.report_id(), id1);
    }

    #[test]
    fn policy_digest_is_signer_order_invariant_and_sensitive_to_retention(
        vk_a in any::<[u8; 32]>(),
        vk_b in any::<[u8; 32]>(),
        max_age in 1u64..=86_400,
        max_future_skew in 0u64..=3_600,
        retain_for in 1u64..=86_400,
    ) {
        let mut scopes_a = BTreeSet::new();
        scopes_a.insert("ns/a".to_owned());
        let mut scopes_b = BTreeSet::new();
        scopes_b.insert("ns/b".to_owned());

        let sa = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: vk_a,
            scopes: scopes_a,
        };
        let sb = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: vk_b,
            scopes: scopes_b,
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&[sa.clone(), sb.clone()], freshness, retention);
        let d2 = policy_digest(&[sb, sa.clone()], freshness, retention);
        prop_assert_eq!(d1, d2);

        let d_changed = policy_digest(
            &[sa],
            freshness,
            RetentionPolicy {
                retain_for: retain_for.wrapping_add(1),
            },
        );
        prop_assert_ne!(d1, d_changed);
    }
}
