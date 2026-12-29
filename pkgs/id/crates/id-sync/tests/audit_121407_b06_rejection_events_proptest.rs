//! Property-based tests for `b06_rejection_events` hash-chained rejection log,
//! tamper detection, policy digest order-independence, and snapshot invariants (`Refs #10247`).

use std::collections::BTreeSet;

use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, ObservedGate, REASON_CLASSES, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn make_unsigned_envelope(
    signer: String,
    verifying_key: [u8; 32],
    scope: String,
    payload: Vec<u8>,
    event_id: [u8; 32],
    issued_at: u64,
) -> Envelope {
    let digest = payload_digest(&payload);
    Envelope {
        signer,
        verifying_key,
        signature: None,
        scope,
        payload,
        payload_digest: digest,
        event_id,
        issued_at,
    }
}

proptest! {
    #[test]
    fn prop_observed_gate_chains_rejections_and_tracks_snapshots(
        items in prop::collection::vec(
            (
                arb_path(),
                "[a-z0-9_-]{1,12}",
                any::<[u8; 32]>(),
                "[a-z0-9_/-]{1,12}",
                prop::collection::vec(any::<u8>(), 0..=32),
                any::<[u8; 32]>(),
                0u64..=10_000u64,
            ),
            1..=8
        ),
        now in 0u64..=10_000u64,
    ) {
        let freshness = FreshnessWindow {
            max_age: 300,
            max_future_skew: 60,
        };
        let mut gate = ObservedGate::new(Vec::new(), freshness);
        prop_assert!(!gate.export_enabled());
        prop_assert!(gate.log().is_empty());
        prop_assert_eq!(gate.log().head(), GENESIS);

        for (idx, (path, signer, vk, scope, payload, event_id, issued_at)) in items.iter().enumerate() {
            let env = make_unsigned_envelope(
                signer.clone(),
                *vk,
                scope.clone(),
                payload.clone(),
                *event_id,
                *issued_at,
            );
            let res = gate.admit(*path, &env, now);
            prop_assert_eq!(res, Err(RejectReason::Unsigned));
            prop_assert_eq!(gate.log().len(), idx + 1);
        }

        prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        let events = gate.log().events();
        if let Some(last) = events.last() {
            prop_assert_eq!(gate.log().head(), last.digest());
        }

        for ev in events {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert!(!ev.signed);
            prop_assert!(REASON_CLASSES.contains(&ev.class()));
        }

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, items.len());
        let path_sum: u64 = gate.log().counts_by_path().values().copied().sum();
        let scope_sum: u64 = gate.log().counts_by_scope().values().copied().sum();
        prop_assert_eq!(usize::try_from(path_sum), Ok(items.len()));
        prop_assert_eq!(usize::try_from(scope_sum), Ok(items.len()));
        prop_assert_eq!(gate.log().events_since(0).len(), items.len());
        prop_assert_eq!(gate.log().events_since(items.len() as u64).len(), 0);
    }

    #[test]
    fn prop_verify_chain_detects_sequence_and_link_tampering(
        keys in prop::collection::vec(any::<[u8; 32]>(), 2..=6),
        now in 0u64..=10_000u64,
    ) {
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = ObservedGate::new(Vec::new(), freshness);
        for (i, vk) in keys.iter().enumerate() {
            let mut eid = [0u8; 32];
            eid[0] = u8::try_from(i).unwrap_or(0);
            let env = make_unsigned_envelope(
                format!("signer-{i}"),
                *vk,
                "scope".to_owned(),
                vec![eid[0]],
                eid,
                now,
            );
            let _ = gate.admit(IngressPath::Remote, &env, now);
        }

        let base = gate.log().events().to_vec();
        prop_assert_eq!(verify_chain(&base), Ok(()));

        // Corrupt sequence on element 1 -> ChainError::Sequence(1).
        let mut bad_seq = base.clone();
        bad_seq[1].sequence = 99;
        prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(1)));

        // Corrupt claimed_signer on element 0 -> breaks link at element 1.
        let mut bad_link = base;
        bad_link[0].claimed_signer.push_str("-tampered");
        prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(1)));
    }

    #[test]
    fn prop_policy_digest_is_order_independent_for_signers(
        raw_signers in prop::collection::vec(
            ("[a-z0-9_-]{1,12}", any::<[u8; 32]>(), "[a-z0-9_-]{1,8}"),
            0..=6
        ),
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
    ) {
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut forward: Vec<SignerAuthorization> = raw_signers
            .into_iter()
            .map(|(identity, verifying_key, scope)| SignerAuthorization {
                identity,
                verifying_key,
                scopes: BTreeSet::from([scope]),
            })
            .collect();
        let d_fwd = policy_digest(&forward, freshness);
        forward.reverse();
        let d_rev = policy_digest(&forward, freshness);
        prop_assert_eq!(d_fwd, d_rev);
    }
}
