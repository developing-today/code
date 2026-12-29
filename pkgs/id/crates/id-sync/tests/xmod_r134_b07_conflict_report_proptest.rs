//! Property-based tests for `federation::slices::b07_conflict_report` (B07, #10248).
//!
//! Covers `VersionHeader` canonical encode/decode round-trips and malformed
//! wire rejection, `conflict_key` order/deduplication invariance, and
//! `policy_digest` / `ConflictReport` canonical determinism.

use std::collections::BTreeSet;

use id_sync::federation::slices::b07_conflict_report::{
    ConflictReport, RetentionPolicy, VERSION_DOMAIN, VersionHeader, VersionRef, conflict_key,
    policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn version_header_encode_decode_canonicalization_and_rejection(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..=6),
        body in prop::collection::vec(any::<u8>(), 0..=64),
        bad_tag in 2u8..=255u8,
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let decoded = match VersionHeader::decode(&encoded) {
            Some(h) => h,
            None => {
                prop_assert!(false, "encoded VersionHeader failed to decode");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents.as_slice(), expected_parents.as_slice());
        prop_assert_eq!(decoded.body.as_slice(), body.as_slice());
        prop_assert_eq!(decoded.encode(), encoded.clone());

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        // Unknown resolves tag must be rejected.
        let tag_idx = VERSION_DOMAIN.len() + 32;
        let mut bad_resolves = encoded.clone();
        bad_resolves[tag_idx] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&bad_resolves), None);

        // Truncating before the end of the fixed header must be rejected.
        let header_only_len = encoded.len() - body.len();
        if header_only_len > 0 {
            prop_assert_eq!(VersionHeader::decode(&encoded[..header_only_len - 1]), None);
        }

        // Non-strictly-ascending parents in raw wire bytes must be rejected.
        if expected_parents.len() >= 2 {
            let parents_offset = header_only_len - expected_parents.len() * 32;
            let mut non_ascending = encoded;
            // Overwrite second parent with first parent so pair[0] >= pair[1].
            let first = expected_parents[0];
            non_ascending[parents_offset + 32..parents_offset + 64].copy_from_slice(&first);
            prop_assert_eq!(VersionHeader::decode(&non_ascending), None);
        }
    }

    #[test]
    fn conflict_key_order_and_dedup_invariance(
        ids in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        extra in any::<[u8; 32]>(),
    ) {
        let base = conflict_key(&ids);

        let mut reversed = ids.clone();
        reversed.reverse();
        prop_assert_eq!(conflict_key(&reversed), base);

        let mut duplicated = ids.clone();
        duplicated.extend_from_slice(&ids);
        prop_assert_eq!(conflict_key(&duplicated), base);

        let sorted_deduped: Vec<[u8; 32]> = ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(conflict_key(&sorted_deduped), base);

        if !ids.contains(&extra) {
            let mut extended = ids;
            extended.push(extra);
            prop_assert_ne!(conflict_key(&extended), base);
        }
    }

    #[test]
    fn policy_digest_order_invariance_and_report_id_determinism(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        max_age in 1u64..=10_000,
        max_future_skew in 0u64..=1_000,
        retain_for in 1u64..=100_000,
        object_id in any::<[u8; 32]>(),
        ev_a in any::<[u8; 32]>(),
        ev_b in any::<[u8; 32]>(),
        detected_at in 0u64..=50_000,
    ) {
        let signers = vec![
            SignerAuthorization {
                identity: "signer-a".to_owned(),
                verifying_key: key_a,
                scopes: BTreeSet::from(["global".to_owned()]),
            },
            SignerAuthorization {
                identity: "signer-b".to_owned(),
                verifying_key: key_b,
                scopes: BTreeSet::from(["global".to_owned(), "team".to_owned()]),
            },
        ];
        let mut reversed_signers = signers.clone();
        reversed_signers.reverse();

        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let retention = RetentionPolicy { retain_for };

        let d1 = policy_digest(&signers, freshness, retention);
        let d2 = policy_digest(&reversed_signers, freshness, retention);
        prop_assert_eq!(d1, d2);

        let perturbed = policy_digest(
            &signers,
            freshness,
            RetentionPolicy {
                retain_for: retain_for.wrapping_add(1),
            },
        );
        prop_assert_ne!(d1, perturbed);

        let report = ConflictReport {
            object_id,
            versions: vec![
                VersionRef {
                    event_id: ev_a,
                    object_id,
                    parents: Vec::new(),
                    resolves: None,
                    signer: "signer-a".to_owned(),
                    verifying_key: key_a,
                    path: IngressPath::Remote,
                    source: "peer-1".to_owned(),
                    scope: "global".to_owned(),
                    issued_at: detected_at,
                    body_digest: [0x11; 32],
                    body_len: 12,
                },
                VersionRef {
                    event_id: ev_b,
                    object_id,
                    parents: Vec::new(),
                    resolves: None,
                    signer: "signer-b".to_owned(),
                    verifying_key: key_b,
                    path: IngressPath::Local,
                    source: "peer-2".to_owned(),
                    scope: "global".to_owned(),
                    issued_at: detected_at,
                    body_digest: [0x22; 32],
                    body_len: 18,
                },
            ],
            base: Vec::new(),
            scopes: vec!["global".to_owned()],
            policy_digest: d1,
            detected_at,
            expires_at: detected_at.saturating_add(retain_for),
            supersedes: None,
        };

        prop_assert_eq!(report.report_id(), report.report_id());
        prop_assert_eq!(report.resolution_parents(), vec![ev_a, ev_b]);
        prop_assert_eq!(report.conflict_key(), conflict_key(&[ev_a, ev_b]));
    }
}
