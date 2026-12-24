//! Property-based tests for `b06_rejection_events`, `b07_conflict_report`, and
//! `b09_anti_entropy` cross-module federation invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, Visibility,
    policy_digest as b06_policy_digest, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::{
    RetentionPolicy, VersionHeader, conflict_key, policy_digest as b07_policy_digest,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn arb_id32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_signer() -> impl Strategy<Value = SignerAuthorization> {
    (
        "[a-z]{3,10}",
        arb_id32(),
        prop::collection::btree_set("[a-z]{2,8}", 0..4),
    )
        .prop_map(|(identity, verifying_key, scopes)| SignerAuthorization {
            identity,
            verifying_key,
            scopes,
        })
}

fn arb_freshness() -> impl Strategy<Value = FreshnessWindow> {
    (0_u64..10_000_u64, 0_u64..10_000_u64).prop_map(|(max_age, max_future_skew)| FreshnessWindow {
        max_age,
        max_future_skew,
    })
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    (0_usize..IngressPath::ALL.len()).prop_map(|idx| IngressPath::ALL[idx])
}

proptest! {
    #[test]
    fn b06_policy_digest_is_signer_order_invariant(
        signers in prop::collection::vec(arb_signer(), 0..6),
        freshness in arb_freshness(),
    ) {
        let mut reversed = signers.clone();
        reversed.reverse();
        prop_assert_eq!(
            b06_policy_digest(&signers, freshness),
            b06_policy_digest(&reversed, freshness)
        );
        let shifted = FreshnessWindow {
            max_age: freshness.max_age.saturating_add(1),
            max_future_skew: freshness.max_future_skew,
        };
        prop_assert_ne!(
            b06_policy_digest(&signers, freshness),
            b06_policy_digest(&signers, shifted)
        );
    }

    #[test]
    fn b06_observed_gate_chains_unsigned_refusals_and_detects_tamper(
        signers in prop::collection::vec(arb_signer(), 0..3),
        freshness in arb_freshness(),
        paths in prop::collection::vec(arb_ingress_path(), 1..5),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..32), 1..5),
        event_ids in prop::collection::vec(arb_id32(), 1..5),
        now in 0_u64..100_000_u64,
    ) {
        let mut gate = ObservedGate::new(signers, freshness);
        prop_assert!(!gate.export_enabled());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        let count = paths.len().min(payloads.len()).min(event_ids.len());
        for idx in 0..count {
            let payload = payloads[idx].clone();
            let env = Envelope {
                signer: "alice".to_owned(),
                verifying_key: [1_u8; 32],
                signature: None,
                scope: "world/main".to_owned(),
                payload_digest: payload_digest(&payload),
                payload,
                event_id: event_ids[idx],
                issued_at: now,
            };
            let res = gate.admit(paths[idx], &env, now);
            prop_assert_eq!(res, Err(RejectReason::Unsigned));
        }

        prop_assert_eq!(gate.log().len(), count);
        prop_assert_eq!(gate.log().verify_chain(), Ok(()));

        let counts = gate.log().counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        prop_assert_eq!(counts.get("unsigned").copied(), Some(count as u64));

        for (seq, ev) in gate.log().events().iter().enumerate() {
            prop_assert_eq!(ev.sequence, seq as u64);
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, gate.policy_digest());
        }

        let mut bad_seq = gate.log().events().to_vec();
        bad_seq[0].sequence = bad_seq[0].sequence.wrapping_add(1);
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

        let mut bad_link = gate.log().events().to_vec();
        bad_link[0].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
    }

    #[test]
    fn b07_version_header_encode_decode_canonicalizes_parents(
        object_id in arb_id32(),
        resolves in prop::option::of(arb_id32()),
        parents in prop::collection::vec(arb_id32(), 0..6),
        body in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let expected = VersionHeader {
            object_id,
            resolves,
            parents: expected_parents,
            body,
        };
        prop_assert_eq!(decoded, Some(expected));

        let mut bad_domain = encoded.clone();
        bad_domain[0] ^= 0x01;
        prop_assert_eq!(VersionHeader::decode(&bad_domain), None);

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() / 2];
            if truncated.len() < 55 {
                prop_assert_eq!(VersionHeader::decode(truncated), None);
            }
        }
    }

    #[test]
    fn b07_conflict_key_and_policy_digest_are_order_invariant(
        versions in prop::collection::vec(arb_id32(), 0..8),
        signers in prop::collection::vec(arb_signer(), 0..5),
        freshness in arb_freshness(),
        retain_for in 0_u64..100_000_u64,
    ) {
        let mut reversed_versions = versions.clone();
        reversed_versions.reverse();
        let mut duplicated = versions.clone();
        duplicated.extend_from_slice(&versions);

        let k1 = conflict_key(&versions);
        prop_assert_eq!(k1, conflict_key(&reversed_versions));
        prop_assert_eq!(k1, conflict_key(&duplicated));

        let retention = RetentionPolicy { retain_for };
        let mut reversed_signers = signers.clone();
        reversed_signers.reverse();
        prop_assert_eq!(
            b07_policy_digest(&signers, freshness, retention),
            b07_policy_digest(&reversed_signers, freshness, retention)
        );
        let next_retention = RetentionPolicy {
            retain_for: retain_for.saturating_add(1),
        };
        prop_assert_ne!(
            b07_policy_digest(&signers, freshness, retention),
            b07_policy_digest(&signers, freshness, next_retention)
        );
    }

    #[test]
    fn b09_inventory_divergence_is_antisymmetric_and_matches_summary(
        local_map in prop::collection::btree_map(
            arb_id32(),
            prop::collection::btree_set(arb_id32(), 0..4),
            0..5,
        ),
        remote_map in prop::collection::btree_map(
            arb_id32(),
            prop::collection::btree_set(arb_id32(), 0..4),
            0..5,
        ),
    ) {
        let local = Inventory::from_object_versions(local_map.clone());
        let remote = Inventory::from_object_versions(remote_map.clone());

        for (obj, vers) in &local_map {
            prop_assert_eq!(local.summary().get(obj).copied(), Some(object_digest(obj, vers)));
        }

        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        let fwd = divergence(&local, &remote);
        let bwd = divergence(&remote, &local);
        let expected_objs = diverged_objects(&local.summary(), &remote.summary());

        let fwd_objs: Vec<[u8; 32]> = fwd.iter().map(|d| d.object_id).collect();
        let bwd_objs: Vec<[u8; 32]> = bwd.iter().map(|d| d.object_id).collect();
        prop_assert_eq!(&fwd_objs, &expected_objs);
        prop_assert_eq!(&bwd_objs, &expected_objs);

        let bwd_by_obj: BTreeMap<[u8; 32], (&[[u8; 32]], &[[u8; 32]])> = bwd
            .iter()
            .map(|d| (d.object_id, (d.missing_local.as_slice(), d.missing_remote.as_slice())))
            .collect();
        for item in &fwd {
            let mirror = bwd_by_obj.get(&item.object_id).copied();
            prop_assert_eq!(
                mirror,
                Some((item.missing_remote.as_slice(), item.missing_local.as_slice()))
            );
        }
    }
}
