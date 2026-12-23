//! Cross-module property-based invariants across federation slices
//! `b06_rejection_events`, `b07_conflict_report`, and `b09_anti_entropy` (Run 14).
//!
//! Verifies:
//! 1. `b06_rejection_events::ObservedGate` records every B32 refusal into a
//!    tamper-evident hash chain (`verify_chain`), advances `head()` from
//!    `GENESIS`, and tallies `counts()` by `reason_class`; mutating any
//!    recorded event breaks `verify_chain`.
//! 2. `b07_conflict_report::VersionHeader` encode/decode canonicalizes
//!    (sorts and deduplicates) parents, rejects wrong domains, and
//!    `conflict_key` is permutation-invariant over version lists.
//! 3. `b09_anti_entropy::{Inventory, diverged_objects, divergence}` computes
//!    exact per-object missing/extra version sets and reports zero divergence
//!    for equal inventories.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, ObservedGate, reason_class, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::{
    VersionHeader, conflict_key,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_b06_observed_gate_rejection_chain_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        issued_at in 1_000u64..100_000,
        path_idx in 0usize..5,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        let path = IngressPath::ALL[path_idx];

        let auth = SignerAuthorization {
            identity: "peer-a".to_owned(),
            verifying_key: vk,
            scopes: BTreeSet::from(["scope/a".to_owned()]),
        };
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(vec![auth], freshness);
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());

        let env = sign_envelope(&key, "peer-a", "scope/a", &payload, event_id, issued_at);

        // 1. Unsigned refusal appends event 0.
        let mut unsigned = env.clone();
        unsigned.signature = None;
        let err1 = gate.admit(path, &unsigned, issued_at + 10).unwrap_err();

        // 2. Wrong-scope refusal appends event 1.
        let wrong_scope = sign_envelope(&key, "peer-a", "scope/other", &payload, event_id, issued_at);
        let err2 = gate.admit(path, &wrong_scope, issued_at + 11).unwrap_err();

        prop_assert_eq!(gate.log().events().len(), 2);
        prop_assert_ne!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());

        let counts = gate.log().counts();
        prop_assert_eq!(counts.get(reason_class(&err1)).copied().unwrap_or(0), 1);
        prop_assert_eq!(counts.get(reason_class(&err2)).copied().unwrap_or(0), 1);

        // Tampering any event breaks verify_chain.
        let mut tampered = gate.log().events().to_vec();
        tampered[0].observed_at = tampered[0].observed_at.wrapping_add(1);
        prop_assert!(verify_chain(&tampered).is_err());
    }

    #[test]
    fn prop_b07_version_header_roundtrip_and_conflict_key_order_invariance(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).unwrap();

        let expected_parents: Vec<[u8; 32]> = parents
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body, body);

        // Corrupt domain fails decode.
        let mut bad = encoded;
        bad[0] ^= 0xff;
        prop_assert!(VersionHeader::decode(&bad).is_none());

        // conflict_key is invariant under reversing the version list.
        let mut reversed = parents.clone();
        reversed.reverse();
        prop_assert_eq!(conflict_key(&parents), conflict_key(&reversed));
    }

    #[test]
    fn prop_b09_inventory_divergence_exact_symmetric_diff(
        obj_a in any::<[u8; 32]>(),
        local_ids in prop::collection::btree_set(any::<[u8; 32]>(), 0..8),
        remote_ids in prop::collection::btree_set(any::<[u8; 32]>(), 0..8),
    ) {
        let mut local_map = BTreeMap::new();
        if !local_ids.is_empty() {
            local_map.insert(obj_a, local_ids.clone());
        }
        let mut remote_map = BTreeMap::new();
        if !remote_ids.is_empty() {
            remote_map.insert(obj_a, remote_ids.clone());
        }

        let local_inv = Inventory::from_object_versions(local_map);
        let remote_inv = Inventory::from_object_versions(remote_map);

        // Equal inventories have zero divergence.
        prop_assert!(divergence(&local_inv, &local_inv).is_empty());
        prop_assert!(diverged_objects(&local_inv.summary(), &local_inv.summary()).is_empty());

        let divs = divergence(&local_inv, &remote_inv);
        if local_ids == remote_ids {
            prop_assert!(divs.is_empty());
        } else {
            prop_assert_eq!(divs.len(), 1);
            let d = &divs[0];
            prop_assert_eq!(d.object_id, obj_a);
            let expect_missing_remote: Vec<[u8; 32]> =
                local_ids.difference(&remote_ids).copied().collect();
            let expect_missing_local: Vec<[u8; 32]> =
                remote_ids.difference(&local_ids).copied().collect();
            prop_assert_eq!(&d.missing_remote, &expect_missing_remote);
            prop_assert_eq!(&d.missing_local, &expect_missing_local);
        }
    }
}
