#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `graph::journal_reconcile` constants, selectors, policy,
//! digests, writer fences, and reintegration plans (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/graph/journal_reconcile/`:
//! - Wire version is `1`, bounded limits are `MAX_RECONCILE_REASON_BYTES = 256`,
//!   `MAX_RESOLUTION_APPROVERS = 64`, `MAX_INSPECTED_BRANCH_ENTRIES = 4_096`, and all 8
//!   domain tags are NUL-terminated and pairwise distinct.
//! - `ForkBranchSelector` and `PayloadKindTag` round-trip canonical wire tokens and
//!   reject unknown strings as `ReconcileError::InvalidField` (class `"malformed"`).
//! - `ForkResolutionPolicy::operator_quorum` enforces `1 <= quorum_m <= authorized_keys.len() <= 64`
//!   and rejects weak/all-zero Ed25519 keys.
//! - `fork_proof_digest` rejects `seq == 0`, self-forks (`entry_a == entry_b`),
//!   non-canonical ordering (`entry_a > entry_b`), and weak signer keys.
//! - `journal_scope_digest` is deterministic and domain-separated across `JournalScope` variants.
//! - `WriterKeyFence` and `BranchReintegrationPlan` round-trip closed canonical CBOR and
//!   reject zero digests, weak keys, or tampered bytes fail-closed.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{JournalForkProof, JournalScope};
use id_core::graph::journal_reconcile::{
    ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN, BranchReintegrationPlan, FORK_BRANCH_DIGEST_DOMAIN,
    FORK_PROOF_DIGEST_DOMAIN, FORK_REPORT_DIGEST_DOMAIN, FORK_RESOLUTION_ID_DIGEST_DOMAIN,
    FORK_RESOLUTION_SIGNING_DOMAIN, ForkBranchSelector, ForkResolutionId, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, MAX_INSPECTED_BRANCH_ENTRIES, MAX_RECONCILE_REASON_BYTES,
    MAX_RESOLUTION_APPROVERS, PayloadKindTag, REINTEGRATION_PLAN_DIGEST_DOMAIN, ReconcileError,
    ReintegrationAction, WRITER_FENCE_SCOPE_DIGEST_DOMAIN, WriterKeyFence, fork_proof_digest,
    journal_scope_digest,
};
use id_core::signed_envelope::EnvelopeId;

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn env_id(tag: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_content_id(tag))
}

#[test]
fn spec_table_journal_reconcile_constants_and_domains() {
    assert_eq!(JOURNAL_RECONCILE_WIRE_VERSION, 1);
    assert_eq!(MAX_RECONCILE_REASON_BYTES, 256);
    assert_eq!(MAX_RESOLUTION_APPROVERS, 64);
    assert_eq!(MAX_INSPECTED_BRANCH_ENTRIES, 4_096);

    let domains: [&[u8]; 8] = [
        FORK_PROOF_DIGEST_DOMAIN,
        FORK_BRANCH_DIGEST_DOMAIN,
        FORK_REPORT_DIGEST_DOMAIN,
        WRITER_FENCE_SCOPE_DIGEST_DOMAIN,
        ARCHIVED_BRANCH_RECEIPT_DIGEST_DOMAIN,
        REINTEGRATION_PLAN_DIGEST_DOMAIN,
        FORK_RESOLUTION_SIGNING_DOMAIN,
        FORK_RESOLUTION_ID_DIGEST_DOMAIN,
    ];
    let mut seen = BTreeSet::new();
    for domain in domains {
        assert!(domain.ends_with(b"\0"), "domain must be NUL-terminated");
        assert!(seen.insert(domain), "domains must be pairwise distinct");
    }

    let rid = ForkResolutionId::new([0xAB; 32]);
    assert_eq!(rid.as_bytes(), &[0xAB; 32]);
    assert_eq!(rid.to_hex().len(), 64);
    assert_eq!(rid.to_string(), rid.to_hex());
}

#[test]
fn spec_table_journal_reconcile_selector_and_payload_kind_tokens() {
    assert_eq!(
        ForkBranchSelector::BranchA.opposite(),
        ForkBranchSelector::BranchB
    );
    assert_eq!(
        ForkBranchSelector::BranchB.opposite(),
        ForkBranchSelector::BranchA
    );
    assert_eq!(ForkBranchSelector::BranchA.as_str(), "branch_a");
    assert_eq!(ForkBranchSelector::BranchB.as_str(), "branch_b");
    assert_eq!(
        ForkBranchSelector::parse("branch_a").unwrap(),
        ForkBranchSelector::BranchA
    );
    assert_eq!(
        ForkBranchSelector::parse("branch_b").unwrap(),
        ForkBranchSelector::BranchB
    );

    let bad_sel = ForkBranchSelector::parse("branch_c").unwrap_err();
    assert!(matches!(
        bad_sel,
        ReconcileError::InvalidField {
            field: "branch_selector",
            ..
        }
    ));
    assert_eq!(bad_sel.class(), "malformed");

    assert_eq!(PayloadKindTag::InlineCbor.as_str(), "inline_cbor");
    assert_eq!(PayloadKindTag::BlobRef.as_str(), "blob_ref");
    assert_eq!(
        PayloadKindTag::parse("inline_cbor").unwrap(),
        PayloadKindTag::InlineCbor
    );
    assert_eq!(
        PayloadKindTag::parse("blob_ref").unwrap(),
        PayloadKindTag::BlobRef
    );

    let bad_kind = PayloadKindTag::parse("raw_bytes").unwrap_err();
    assert!(matches!(
        bad_kind,
        ReconcileError::InvalidField {
            field: "payload_kind",
            ..
        }
    ));
    assert_eq!(bad_kind.class(), "malformed");
}

#[test]
fn spec_table_journal_reconcile_policy_validation_matrix() {
    let k1 = key_bytes(11);
    let k2 = key_bytes(12);
    let k3 = key_bytes(13);

    let ok_policy = ForkResolutionPolicy::operator_quorum(2, BTreeSet::from([k1, k2, k3])).unwrap();
    assert!(ok_policy.forbid_equivocating_signer);
    assert_eq!(ok_policy.quorum_m, 2);

    // quorum_m == 0 rejected
    let zero_q = ForkResolutionPolicy::operator_quorum(0, BTreeSet::from([k1])).unwrap_err();
    assert!(matches!(
        zero_q,
        ReconcileError::InsufficientQuorum {
            required: 1,
            verified: 0
        }
    ));
    assert_eq!(zero_q.class(), "insufficient_quorum");

    // empty authorized_keys rejected
    let empty_keys = ForkResolutionPolicy::operator_quorum(1, BTreeSet::new()).unwrap_err();
    assert!(matches!(
        empty_keys,
        ReconcileError::InvalidField {
            field: "policy.authorized_keys",
            ..
        }
    ));

    // quorum_m > authorized_keys.len() rejected
    let over_q = ForkResolutionPolicy::operator_quorum(3, BTreeSet::from([k1, k2])).unwrap_err();
    assert!(matches!(
        over_q,
        ReconcileError::InsufficientQuorum {
            required: 3,
            verified: 2
        }
    ));

    // > MAX_RESOLUTION_APPROVERS rejected
    let too_many: BTreeSet<[u8; 32]> = (1_u8..=65_u8).map(key_bytes).collect();
    let cap_err = ForkResolutionPolicy::operator_quorum(1, too_many).unwrap_err();
    assert!(matches!(
        cap_err,
        ReconcileError::InvalidField {
            field: "policy.authorized_keys",
            ..
        }
    ));

    // weak all-zero public key rejected
    let weak_err =
        ForkResolutionPolicy::operator_quorum(1, BTreeSet::from([[0u8; 32]])).unwrap_err();
    assert!(matches!(
        weak_err,
        ReconcileError::WeakKey { .. } | ReconcileError::InvalidPublicKey { .. }
    ));
}

#[test]
fn spec_table_journal_reconcile_fork_proof_and_scope_digests() {
    let journal_id = env_id(b"journal-genesis-1");
    let signer = key_bytes(21);
    let id1 = env_id(b"entry-alpha");
    let id2 = env_id(b"entry-beta");
    let (entry_a, entry_b) = if id1.content_id().digest() < id2.content_id().digest() {
        (id1, id2)
    } else {
        (id2, id1)
    };

    let valid = JournalForkProof {
        journal_id,
        signer,
        seq: 4,
        entry_a,
        entry_b,
    };
    let d1 = fork_proof_digest(&valid).unwrap();
    let d2 = fork_proof_digest(&valid).unwrap();
    assert_eq!(d1, d2);
    assert_ne!(d1, [0u8; 32]);

    // seq == 0 rejected
    let mut seq_zero = valid.clone();
    seq_zero.seq = 0;
    assert!(matches!(
        fork_proof_digest(&seq_zero),
        Err(ReconcileError::InvalidForkProof { .. })
    ));

    // self-fork rejected
    let mut self_fork = valid.clone();
    self_fork.entry_b = entry_a;
    assert!(matches!(
        fork_proof_digest(&self_fork),
        Err(ReconcileError::InvalidForkProof { .. })
    ));

    // reversed order rejected
    let mut reversed = valid.clone();
    reversed.entry_a = entry_b;
    reversed.entry_b = entry_a;
    assert!(matches!(
        fork_proof_digest(&reversed),
        Err(ReconcileError::InvalidForkProof { .. })
    ));

    // Scope digest separation across variants
    let s_world = journal_scope_digest(&JournalScope::WorldRun {
        world_id: "w1".to_owned(),
        run_id: "r1".to_owned(),
    })
    .unwrap();
    let s_user = journal_scope_digest(&JournalScope::User {
        account_id: "w1".to_owned(),
        app_id: "r1".to_owned(),
    })
    .unwrap();
    let s_sess = journal_scope_digest(&JournalScope::Session {
        session_id: "w1".to_owned(),
    })
    .unwrap();
    assert_ne!(s_world, s_user);
    assert_ne!(s_world, s_sess);
    assert_ne!(s_user, s_sess);
}

#[test]
fn spec_table_journal_reconcile_writer_fence_and_reintegration_plan_cbor() {
    let journal_id = env_id(b"journal-genesis-2");
    let scope_digest = journal_scope_digest(&JournalScope::Session {
        session_id: "sess-42".to_owned(),
    })
    .unwrap();
    let writer_key = key_bytes(33);

    let fence = WriterKeyFence {
        journal_id,
        scope_digest,
        fenced_writer_key: writer_key,
        fenced_after_seq: 9,
    };
    fence.validate().unwrap();
    let encoded = fence.to_canonical_cbor().unwrap();
    let decoded = WriterKeyFence::decode_canonical(&encoded).unwrap();
    assert_eq!(decoded, fence);

    // Zero scope_digest rejected
    let mut zero_scope = fence.clone();
    zero_scope.scope_digest = [0u8; 32];
    assert!(matches!(
        zero_scope.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    // Trailing byte tamper rejected
    let mut tampered = encoded.clone();
    tampered.push(0x00);
    assert!(WriterKeyFence::decode_canonical(&tampered).is_err());

    // Reintegration plan with all 3 action variants
    let e1 = env_id(b"archived-1");
    let e2 = env_id(b"archived-2");
    let e3 = env_id(b"archived-3");
    let actions = vec![
        ReintegrationAction::ReplayAsSuccessor {
            source_entry_id: e1,
            source_payload_digest: [0x11; 32],
            target_seq_offset: 1,
        },
        ReintegrationAction::ArchiveOnly {
            source_entry_id: e2,
            rationale: "superseded by surviving branch".to_owned(),
        },
        ReintegrationAction::SupersedeWithManualPayload {
            source_entry_id: e3,
            replacement_payload_digest: [0x22; 32],
            rationale: "merged manually by operator".to_owned(),
        },
    ];
    assert_eq!(actions[0].source_entry_id(), e1);
    assert_eq!(actions[1].source_entry_id(), e2);
    assert_eq!(actions[2].source_entry_id(), e3);

    let plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: [0x33; 32],
        archived_branch_digest: [0x44; 32],
        steps: actions,
    };
    plan.validate().unwrap();
    assert_eq!(plan.replay_count(), 1);
    let plan_bytes = plan.to_canonical_cbor().unwrap();
    let plan_rt = BranchReintegrationPlan::decode_canonical(&plan_bytes).unwrap();
    assert_eq!(plan_rt, plan);
    assert_eq!(plan.plan_digest().unwrap(), plan_rt.plan_digest().unwrap());
}
