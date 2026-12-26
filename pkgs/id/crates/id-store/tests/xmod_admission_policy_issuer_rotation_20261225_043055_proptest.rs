//! Cross-module property-based tests for `admission`, `policy`, and `issuer_rotation`
//! (#4405, #5706, #6451, #10192).
//!
//! Covers:
//! - `policy::History` default and JSON serde round-trip across all variants,
//! - `issuer_rotation::check_rotation` stateless body rules (kind mismatch,
//!   non-consecutive generation including `u64::MAX` saturation, predecessor
//!   presence/absence, routine compromise rejection, successor proof verification),
//! - `IssuerRotation` 64-byte `proof_serde` JSON round-trip and `recovery_commitment`
//!   determinism / collision separation,
//! - `admission::OperationId` and `HookId` input-stage malformed-token validation,
//! - `AdmissionPipeline::run` single-commit and idempotent `AlreadyCommitted` replay,
//! - end-to-end signed-envelope admission carrying serialized `(History, IssuerRotation)`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_store::admission::{
    AdmissionPipeline, HookId, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    PipelineOutcome, Reauthorizer,
};
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationError, RotationMode, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment,
};
use id_store::policy::History;
use p2panda_core::Hash;
use proptest::prelude::*;

const RAW: HashProfile = HashProfile::RawBlake3_256;
const DOMAIN: &str = "id/xmod/admission-policy-rotation";
const TENANT: &str = "tenant-xmod";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hash_of(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

struct FixedEpochReauth {
    epoch: u64,
}

impl Reauthorizer for FixedEpochReauth {
    fn policy_epoch(&self) -> u64 {
        self.epoch
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn make_envelope(
    signer: &str,
    key: &SigningKey,
    payload: Vec<u8>,
) -> Result<Envelope, TestCaseError> {
    let payload_id = PayloadId::of(RAW, &payload)
        .map_err(|err| TestCaseError::fail(format!("PayloadId::of failed: {err}")))?;
    let payload_length = u64::try_from(payload.len())
        .map_err(|err| TestCaseError::fail(format!("payload_length conversion failed: {err}")))?;
    let body = Body {
        domain: DOMAIN.to_owned(),
        context: TENANT.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Envelope::sign(body, payload, key)
        .map_err(|err| TestCaseError::fail(format!("Envelope::sign failed: {err}")))
}

fn make_pipeline(signer: &str, key: &SigningKey, epoch: u64) -> AdmissionPipeline {
    let mut dir = StaticSignerDirectory::new();
    dir.register(signer, key.verifying_key().to_bytes());
    let gate = AdmissionGate::new(
        GatePolicy::admitting([DOMAIN.to_owned()]),
        dir,
        ScopeBindingAuthorizer,
    );
    AdmissionPipeline::new(
        gate,
        Arc::new(FixedEpochReauth { epoch }),
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    )
}

fn arb_history() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        (1u32..=10_000u32).prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `policy::History` defaults to `History::Full` and round-trips losslessly through JSON.
    #[test]
    fn prop_policy_history_json_and_default_roundtrip(history in arb_history()) {
        prop_assert_eq!(History::default(), History::Full);
        let encoded = serde_json::to_string(&history)
            .map_err(|err| TestCaseError::fail(format!("History serialize failed: {err}")))?;
        let decoded: History = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("History deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, history);
    }

    /// `issuer_rotation::check_rotation` enforces event-kind matching, consecutive
    /// generations, predecessor presence/absence, routine compromise prohibition, and
    /// successor countersignature verification.
    #[test]
    fn prop_issuer_rotation_stateless_body_rules_and_proof_verification(
        issuer_seed in 1u8..120u8,
        successor_seed in 121u8..240u8,
        currency_tag in any::<u8>(),
        prev_tag in any::<u8>(),
        from_gen in 0u64..=100u64,
        wrong_kind in "[a-z]{3,8}\\.[a-z]{3,8}",
    ) {
        prop_assume!(wrong_kind != ISSUER_ROTATION_KIND);
        prop_assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
        prop_assert!(!is_rotation_kind(&wrong_kind));

        let issuer_key = signing_key(issuer_seed);
        let successor_key = signing_key(successor_seed);
        let prev = (from_gen > 0).then(|| hash_of(prev_tag));

        let mut valid = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&p2panda_core::SigningKey::from_bytes(issuer_key.as_bytes())),
            hash_of(currency_tag),
            from_gen,
            prev,
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            None,
        );

        // Unproved (zeroed) successor_proof must fail verification.
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &valid),
            Err(RotationError::SuccessorProofInvalid)
        );

        valid
            .prove_successor(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes()))
            .map_err(|err| TestCaseError::fail(format!("prove_successor failed: {err}")))?;
        prop_assert_eq!(check_rotation(ISSUER_ROTATION_KIND, &valid), Ok(()));

        // Wrong kind fails with KindMismatch before body checks.
        prop_assert_eq!(
            check_rotation(&wrong_kind, &valid),
            Err(RotationError::KindMismatch { kind: wrong_kind })
        );

        // Saturated u64::MAX generation is non-consecutive.
        let saturated = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&p2panda_core::SigningKey::from_bytes(issuer_key.as_bytes())),
            hash_of(currency_tag),
            u64::MAX,
            Some(hash_of(prev_tag)),
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            None,
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &saturated),
            Err(RotationError::NonConsecutiveGeneration)
        );

        // Predecessor presence mismatch: gen 0 with predecessor, or gen > 0 without predecessor.
        let bad_pred = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&p2panda_core::SigningKey::from_bytes(issuer_key.as_bytes())),
            hash_of(currency_tag),
            from_gen,
            if from_gen == 0 {
                Some(hash_of(prev_tag))
            } else {
                None
            },
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            None,
        );
        let expected_pred_err = if from_gen == 0 {
            RotationError::UnexpectedPredecessor
        } else {
            RotationError::MissingPredecessor
        };
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &bad_pred),
            Err(expected_pred_err)
        );

        // Routine rotation cannot carry asserted_compromise_from.
        let bad_routine = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&p2panda_core::SigningKey::from_bytes(issuer_key.as_bytes())),
            hash_of(currency_tag),
            from_gen,
            prev,
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            Some(hash_of(prev_tag)),
        );
        prop_assert_eq!(
            check_rotation(ISSUER_ROTATION_KIND, &bad_routine),
            Err(RotationError::AssertedCompromiseOnRoutine)
        );
    }

    /// Proven `IssuerRotation` round-trips through JSON (`proof_serde`) and stays valid,
    /// while `recovery_commitment` is deterministic and separates distinct keys.
    #[test]
    fn prop_issuer_rotation_json_roundtrip_and_recovery_commitment(
        issuer_seed in 1u8..80u8,
        successor_seed in 81u8..160u8,
        rec1_seed in 161u8..200u8,
        rec2_seed in 201u8..250u8,
        currency_tag in any::<u8>(),
        compromise_tag in any::<u8>(),
        is_recovery in any::<bool>(),
    ) {
        let issuer_key = signing_key(issuer_seed);
        let successor_key = signing_key(successor_seed);
        let mode = if is_recovery {
            RotationMode::CompromiseRecovery
        } else {
            RotationMode::Routine
        };
        let compromise = is_recovery.then(|| hash_of(compromise_tag));

        let mut rot = IssuerRotation::unsigned(
            mode,
            issuer_id(&p2panda_core::SigningKey::from_bytes(issuer_key.as_bytes())),
            hash_of(currency_tag),
            0,
            None,
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            compromise,
        );
        rot.prove_successor(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes()))
            .map_err(|err| TestCaseError::fail(format!("prove_successor failed: {err}")))?;

        let json = serde_json::to_string(&rot)
            .map_err(|err| TestCaseError::fail(format!("IssuerRotation serialize failed: {err}")))?;
        let decoded: IssuerRotation = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("IssuerRotation deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &rot);
        prop_assert_eq!(check_rotation(ISSUER_ROTATION_KIND, &decoded), Ok(()));

        let k1 = issuer_id(&p2panda_core::SigningKey::from_bytes(signing_key(rec1_seed).as_bytes()));
        let k2 = issuer_id(&p2panda_core::SigningKey::from_bytes(signing_key(rec2_seed).as_bytes()));
        prop_assert_eq!(recovery_commitment(&k1), recovery_commitment(&k1));
        prop_assert_ne!(recovery_commitment(&k1), recovery_commitment(&k2));
    }

    /// `OperationId` and `HookId` accept valid non-empty printable tokens and reject
    /// empty or control-character tokens at stage `"input"` / class `"malformed"`.
    #[test]
    fn prop_admission_ids_validate_tokens_and_reject_control_bytes(
        valid_token in "[a-z0-9._-]{1,24}",
        ctrl_byte in prop_oneof![0x00u8..=0x1fu8, Just(0x7fu8)],
    ) {
        let op = OperationId::new(&valid_token)
            .map_err(|err| TestCaseError::fail(format!("valid OperationId failed: {err}")))?;
        prop_assert_eq!(op.as_str(), valid_token.as_str());

        let hook = HookId::new(&valid_token)
            .map_err(|err| TestCaseError::fail(format!("valid HookId failed: {err}")))?;
        prop_assert_eq!(hook.as_str(), valid_token.as_str());

        let empty_op = match OperationId::new("") {
            Ok(_) => return Err(TestCaseError::fail("empty OperationId must fail".to_owned())),
            Err(err) => err,
        };
        prop_assert_eq!(empty_op.stage(), "input");
        prop_assert_eq!(empty_op.class(), "malformed");

        let mut bad = valid_token;
        bad.push(char::from(ctrl_byte));
        let ctrl_op = match OperationId::new(&bad) {
            Ok(_) => return Err(TestCaseError::fail("ctrl OperationId must fail".to_owned())),
            Err(err) => err,
        };
        prop_assert_eq!(ctrl_op.stage(), "input");
        prop_assert_eq!(ctrl_op.class(), "malformed");

        let ctrl_hook = match HookId::new(&bad) {
            Ok(_) => return Err(TestCaseError::fail("ctrl HookId must fail".to_owned())),
            Err(err) => err,
        };
        prop_assert_eq!(ctrl_hook.stage(), "input");
        prop_assert_eq!(ctrl_hook.class(), "malformed");
    }

    /// `AdmissionPipeline::run` commits once with the active policy epoch and returns
    /// `PipelineOutcome::AlreadyCommitted` on replay without re-invoking the commit closure.
    #[test]
    fn prop_admission_pipeline_commit_and_idempotent_replay(
        op_suffix in "[a-z0-9]{1,12}",
        epoch in 1u64..=10_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let signer_key = signing_key(42);
        let pipeline = make_pipeline("alice", &signer_key, epoch);
        let env = make_envelope("alice", &signer_key, payload)?;
        let context = AdmissionContext::new("alice", TENANT, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext failed: {err}")))?;
        let op_id = OperationId::new(format!("op-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId failed: {err}")))?;

        let commit_count = Arc::new(AtomicUsize::new(0));
        let c1 = Arc::clone(&commit_count);
        let first = pipeline
            .run(op_id.clone(), &env, &context, move |_| {
                c1.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .map_err(|err| TestCaseError::fail(format!("first run failed: {err}")))?;

        match first {
            PipelineOutcome::Committed {
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
                ..
            } => {
                prop_assert!(annotations.is_empty());
                prop_assert!(pending_outbox.is_empty());
                prop_assert!(follow_ups.is_empty());
                prop_assert_eq!(policy_epoch, epoch);
            }
            PipelineOutcome::AlreadyCommitted { .. } => {
                return Err(TestCaseError::fail(
                    "first run unexpectedly returned AlreadyCommitted".to_owned(),
                ));
            }
        }
        prop_assert_eq!(commit_count.load(Ordering::SeqCst), 1);

        let c2 = Arc::clone(&commit_count);
        let replay = pipeline
            .run(op_id, &env, &context, move |_| {
                c2.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .map_err(|err| TestCaseError::fail(format!("replay run failed: {err}")))?;

        prop_assert!(matches!(replay, PipelineOutcome::AlreadyCommitted { .. }), "expected AlreadyCommitted on replay");
        prop_assert_eq!(commit_count.load(Ordering::SeqCst), 1);
    }

    /// End-to-end cross-module test: a signed `Envelope` carrying serialized
    /// `(History, IssuerRotation)` commits through `AdmissionPipeline` and decodes cleanly
    /// inside the commit hook.
    #[test]
    fn prop_admission_pipeline_commits_policy_and_rotation_payload(
        history in arb_history(),
        issuer_seed in 1u8..100u8,
        successor_seed in 101u8..200u8,
        currency_tag in any::<u8>(),
        op_suffix in "[a-z0-9]{1,10}",
    ) {
        let signer_key = signing_key(issuer_seed);
        let successor_key = signing_key(successor_seed);

        let mut rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&p2panda_core::SigningKey::from_bytes(signer_key.as_bytes())),
            hash_of(currency_tag),
            0,
            None,
            issuer_id(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes())),
            None,
        );
        rot.prove_successor(&p2panda_core::SigningKey::from_bytes(successor_key.as_bytes()))
            .map_err(|err| TestCaseError::fail(format!("prove_successor failed: {err}")))?;

        let payload = serde_json::to_vec(&(history, rot.clone()))
            .map_err(|err| TestCaseError::fail(format!("payload serialize failed: {err}")))?;
        let env = make_envelope("issuer", &signer_key, payload.clone())?;
        let pipeline = make_pipeline("issuer", &signer_key, 7);
        let context = AdmissionContext::new("issuer", TENANT, "admission:write")
            .map_err(|err| TestCaseError::fail(format!("AdmissionContext failed: {err}")))?;
        let op_id = OperationId::new(format!("rot-{op_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("OperationId failed: {err}")))?;

        let expected_op = op_id.clone();
        let expected_history = history;
        let expected_rot = rot;
        let outcome = pipeline
            .run(op_id, &env, &context, move |commit| {
                if commit.operation_id != &expected_op {
                    return Err("operation_id mismatch in commit".to_owned());
                }
                if !commit.annotations.is_empty() {
                    return Err("unexpected annotations in bare pipeline commit".to_owned());
                }
                let (dec_hist, dec_rot): (History, IssuerRotation) =
                    serde_json::from_slice(&payload)
                        .map_err(|err| format!("commit payload decode failed: {err}"))?;
                if dec_hist != expected_history {
                    return Err("history mismatch in commit".to_owned());
                }
                if dec_rot != expected_rot {
                    return Err("rotation mismatch in commit".to_owned());
                }
                check_rotation(ISSUER_ROTATION_KIND, &dec_rot)
                    .map_err(|err| format!("rotation validation failed: {err}"))
            })
            .map_err(|err| TestCaseError::fail(format!("pipeline run failed: {err}")))?;

        prop_assert!(matches!(outcome, PipelineOutcome::Committed { policy_epoch: 7, .. }), "expected Committed at epoch 7");
    }
}
