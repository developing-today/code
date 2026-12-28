//! Property-based tests for `id_sync::admission` (`SyncAdmission`,
//! `SyncAdmissionOutcome`, `BridgeBatchAdmission`, and B02 revocation
//! composition; Refs #10192, #17179, #17198, #4406).

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey as DalekSigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, Ingest};
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_store::chain::{ChainExt, Event, sign};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
    SyncAdmissionOutcome,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use p2panda_core::SigningKey as PandaSigningKey;
use proptest::prelude::*;

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn make_chain_event(author_seed: [u8; 32]) -> Result<(Event, [u8; 32]), TestCaseError> {
    let key = PandaSigningKey::from_bytes(&author_seed);
    let author_pub = *key.verifying_key().as_bytes();
    let ext = ChainExt {
        kind: String::from("message"),
        group: None,
        after: Vec::new(),
        tag: None,
        document: None,
        removes: None,
        note: None,
        link: None,
        checkpoint: None,
        rotation: None,
        chat: None,
        anchor: None,
        thread: None,
    };
    let event =
        sign(&key, 0, None, None, ext).map_err(|err| TestCaseError::fail(format!("{err}")))?;
    Ok((event, author_pub))
}

fn make_signed_carrier(
    peer_key: &DalekSigningKey,
    signer_id: &str,
    tenant: &str,
    domain: &str,
    payload: &[u8],
) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, payload)
        .map_err(|err| TestCaseError::fail(format!("{err}")))?;
    let payload_length =
        u64::try_from(payload.len()).map_err(|err| TestCaseError::fail(format!("{err}")))?;
    let body = Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: peer_key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Envelope::sign(body, payload.to_vec(), peer_key)
        .map_err(|err| TestCaseError::fail(format!("{err}")))
}

fn build_gate(signer_id: &str, peer_key: &DalekSigningKey) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register(signer_id, peer_key.verifying_key().to_bytes());
    AdmissionGate::new(
        GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
        directory,
        ScopeBindingAuthorizer,
    )
}

fn build_memory_admission(
    signer_id: &str,
    peer_key: &DalekSigningKey,
    revocations: Arc<Mutex<RevocationRegistry>>,
) -> SyncAdmission {
    let gate = build_gate(signer_id, peer_key);
    let pipeline = AdmissionPipeline::new(
        gate,
        Arc::new(AllowReauthorizer),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    SyncAdmission::new(pipeline, revocations)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// A valid relayed chain event signed by a registered peer commits once
    /// with `Ingest::Accepted`, and replaying the same operation resolves as
    /// `AlreadyCommitted` without re-ingesting.
    #[test]
    fn prop_sync_admission_commits_relayed_event_and_exact_replay_is_idempotent(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        signer_id in "peer-[a-z0-9]{1,10}",
        tenant in "tenant-[a-z0-9]{1,10}",
        op_suffix in "[a-z0-9]{1,12}",
        now_ms in 0_u64..10_000_000_u64,
    ) {
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let peer_key = DalekSigningKey::from_bytes(&peer_seed);
        let (event, _author_pub) = make_chain_event(author_seed)?;
        let envelope = make_signed_carrier(
            &peer_key,
            &signer_id,
            &tenant,
            SYNC_DOMAIN,
            &event.bytes,
        )?;
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_memory_admission(&signer_id, &peer_key, revocations);
        let ctx = AdmissionContext::new(&signer_id, &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let op_id = OperationId::new(format!("op-sync-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let first = admission
            .admit(&mut store, op_id.clone(), &envelope, &ctx, now_ms)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(first.is_committed());
        prop_assert!(!first.is_already_committed());
        prop_assert_eq!(first.pending_outbox_count(), 0);
        prop_assert!(matches!(
            first,
            SyncAdmissionOutcome::Committed {
                ingest: Ingest::Accepted { .. },
                ..
            }
        ), "expected Committed/Accepted on first admission");

        let replay = admission
            .admit(
                &mut store,
                op_id,
                &envelope,
                &ctx,
                now_ms.saturating_add(1),
            )
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(replay.is_already_committed());
        prop_assert!(!replay.is_committed());
        prop_assert_eq!(replay.pending_outbox_count(), 0);
    }

    /// `SyncAdmission::durable` persists operation-ledger commits across a
    /// fresh adapter reconstruction over the same directory, so replays after
    /// restart resolve as `AlreadyCommitted`.
    #[test]
    fn prop_sync_admission_durable_persists_commit_across_restart(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        signer_id in "peer-[a-z0-9]{1,10}",
        tenant in "tenant-[a-z0-9]{1,10}",
        op_suffix in "[a-z0-9]{1,12}",
        now_ms in 0_u64..10_000_000_u64,
    ) {
        let store_dir =
            tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let ledger_dir =
            tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(store_dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let peer_key = DalekSigningKey::from_bytes(&peer_seed);
        let (event, _author_pub) = make_chain_event(author_seed)?;
        let envelope = make_signed_carrier(
            &peer_key,
            &signer_id,
            &tenant,
            SYNC_DOMAIN,
            &event.bytes,
        )?;
        let ctx = AdmissionContext::new(&signer_id, &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let op_id = OperationId::new(format!("op-durable-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        {
            let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
            let admission = SyncAdmission::durable(
                ledger_dir.path(),
                build_gate(&signer_id, &peer_key),
                Arc::new(AllowReauthorizer),
                revocations,
            );
            let committed = admission
                .admit(&mut store, op_id.clone(), &envelope, &ctx, now_ms)
                .map_err(|err| TestCaseError::fail(format!("{err}")))?;
            prop_assert!(committed.is_committed());
        }

        let restarted = SyncAdmission::durable(
            ledger_dir.path(),
            build_gate(&signer_id, &peer_key),
            Arc::new(AllowReauthorizer),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        let replay = restarted
            .admit(
                &mut store,
                op_id,
                &envelope,
                &ctx,
                now_ms.saturating_add(5),
            )
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(replay.is_already_committed());
        prop_assert!(!replay.is_committed());
    }

    /// B02 key revocations for either the relayed author or the presenting
    /// peer allow admission strictly before `effective_from` and refuse at
    /// `effective_from` and beyond with a gate policy rejection.
    #[test]
    fn prop_sync_admission_enforces_b02_temporal_revocation_boundary(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        effective_from in 1_u64..100_000_u64,
        delta in 0_u64..10_000_u64,
        revoke_author in any::<bool>(),
    ) {
        prop_assume!(author_seed != peer_seed);
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let peer_key = DalekSigningKey::from_bytes(&peer_seed);
        let peer_pub = peer_key.verifying_key().to_bytes();
        let (event, author_pub) = make_chain_event(author_seed)?;
        let signer_id = "relay-peer";
        let tenant = "tenant-b02";
        let envelope =
            make_signed_carrier(&peer_key, signer_id, tenant, SYNC_DOMAIN, &event.bytes)?;

        let mut registry = RevocationRegistry::new();
        let target_key = if revoke_author { author_pub } else { peer_pub };
        registry
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-boundary"),
                subject: RevocationSubject::Key(target_key),
                effective_from,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let admission =
            build_memory_admission(signer_id, &peer_key, Arc::new(Mutex::new(registry)));
        let ctx = AdmissionContext::new(signer_id, tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let before_op = OperationId::new("op-before-revocation")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let before = admission
            .admit(&mut store, before_op, &envelope, &ctx, effective_from - 1)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(before.is_committed());

        let at_op = OperationId::new("op-at-revocation")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        match admission.admit(
            &mut store,
            at_op,
            &envelope,
            &ctx,
            effective_from.saturating_add(delta),
        ) {
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected gate policy rejection at or after effective_from",
                ));
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
        }
    }

    /// Disabling the presenting peer in the B02 revocation registry refuses
    /// admission at the gate with a policy rejection even when both author
    /// and envelope keys are unrevoked.
    #[test]
    fn prop_sync_admission_refuses_disabled_presenting_peer_at_gate(
        author_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        signer_id in "peer-[a-z0-9]{1,10}",
        tenant in "tenant-[a-z0-9]{1,10}",
        now_ms in 0_u64..10_000_000_u64,
    ) {
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let peer_key = DalekSigningKey::from_bytes(&peer_seed);
        let (event, _author_pub) = make_chain_event(author_seed)?;
        let envelope = make_signed_carrier(
            &peer_key,
            &signer_id,
            &tenant,
            SYNC_DOMAIN,
            &event.bytes,
        )?;

        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: String::from("rev-disabled-peer"),
                subject: RevocationSubject::Peer(signer_id.clone()),
                effective_from: 0,
                effective_until: None,
                reason: RevocationReason::PeerCompromise,
                recorded_at: 0,
            })
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let admission =
            build_memory_admission(&signer_id, &peer_key, Arc::new(Mutex::new(registry)));
        let ctx = AdmissionContext::new(&signer_id, &tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let op_id = OperationId::new("op-disabled-peer")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        match admission.admit(&mut store, op_id, &envelope, &ctx, now_ms) {
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected gate policy rejection for disabled presenting peer",
                ));
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "policy");
            }
        }
    }

    /// Lock-free carrier validation refuses foreign domains and non-chain
    /// payloads before acquiring the B02 revocation mutex (holding the mutex
    /// across the call does not deadlock).
    #[test]
    fn prop_sync_admission_lock_free_carrier_rejects_before_mutex(
        peer_seed in any::<[u8; 32]>(),
        domain_suffix in "[a-z0-9]{1,12}",
        garbage in prop::collection::vec(any::<u8>(), 1..48),
        now_ms in 0_u64..1_000_000_u64,
    ) {
        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let peer_key = DalekSigningKey::from_bytes(&peer_seed);
        let signer_id = "peer-lockfree";
        let tenant = "tenant-lockfree";
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let admission = build_memory_admission(signer_id, &peer_key, Arc::clone(&revocations));
        let ctx = AdmissionContext::new(signer_id, tenant, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let foreign_domain = format!("id/other-{domain_suffix}");
        let foreign_env =
            make_signed_carrier(&peer_key, signer_id, tenant, &foreign_domain, &garbage)?;
        let bad_payload_env =
            make_signed_carrier(&peer_key, signer_id, tenant, SYNC_DOMAIN, &garbage)?;

        let _held_guard = revocations
            .lock()
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let op_a = OperationId::new("op-foreign-domain")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        match admission.admit(&mut store, op_a, &foreign_env, &ctx, now_ms) {
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected gate malformed rejection for foreign domain",
                ));
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
        }

        let op_b = OperationId::new("op-bad-payload")
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        match admission.admit(&mut store, op_b, &bad_payload_env, &ctx, now_ms) {
            Ok(_) => {
                return Err(TestCaseError::fail(
                    "expected gate malformed rejection for non-chain payload",
                ));
            }
            Err(err) => {
                prop_assert_eq!(err.stage(), "gate");
                prop_assert_eq!(err.class(), "malformed");
            }
        }
    }

    /// Both `BridgeBatchAdmission::memory` and `BridgeBatchAdmission::durable`
    /// preserve their configured binding ID, admit exactly the documented
    /// Bridge receive topics, and keep sync and bridge domains distinct.
    #[test]
    fn prop_bridge_batch_admission_binding_and_topic_allowlist_invariants(
        binding_id in "binding-[a-z0-9_-]{1,20}",
        unknown_topic in "[a-z]{1,8}/[a-z]{1,8}",
    ) {
        prop_assume!(unknown_topic != "http/pull" && unknown_topic != "http/log");
        prop_assert_ne!(SYNC_DOMAIN, BRIDGE_ADMISSION_DOMAIN);

        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let mem_adapter =
            BridgeBatchAdmission::memory(binding_id.clone(), Arc::clone(&revocations));
        prop_assert_eq!(mem_adapter.binding_id(), binding_id.as_str());
        prop_assert!(mem_adapter.allows_topic("ws"));
        prop_assert!(mem_adapter.allows_topic("http/pull"));
        prop_assert!(mem_adapter.allows_topic("http/log"));
        prop_assert!(!mem_adapter.allows_topic(&unknown_topic));

        let dir = tempfile::tempdir().map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let dur_adapter =
            BridgeBatchAdmission::durable(dir.path(), binding_id.clone(), revocations);
        prop_assert_eq!(dur_adapter.binding_id(), binding_id.as_str());
        prop_assert!(dur_adapter.allows_topic("ws"));
        prop_assert!(dur_adapter.allows_topic("http/pull"));
        prop_assert!(dur_adapter.allows_topic("http/log"));
        prop_assert!(!dur_adapter.allows_topic(&unknown_topic));
    }
}
