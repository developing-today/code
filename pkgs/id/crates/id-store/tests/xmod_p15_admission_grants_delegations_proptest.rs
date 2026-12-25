//! Phase 15 cross-module property-based tests for `admission`, `grant_authority`,
//! `grant_store`, and `device_delegations` (`Refs #4405`).
//!
//! Validates:
//! - [`AdmissionPipeline`] commit-once, replay-idempotency, and cross-tenant refusal invariants.
//! - [`DeviceSet`] delegation folding (account-only signing, self-as-device rejection, add/revoke
//!   state transitions, exact `device_count`, and `remove_account` cleanup).
//! - [`GrantStore`] in-memory and redb reopen persistence round-trips paired with [`identity_key`]
//!   hex determinism.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_grants::GrantSet;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, PipelineOutcome,
    Reauthorizer,
};
use id_store::device_delegations::{DelegationOutcome, DeviceDelegation, DeviceSet};
use id_store::grant_authority::identity_key;
use id_store::grant_store::GrantStore;
use proptest::prelude::*;
use tempfile::tempdir;

const DOMAIN: &str = "id/p15/admission-audit";

struct AlwaysAllow;

impl Reauthorizer for AlwaysAllow {
    fn policy_epoch(&self) -> u64 {
        1
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn signed_envelope(
    signer: &str,
    tenant: &str,
    key: &SigningKey,
    payload: &[u8],
) -> Envelope {
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(HashProfile::RawBlake3_256, payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    Envelope::sign(body, payload.to_vec(), key).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `AdmissionPipeline::run` must commit a valid signed envelope exactly once,
    /// treat subsequent replays of the same `OperationId` as `Replayed` without
    /// re-executing the commit closure, and refuse a mismatched tenant context.
    #[test]
    fn admission_pipeline_commit_replay_and_wrong_tenant_refusal(
        seed in any::<[u8; 32]>(),
        op_suffix in "[a-z0-9]{4,16}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let mut dir = StaticSignerDirectory::new();
        dir.register("alice", signing_key.verifying_key().to_bytes());
        let gate = AdmissionGate::new(
            GatePolicy::admitting([DOMAIN.to_owned()]),
            dir,
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(AlwaysAllow),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );

        let op_id = OperationId::new(format!("op-p15-{op_suffix}")).unwrap();
        let env = signed_envelope("alice", "tenant-a", &signing_key, &payload);
        let good_ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
        let bad_ctx = AdmissionContext::new("alice", "tenant-b", "admission:write").unwrap();

        // Cross-tenant context mismatch must be rejected before commit runs.
        let bad_commits = Arc::new(AtomicUsize::new(0));
        let bad_counter = Arc::clone(&bad_commits);
        let err = pipeline.run(op_id.clone(), &env, &bad_ctx, move |_input| {
            bad_counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        prop_assert!(err.is_err());
        prop_assert_eq!(bad_commits.load(Ordering::SeqCst), 0);

        // First valid run commits exactly once.
        let commits = Arc::new(AtomicUsize::new(0));
        let c1 = Arc::clone(&commits);
        let first = pipeline
            .run(op_id.clone(), &env, &good_ctx, move |_input| {
                c1.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap();
        { let __pa = matches!(first, PipelineOutcome::Committed { .. }); prop_assert!(__pa); };
        prop_assert_eq!(commits.load(Ordering::SeqCst), 1);

        // Replaying the same OperationId must not re-run the commit step.
        let c2 = Arc::clone(&commits);
        let replay = pipeline
            .run(op_id, &env, &good_ctx, move |_input| {
                c2.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap();
        { let __pa = matches!(replay, PipelineOutcome::AlreadyCommitted { .. }); prop_assert!(__pa); };
        prop_assert_eq!(commits.load(Ordering::SeqCst), 1);
    }

    /// `DeviceSet::apply` must reject foreign signers and self-as-device delegations,
    /// track exact authorized membership across arbitrary add/revoke sequences,
    /// and revoke all devices on `remove_account`.
    #[test]
    fn device_set_delegation_add_revoke_and_foreign_signer_invariants(
        ops in prop::collection::vec((0u8..6u8, any::<bool>(), any::<bool>()), 1..=24),
    ) {
        let account = "acct-p15";
        let mut set = DeviceSet::new(account);
        let mut expected = BTreeSet::new();

        let self_del = DeviceDelegation::add("ev-self", account, account, account);
        prop_assert_eq!(set.apply(&self_del), DelegationOutcome::RejectedSelfAsDevice);

        for (idx, (dev_idx, is_add, account_signed)) in ops.into_iter().enumerate() {
            let device = format!("dev-{dev_idx}");
            let signer = if account_signed { account } else { "mallory" };
            let ev_id = format!("ev-{idx}");
            let del = if is_add {
                DeviceDelegation::add(ev_id, account, &device, signer)
            } else {
                DeviceDelegation::revoke(ev_id, account, &device, signer)
            };
            prop_assert_eq!(del.is_account_signed(), account_signed);

            let outcome = set.apply(&del);
            if !account_signed {
                prop_assert_eq!(outcome, DelegationOutcome::RejectedForeignSigner);
            } else if is_add {
                if expected.insert(device.clone()) {
                    prop_assert_eq!(outcome, DelegationOutcome::Added);
                } else {
                    prop_assert_eq!(outcome, DelegationOutcome::AlreadyAuthorised);
                }
            } else if expected.remove(&device) {
                prop_assert_eq!(outcome, DelegationOutcome::Revoked);
            } else {
                prop_assert_eq!(outcome, DelegationOutcome::NotAuthorised);
            }

            prop_assert_eq!(set.device_count(), expected.len());
            for d in 0u8..6u8 {
                let candidate = format!("dev-{d}");
                prop_assert_eq!(set.is_authorised(&candidate), expected.contains(&candidate));
            }
        }

        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
    }

    /// `GrantStore` must round-trip owner `GrantSet`s both in-memory and across redb
    /// reopen while `identity_key` produces deterministic 64-char lowercase hex.
    #[test]
    fn grant_store_in_memory_and_redb_reopen_roundtrip_with_identity_key(
        owner_a in any::<[u8; 32]>(),
        owner_b in any::<[u8; 32]>(),
    ) {
        let key_a = identity_key(owner_a);
        let key_b = identity_key(owner_b);
        prop_assert_eq!(key_a.len(), 64);
        prop_assert_eq!(key_a == key_b, owner_a == owner_b);

        let mem = GrantStore::in_memory().unwrap();
        mem.save(owner_a, &GrantSet::default()).unwrap();
        prop_assert_eq!(mem.load(owner_a).unwrap(), GrantSet::default());

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("p15-grants.redb");
        {
            let store = GrantStore::open(&db_path).unwrap();
            store.save(owner_a, &GrantSet::default()).unwrap();
            store.save(owner_b, &GrantSet::default()).unwrap();
        }
        let reopened = GrantStore::open(&db_path).unwrap();
        prop_assert_eq!(reopened.load(owner_a).unwrap(), GrantSet::default());
        prop_assert_eq!(reopened.load(owner_b).unwrap(), GrantSet::default());
        let owners = reopened.owners().unwrap();
        prop_assert!(owners.contains(&key_a));
        prop_assert!(owners.contains(&key_b));
    }
}
