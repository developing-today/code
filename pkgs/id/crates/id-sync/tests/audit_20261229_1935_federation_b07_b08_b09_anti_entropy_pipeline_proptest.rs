//! Cross-module property-based tests for the `id-sync` federation B07/B08/B09
//! CRDT anti-entropy reconciliation pipeline (`b07_conflict_report` +
//! `b08_sync_scope` + `b09_anti_entropy` + `b32_ingest_gate`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, RetentionPolicy, VersionHeader,
};
use id_sync::federation::slices::b08_sync_scope::SyncScopeConfig;
use id_sync::federation::slices::b09_anti_entropy::{Replica, divergence, reconcile};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(83));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(31).wrapping_add(5);
    SigningKey::from_bytes(&bytes)
}

fn signed_version_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    object_id: [u8; 32],
    parents: Vec<[u8; 32]>,
    body: Vec<u8>,
    event_id: [u8; 32],
    issued_at: u64,
) -> Envelope {
    let header = VersionHeader {
        object_id,
        resolves: None,
        parents,
        body,
    };
    let payload = header.encode();
    let digest = payload_digest(&payload);
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload,
        payload_digest: digest,
        event_id,
        issued_at,
    };
    env.signature = Some(key.sign(&env.preimage()).to_bytes());
    env
}

fn make_replica(name: &str, key_a: &SigningKey, key_b: &SigningKey) -> Replica {
    let mut scopes = BTreeSet::new();
    scopes.insert("shared-scope".to_owned());
    scopes.insert("private-scope".to_owned());

    let signers = vec![
        SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key_a.verifying_key().to_bytes(),
            scopes: scopes.clone(),
        },
        SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: key_b.verifying_key().to_bytes(),
            scopes,
        },
    ];
    let store = ConflictStore::new(
        signers,
        FreshnessWindow {
            max_age: 300,
            max_future_skew: 10,
        },
        RetentionPolicy { retain_for: 600 },
    );
    Replica::new(name, "domain-1", store)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_reconcile_converges_shared_scope_and_withholds_out_of_scope(
        alice_seed in 1u8..=40u8,
        bob_seed in 41u8..=80u8,
        obj_shared in any::<[u8; 32]>(),
        obj_private in any::<[u8; 32]>(),
        ev_a_tail in any::<[u8; 31]>(),
        ev_b_tail in any::<[u8; 31]>(),
        ev_priv_tail in any::<[u8; 31]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..=64),
        body_b in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(obj_shared != obj_private);
        let key_a = key_from_seed(alice_seed);
        let key_b = key_from_seed(bob_seed);

        let mut id_a = [1u8; 32];
        id_a[1..].copy_from_slice(&ev_a_tail);
        let mut id_b = [2u8; 32];
        id_b[1..].copy_from_slice(&ev_b_tail);
        let mut id_priv = [3u8; 32];
        id_priv[1..].copy_from_slice(&ev_priv_tail);

        let now = 1_000u64;
        let mut rep_a = make_replica("replica-a", &key_a, &key_b);
        let mut rep_b = make_replica("replica-b", &key_a, &key_b);

        // Replica A produces one shared-scope version and one private-scope version.
        let env_a = signed_version_envelope(
            &key_a,
            "alice",
            "shared-scope",
            obj_shared,
            Vec::new(),
            body_a,
            id_a,
            now,
        );
        let env_priv = signed_version_envelope(
            &key_a,
            "alice",
            "private-scope",
            obj_private,
            Vec::new(),
            b"secret".to_vec(),
            id_priv,
            now,
        );
        rep_a.produce(&env_a, now).expect("produce a");
        rep_a.produce(&env_priv, now).expect("produce priv");

        // Replica B produces a concurrent shared-scope version on the same object.
        let env_b = signed_version_envelope(
            &key_b,
            "bob",
            "shared-scope",
            obj_shared,
            Vec::new(),
            body_b,
            id_b,
            now,
        );
        rep_b.produce(&env_b, now).expect("produce b");

        // Before reconciliation, inventories diverge on both objects.
        let div_before = divergence(&rep_a.inventory(), &rep_b.inventory());
        prop_assert_eq!(div_before.len(), 2);

        let scope_cfg = SyncScopeConfig {
            scope: "shared-scope".to_owned(),
            trust_domain: "domain-1".to_owned(),
            capacity: 64,
            retention: Some(300),
        };

        // First reconciliation exchanges the shared-scope versions and withholds private-scope.
        let ex1 = reconcile(&mut rep_a, &mut rep_b, &scope_cfg, now + 5);
        prop_assert!(!ex1.is_quiet());
        prop_assert_eq!(ex1.total_sent(), 2);
        prop_assert_eq!(ex1.total_withheld(), 1);
        prop_assert_eq!(ex1.forward.accepted_count(), 1);
        prop_assert_eq!(ex1.backward.accepted_count(), 1);

        // Both replicas now hold both shared-scope versions (and record the concurrent conflict).
        prop_assert!(rep_a.inventory().contains(&id_b));
        prop_assert!(rep_b.inventory().contains(&id_a));
        prop_assert!(!rep_b.inventory().contains(&id_priv));
        prop_assert!(rep_a.store().is_diverged(&obj_shared));
        prop_assert!(rep_b.store().is_diverged(&obj_shared));

        // Second reconciliation is completely quiet (0 sent; private-scope remains withheld).
        let ex2 = reconcile(&mut rep_a, &mut rep_b, &scope_cfg, now + 10);
        prop_assert!(ex2.is_quiet());
        prop_assert_eq!(ex2.total_sent(), 0);
        prop_assert_eq!(ex2.total_withheld(), 1);
    }
}
