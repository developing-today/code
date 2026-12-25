#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `federation::slices::b06_rejection_events`,
//! `federation::slices::b07_conflict_report`, and `federation::slices::b09_anti_entropy`.
//!
//! Covers:
//! - `ObservedGate` append-only rejection chain integrity (`verify_chain`), tamper detection
//!   (`ChainError::Sequence`, `ChainError::Link`), class counts summing to `log.len()`,
//!   and `policy_digest` permutation invariance over signer ordering.
//! - `VersionHeader::encode` / `decode` canonical parent sorting/deduplication round-trip
//!   and rejection of unsorted or domain-corrupted payloads.
//! - `b09_anti_entropy`: `object_digest` determinism, `Inventory::summary`, `diverged_objects`
//!   symmetry, and exact `divergence` (`missing_local` / `missing_remote`) antisymmetry.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, policy_digest, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::VersionHeader;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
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
    fn b06_policy_digest_is_permutation_invariant_across_signers(
        signer_specs in proptest::collection::vec(
            ("[a-z]{3,10}", any::<[u8; 32]>(), proptest::collection::btree_set("[a-z]{2,8}", 0..4)),
            1..8,
        ),
        max_age in 1u64..10_000u64,
        max_future_skew in 0u64..1_000u64,
    ) {
        let signers: Vec<SignerAuthorization> = signer_specs
            .into_iter()
            .map(|(identity, verifying_key, scopes)| SignerAuthorization {
                identity,
                verifying_key,
                scopes,
            })
            .collect();
        let mut reversed = signers.clone();
        reversed.reverse();
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        prop_assert_eq!(
            policy_digest(&signers, freshness),
            policy_digest(&reversed, freshness)
        );
    }

    #[test]
    fn b06_observed_gate_builds_verifiable_chain_and_detects_tampering(
        refusals in proptest::collection::vec(
            (arb_ingress_path(), "[a-z]{3,10}", any::<[u8; 32]>(), any::<[u8; 32]>(), proptest::collection::vec(any::<u8>(), 0..32)),
            1..8,
        ),
        now in 1_000u64..100_000u64,
    ) {
        let mut gate = ObservedGate::new(
            vec![],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        for (idx, (path, signer, vk, event_id, payload)) in refusals.into_iter().enumerate() {
            let env = Envelope {
                signer,
                verifying_key: vk,
                signature: None,
                scope: "test/scope".to_owned(),
                payload_digest: payload_digest(&payload),
                payload,
                event_id,
                issued_at: now,
            };
            let res = gate.admit(path, &env, now.saturating_add(idx as u64));
            prop_assert!(res.is_err());
        }

        let log = gate.log();
        prop_assert_eq!(log.verify_chain(), Ok(()));

        // Counts map includes every known class and sums exactly to log.len().
        let counts = log.counts();
        for class in REASON_CLASSES {
            prop_assert!(counts.contains_key(class));
        }
        let total: u64 = counts.values().sum();
        prop_assert_eq!(total, log.len() as u64);

        // Tampering with sequence number or prev link breaks verify_chain deterministically.
        let mut bad_seq = log.events().to_vec();
        bad_seq[0].sequence = 999;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        let mut bad_link = log.events().to_vec();
        bad_link[0].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
    }

    #[test]
    fn b07_version_header_encode_canonicalizes_parents_and_rejects_corruption(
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
        let decoded = VersionHeader::decode(&encoded).expect("decode canonical VersionHeader");

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents.clone(), expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);

        // Re-encoding the decoded canonical header is byte-identical.
        prop_assert_eq!(decoded.encode(), encoded.clone());

        // Corrupting domain prefix fails closed.
        let mut bad = encoded;
        bad[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&bad), None);
    }

    #[test]
    fn b09_inventory_divergence_is_antisymmetric_and_exact(
        local_entries in proptest::collection::vec(
            (0u8..6u8, proptest::collection::btree_set(0u8..12u8, 1..6)),
            0..6,
        ),
        remote_entries in proptest::collection::vec(
            (0u8..6u8, proptest::collection::btree_set(0u8..12u8, 1..6)),
            0..6,
        ),
    ) {
        let build_map = |entries: Vec<(u8, BTreeSet<u8>)>| {
            let mut map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
            for (obj, vers) in entries {
                let oid = [obj; 32];
                let set = map.entry(oid).or_default();
                for v in vers {
                    set.insert([v; 32]);
                }
            }
            map
        };
        let local_map = build_map(local_entries);
        let remote_map = build_map(remote_entries);

        let local = Inventory::from_object_versions(local_map.clone());
        let remote = Inventory::from_object_versions(remote_map.clone());

        // Identical inventory has zero divergence.
        prop_assert!(divergence(&local, &local).is_empty());

        // Summary digests match object_digest directly.
        let local_sum = local.summary();
        let remote_sum = remote.summary();
        for (oid, vers) in &local_map {
            prop_assert_eq!(local_sum.get(oid).copied(), Some(object_digest(oid, vers)));
        }

        // diverged_objects is symmetric.
        let d_lr = diverged_objects(&local_sum, &remote_sum);
        let d_rl = diverged_objects(&remote_sum, &local_sum);
        prop_assert_eq!(d_lr.clone(), d_rl);

        // divergence(local, remote) and divergence(remote, local) swap missing_local / missing_remote.
        let div_lr = divergence(&local, &remote);
        let div_rl = divergence(&remote, &local);
        prop_assert_eq!(div_lr.len(), d_lr.len());
        prop_assert_eq!(div_lr.len(), div_rl.len());
        for (a, b) in div_lr.iter().zip(div_rl.iter()) {
            prop_assert_eq!(a.object_id, b.object_id);
            prop_assert_eq!(&a.missing_local, &b.missing_remote);
            prop_assert_eq!(&a.missing_remote, &b.missing_local);
        }
    }
}
