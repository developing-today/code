//! Cross-module property-based tests for federation slices B05 (signer
//! binding), B06 (rejection events), B08 (sync scope), and B09
//! (anti-entropy) (`Refs #10208`, `Refs #10247`, `Refs #10209`,
//! `Refs #10262`, `Refs #9106`, `Refs #4406`, `Refs #20785`).
//!
//! Every slice module is included by path matching the existing
//! `tests/federation_b05.rs`, `tests/federation_b06.rs`, and
//! `tests/federation_b09.rs` harness convention.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/record_join.rs"]
#[allow(dead_code)]
mod record_join;

#[path = "../src/federation/slices/b31_peer_classes.rs"]
#[allow(dead_code)]
mod b31_peer_classes;

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b06_rejection_events.rs"]
#[allow(dead_code)]
mod b06_rejection_events;

#[path = "../src/federation/slices/b08_sync_scope.rs"]
#[allow(dead_code)]
mod b08_sync_scope;

#[path = "../src/federation/slices/b07_conflict_report.rs"]
#[allow(dead_code)]
mod b07_conflict_report;

#[path = "../src/federation/slices/b09_anti_entropy.rs"]
#[allow(dead_code)]
mod b09_anti_entropy;

use std::collections::BTreeSet;

use b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, legacy_preimage_v1, verify_bound_signature,
};
use b06_rejection_events::{ObservedGate, REASON_CLASSES, policy_digest, verify_chain};
use b07_conflict_report::{ConflictStore, ObjectId, RetentionPolicy, VersionHeader};
use b08_sync_scope::{DivergenceKind, Exclusion, ScopedRecord, SyncScopeConfig, plan_exchange};
use b09_anti_entropy::{Replica, reconcile};
use b31_peer_classes::{GateEvidence, Operation, PeerClass, PeerPolicy};
use b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

const SHARED_SCOPE: &str = "sync";
const PRIVATE_SCOPE: &str = "private";
const DOMAIN: &str = "fleet";
const FRESHNESS: FreshnessWindow = FreshnessWindow {
    max_age: 600,
    max_future_skew: 30,
};
const RETENTION: RetentionPolicy = RetentionPolicy { retain_for: 3_600 };

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn auth_for(identity: &str, seed: u8, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key_from_seed(seed).verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b05_bind_idempotent_conflict_and_retirement_invariants(
        seed_a in 1u8..=200u8,
        payload in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let sk = key_from_seed(seed_a);
        let vk = sk.verifying_key().to_bytes();
        let sig = sk.sign(&payload).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("alice", vk).is_ok());
        // Re-binding identical pair is idempotent.
        prop_assert!(reg.bind("alice", vk).is_ok());
        prop_assert_eq!(reg.bindings().len(), 1);
        prop_assert!(reg.is_bound("alice", &vk));

        // Binding the same verifying key to another identity must fail closed.
        let conflict = reg.bind("bob", vk);
        prop_assert!(matches!(conflict, Err(BindingError::IdentityMismatch { .. })), "expected IdentityMismatch");

        // Bound verification succeeds for alice and refuses bob even with a valid Ed25519 sig.
        let verified = verify_bound_signature(&reg, "alice", &vk, &payload, &sig);
        prop_assert!(verified.is_ok());
        let mismatched = verify_bound_signature(&reg, "bob", &vk, &payload, &sig);
        prop_assert!(matches!(mismatched, Err(BindingError::IdentityMismatch { .. })), "expected IdentityMismatch");

        // Retiring alice removes the binding and causes UnboundKey on subsequent verification.
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert!(!reg.is_bound("alice", &vk));
        let after_retire = verify_bound_signature(&reg, "alice", &vk, &payload, &sig);
        prop_assert!(matches!(after_retire, Err(BindingError::UnboundKey { .. })), "expected UnboundKey");
    }

    #[test]
    fn b05_legacy_preimage_v1_matches_production_artifact_signed_bytes(
        seq in 1u64..10_000u64,
        text in "[a-zA-Z0-9 _-]{0,40}",
        after_count in 0usize..=3usize,
    ) {
        let author = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
        let body = serde_json::json!({ "text": text });
        let after: Vec<String> = (0..after_count)
            .map(|i| format!("{:064x}", i + 1))
            .collect();
        let legacy = LegacyBodyV1 {
            author,
            seq,
            prev: "",
            kind: "document",
            body: &body,
            after: &after,
        };
        let b05_bytes = legacy_preimage_v1(&legacy).unwrap();
        let prod_bytes =
            id_sync::artifact::signed_bytes(author, seq, "", "document", &body, &after).unwrap();
        prop_assert_eq!(b05_bytes, prod_bytes);
    }

    #[test]
    fn b06_observed_gate_rejection_chain_and_counts_invariants(
        cases in prop::collection::vec(0u8..5u8, 1..24),
        payload_seed in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let now = 10_000u64;
        let alice_sk = key_from_seed(7);
        let carol_sk = key_from_seed(11);
        let signers = vec![auth_for("alice", 7, &[SHARED_SCOPE])];
        let mut gate = ObservedGate::new(signers.clone(), FRESHNESS);
        prop_assert_eq!(gate.policy_digest(), policy_digest(&signers, FRESHNESS));

        let mut expected_rejects = 0usize;
        for (idx, kind) in cases.iter().enumerate() {
            let mut body = payload_seed.clone();
            body.push(idx as u8);
            let env = match kind {
                // 0: valid authorized envelope -> admitted
                0 => sign_envelope(&alice_sk, "alice", SHARED_SCOPE, &body, *blake3::hash(&body).as_bytes(), now),
                // 1: unknown signer -> refused
                1 => sign_envelope(&carol_sk, "carol", SHARED_SCOPE, &body, *blake3::hash(&body).as_bytes(), now),
                // 2: unauthorized scope -> refused
                2 => sign_envelope(&alice_sk, "alice", PRIVATE_SCOPE, &body, *blake3::hash(&body).as_bytes(), now),
                // 3: stale / expired envelope -> refused
                3 => sign_envelope(&alice_sk, "alice", SHARED_SCOPE, &body, *blake3::hash(&body).as_bytes(), now - 1_000),
                // 4: tampered payload after signing -> refused
                _ => {
                    let mut e = sign_envelope(&alice_sk, "alice", SHARED_SCOPE, &body, *blake3::hash(&body).as_bytes(), now);
                    e.payload.push(0xFF);
                    e
                }
            };
            let res = gate.admit(IngressPath::Remote, &env, now);
            if *kind == 0 {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(res.is_err());
                expected_rejects += 1;
            }
        }

        prop_assert_eq!(gate.log().len(), expected_rejects);
        prop_assert!(gate.log().verify_chain().is_ok());
        prop_assert!(verify_chain(gate.log().events()).is_ok());

        let counts = gate.log().counts();
        let total_counted: u64 = counts.values().sum();
        prop_assert_eq!(total_counted as usize, expected_rejects);
        for class in counts.keys() {
            prop_assert!(REASON_CLASSES.contains(class));
        }
    }

    #[test]
    fn b08_sync_scope_excludes_foreign_scope_and_tenant(
        shared_count in 0usize..=6usize,
        foreign_scope_count in 0usize..=4usize,
        foreign_tenant_count in 0usize..=4usize,
    ) {
        let now = 5_000u64;
        let cfg = SyncScopeConfig::new(SHARED_SCOPE, DOMAIN).with_capacity(64);
        let mut local = Vec::new();
        for i in 0..shared_count {
            local.push(ScopedRecord::live(
                format!("shared-{i}"),
                SHARED_SCOPE,
                DOMAIN,
                format!("dig-{i}"),
                now - 10,
            ));
        }
        for i in 0..foreign_scope_count {
            local.push(ScopedRecord::live(
                format!("fscope-{i}"),
                PRIVATE_SCOPE,
                DOMAIN,
                format!("dig-fs-{i}"),
                now - 10,
            ));
        }
        for i in 0..foreign_tenant_count {
            local.push(ScopedRecord::live(
                format!("ftenant-{i}"),
                SHARED_SCOPE,
                "other-tenant",
                format!("dig-ft-{i}"),
                now - 10,
            ));
        }

        // Production decide() denies crossing for a missing policy
        // (UnknownPeer, b31:300); an in-force FullyTrusted policy with
        // SendData configured is required for the shared records to cross.
        let mut ops = BTreeSet::new();
        ops.insert(Operation::SendData);
        ops.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: "remote".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops,
            relay_granted: false,
            scope: SHARED_SCOPE.to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let plan = plan_exchange(&cfg, &local, &[], Some(&policy), &GateEvidence::all_pass(), now);
        prop_assert_eq!(plan.push_content.len(), shared_count);
        for pushed in &plan.push_content {
            prop_assert!(pushed.starts_with("shared-"));
        }
        prop_assert!(plan.pull_content.is_empty());
        // Production plan_exchange also records a MissingRemote
        // divergence for every record it pushes (b08 plan tail), so the
        // divergence count includes the pushed shared records.
        prop_assert_eq!(
            plan.divergence.len(),
            foreign_scope_count + foreign_tenant_count + shared_count
        );
        for div in &plan.divergence {
            if div.record_id.starts_with("shared-") {
                // Pushed records diverge as MissingRemote, which production
                // does NOT classify as tolerated (b08 is_tolerated:443).
                prop_assert_eq!(div.kind, DivergenceKind::MissingRemote);
            } else {
                prop_assert!(div.kind.is_tolerated());
            }
        }

        // Once the shared records are also present on remote, no transfer remains and plan converges.
        let remote_shared: Vec<ScopedRecord> = local
            .iter()
            .filter(|r| r.record_id.starts_with("shared-"))
            .cloned()
            .collect();
        let after = plan_exchange(&cfg, &local, &remote_shared, Some(&policy), &GateEvidence::all_pass(), now);
        prop_assert!(!after.has_pending_transfer());
        prop_assert!(after.converged());
    }

    #[test]
    fn b09_anti_entropy_converges_shared_and_withholds_private(
        shared_writes_a in 1usize..=4usize,
        shared_writes_b in 1usize..=4usize,
        private_writes_a in 1usize..=3usize,
    ) {
        let now = 20_000u64;
        let alice = key_from_seed(7);
        let bob = key_from_seed(9);
        let signers = vec![
            auth_for("alice", 7, &[SHARED_SCOPE, PRIVATE_SCOPE]),
            auth_for("bob", 9, &[SHARED_SCOPE, PRIVATE_SCOPE]),
        ];
        let scope_cfg = SyncScopeConfig::new(SHARED_SCOPE, DOMAIN).with_capacity(128);

        let mut rep_a = Replica::new("a", DOMAIN, ConflictStore::new(signers.clone(), FRESHNESS, RETENTION));
        let mut rep_b = Replica::new("b", DOMAIN, ConflictStore::new(signers, FRESHNESS, RETENTION));

        let shared_obj: ObjectId = [1u8; 32];
        let private_obj: ObjectId = [2u8; 32];

        // Production Replica::produce(envelope, now) (b09:300) derives the
        // object from a VersionHeader encoded in the envelope payload
        // (b09 receive:322), and sign_envelope now takes
        // (key, signer, scope, payload, event_id, issued_at) (b32:260).
        for i in 0..shared_writes_a {
            let payload = VersionHeader { object_id: shared_obj, resolves: None, parents: Vec::new(), body: vec![1, i as u8] }.encode();
            let env = sign_envelope(&alice, "alice", SHARED_SCOPE, &payload, [i as u8; 32], now + i as u64);
            rep_a.produce(&env, now + i as u64).unwrap();
        }
        for i in 0..shared_writes_b {
            let payload = VersionHeader { object_id: shared_obj, resolves: None, parents: Vec::new(), body: vec![2, i as u8] }.encode();
            let env = sign_envelope(&bob, "bob", SHARED_SCOPE, &payload, [64 + i as u8; 32], now + i as u64);
            rep_b.produce(&env, now + i as u64).unwrap();
        }
        for i in 0..private_writes_a {
            let payload = VersionHeader { object_id: private_obj, resolves: None, parents: Vec::new(), body: vec![3, i as u8] }.encode();
            let env = sign_envelope(&alice, "alice", PRIVATE_SCOPE, &payload, [128 + i as u8; 32], now + i as u64);
            rep_a.produce(&env, now + i as u64).unwrap();
        }

        // Production reconcile takes (first, second, config, now) (b09:517).
        let ex = reconcile(&mut rep_a, &mut rep_b, &scope_cfg, now + 10);

        // Shared object converged symmetrically across both replicas.
        let inv_a = rep_a.inventory();
        let inv_b = rep_b.inventory();
        prop_assert_eq!(inv_a.versions(&shared_obj), inv_b.versions(&shared_obj));
        prop_assert_eq!(
            inv_a.versions(&shared_obj).map(BTreeSet::len).unwrap_or(0),
            shared_writes_a + shared_writes_b
        );

        // Private object never leaked to rep_b and was withheld with OutsideScope.
        prop_assert!(inv_b.versions(&private_obj).is_none());
        prop_assert_eq!(ex.forward.offer.withheld.len(), private_writes_a);
        for (_, reason) in &ex.forward.offer.withheld {
            prop_assert_eq!(*reason, Exclusion::OutsideScope);
        }
    }
}
