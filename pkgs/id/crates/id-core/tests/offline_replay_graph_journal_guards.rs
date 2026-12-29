//! Defensive offline-replay verification tests for `id.journal/v1`
//! (`id_core::graph::journal`, Refs #20785).
//!
//! Covers writer-set capability filtering, deterministic equivocation freeze
//! under entry reordering, local high-water rollback/history-swap defense,
//! checkpoint chain splicing/monotonicity rejection, and witness quorum
//! enforcement.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalError,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, WitnessAttestation,
    WriterSetSpec, advance_chain_acc, fold_strict_chain, genesis_chain_acc,
    verify_checkpoint_attestations, verify_checkpoint_chain,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(3);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn inline_payload(label: &str) -> JournalPayload {
    JournalPayload::InlineCbor(
        encode_canonical(&Value::Text(label.to_owned())).expect("encode inline cbor"),
    )
}

fn make_genesis(
    writer: &SigningKey,
    quorum_m: u16,
    witnesses: &[&SigningKey],
    tag: &str,
) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::Session {
            session_id: format!("offline-replay-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x29; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 4,
            quorum_m,
            witness_keys: witnesses
                .iter()
                .map(|w| w.verifying_key().to_bytes())
                .collect(),
        },
    }
    .sign(graph_id(1), "test/genesis", "owner", writer)
    .expect("sign genesis")
}

fn sign_entry(
    genesis: &OpenedJournalGenesis,
    signer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    label: &str,
) -> OpenedJournalEntry {
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: inline_payload(label),
    }
    .sign(graph_id(2), "test/entry", "writer", signer)
    .expect("sign entry")
}

fn make_checkpoint(
    genesis: &OpenedJournalGenesis,
    signer: &SigningKey,
    entry: &OpenedJournalEntry,
    chain_acc_hash: [u8; DIGEST_BYTES],
    prev_cp: Option<EnvelopeId>,
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: prev_cp,
        chain_acc_hash,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let digest = cp.attestation_digest();
    let mut sigs: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation::sign(w, &digest))
        .collect();
    sigs.sort_by_key(|a| a.key);
    cp.witness_sigs = sigs;
    try_make_checkpoint_signed(&cp, signer).expect("sign checkpoint")
}

fn try_make_checkpoint_signed(
    cp: &JournalCheckpoint,
    signer: &SigningKey,
) -> Result<OpenedJournalCheckpoint, JournalError> {
    cp.sign(graph_id(3), "test/checkpoint", "writer", signer)
}

#[test]
fn strict_chain_unauthorized_entries_are_deterministically_filtered() {
    let writer = key_from_seed(1);
    let intruder = key_from_seed(2);
    let w1 = key_from_seed(10);
    let genesis = make_genesis(&writer, 1, &[&w1], "unauth");

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "auth-1");
    let rogue = sign_entry(&genesis, &intruder, 2, e1.id, "rogue-2");
    let e2 = sign_entry(&genesis, &writer, 2, e1.id, "auth-2");

    let replay = fold_strict_chain(
        &genesis,
        &[e1.clone(), rogue, e2.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .expect("fold strict chain");

    assert_eq!(replay.ignored_unauthorized, 1);
    assert_eq!(replay.applied_entries.len(), 2);
    assert!(matches!(
        replay.status,
        JournalStatus::Clean { head_seq: 2, .. }
    ));
}

#[test]
fn strict_chain_equivocation_freezes_cleanly_with_canonical_fork_proof() {
    let writer = key_from_seed(3);
    let w1 = key_from_seed(11);
    let genesis = make_genesis(&writer, 1, &[&w1], "fork");

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "ok-1");
    let e2a = sign_entry(&genesis, &writer, 2, e1.id, "branch-alpha");
    let e2b = sign_entry(&genesis, &writer, 2, e1.id, "branch-beta");

    let r1 = fold_strict_chain(
        &genesis,
        &[e1.clone(), e2a.clone(), e2b.clone()],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .expect("fold order 1");
    let r2 = fold_strict_chain(
        &genesis,
        &[e1.clone(), e2b, e2a],
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .expect("fold order 2");

    assert_eq!(r1.status, r2.status);
    let JournalStatus::Forked {
        fork_seq,
        fork_point,
        proof,
    } = r1.status
    else {
        panic!("expected Forked status, got {:?}", r1.status);
    };
    assert_eq!(fork_seq, 2);
    assert_eq!(fork_point, e1.id);
    assert_eq!(proof.journal_id, genesis.id);
    assert_eq!(proof.signer, writer.verifying_key().to_bytes());
    assert!(proof.entry_a.content_id().digest() < proof.entry_b.content_id().digest());
}

#[test]
fn strict_chain_local_high_water_blocks_hub_rollback_and_history_swap() {
    let writer = key_from_seed(4);
    let w1 = key_from_seed(12);
    let genesis = make_genesis(&writer, 1, &[&w1], "rollback");

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "e1");
    let e2 = sign_entry(&genesis, &writer, 2, e1.id, "e2");
    let e3 = sign_entry(&genesis, &writer, 3, e2.id, "e3");

    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    let acc2 = advance_chain_acc(&acc1, &e2.id);
    let acc3 = advance_chain_acc(&acc2, &e3.id);

    let hw = JournalHighWater {
        seq: 3,
        entry_id: e3.id,
        chain_acc_hash: acc3,
    };
    let hw_bytes = hw.to_cbor_bytes().expect("encode high water");
    assert_eq!(
        JournalHighWater::from_cbor_bytes(&hw_bytes).expect("decode high water"),
        hw
    );

    // Truncated replay (only seq 1..=2) must fail closed against pinned seq 3.
    let truncated = fold_strict_chain(
        &genesis,
        &[e1.clone(), e2.clone()],
        None,
        None,
        Some(&hw),
        CheckpointTrustPolicy::FullChainOnly,
    );
    assert!(matches!(
        truncated,
        Err(JournalError::RollbackDetected { pinned_seq: 3, .. })
    ));

    // Rewritten history of equal length (different e3) must also fail closed.
    let e3_alt = sign_entry(&genesis, &writer, 3, e2.id, "e3-rewritten");
    let swapped = fold_strict_chain(
        &genesis,
        &[e1, e2, e3_alt],
        None,
        None,
        Some(&hw),
        CheckpointTrustPolicy::FullChainOnly,
    );
    assert!(matches!(
        swapped,
        Err(JournalError::RollbackDetected { pinned_seq: 3, .. })
    ));
}

#[test]
fn checkpoint_chain_rejects_cross_journal_splice_and_non_monotonic_seq() {
    let writer = key_from_seed(5);
    let w1 = key_from_seed(13);
    let w2 = key_from_seed(14);
    let genesis_a = make_genesis(&writer, 2, &[&w1, &w2], "cp-a");
    let genesis_b = make_genesis(&writer, 2, &[&w1, &w2], "cp-b");

    let a1 = sign_entry(&genesis_a, &writer, 1, genesis_a.id, "a1");
    let a2 = sign_entry(&genesis_a, &writer, 2, a1.id, "a2");
    let acc_a1 = advance_chain_acc(&genesis_chain_acc(&genesis_a.id), &a1.id);
    let acc_a2 = advance_chain_acc(&acc_a1, &a2.id);

    let b1 = sign_entry(&genesis_b, &writer, 1, genesis_b.id, "b1");
    let acc_b1 = advance_chain_acc(&genesis_chain_acc(&genesis_b.id), &b1.id);

    let cp_a1 = make_checkpoint(&genesis_a, &writer, &a1, acc_a1, None, &[&w1, &w2]);
    let cp_a2_broken_link = make_checkpoint(&genesis_a, &writer, &a2, acc_a2, None, &[&w1, &w2]);
    let cp_a1_dup_seq = make_checkpoint(
        &genesis_a,
        &writer,
        &a1,
        acc_a1,
        Some(cp_a1.id),
        &[&w1, &w2],
    );
    let cp_b1 = make_checkpoint(&genesis_b, &writer, &b1, acc_b1, None, &[&w1, &w2]);

    assert!(matches!(
        verify_checkpoint_chain(&[cp_b1], &genesis_a),
        Err(JournalError::BatchItemFailed { .. } | JournalError::JournalMismatch { .. })
    ));
    assert!(matches!(
        verify_checkpoint_chain(&[cp_a1.clone(), cp_a2_broken_link], &genesis_a),
        Err(JournalError::BrokenCheckpointChain(_))
    ));
    assert!(matches!(
        verify_checkpoint_chain(&[cp_a1, cp_a1_dup_seq], &genesis_a),
        Err(JournalError::BrokenCheckpointChain(_))
    ));
}

#[test]
fn checkpoint_attestations_reject_short_quorum_and_duplicate_witness() {
    let writer = key_from_seed(6);
    let w1 = key_from_seed(15);
    let w2 = key_from_seed(16);
    let genesis = make_genesis(&writer, 2, &[&w1, &w2], "quorum");

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, "e1");
    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);

    let short_quorum = make_checkpoint(&genesis, &writer, &e1, acc1, None, &[&w1]);
    assert!(matches!(
        verify_checkpoint_attestations(&short_quorum, &genesis),
        Err(JournalError::BatchItemFailed { .. } | JournalError::InsufficientQuorum { .. })
    ));

    // Duplicate witnesses are rejected at sign time now: checkpoint
    // signing validates the witness set, so the duplicate case cannot
    // be constructed for verify-time rejection anymore.
    let mut dup_cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: e1.entry.seq,
        entry_id: e1.id,
        prev_checkpoint_id: None,
        chain_acc_hash: acc1,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let digest = dup_cp.attestation_digest();
    let mut sigs: Vec<WitnessAttestation> = [&w1, &w1]
        .iter()
        .map(|w| WitnessAttestation::sign(w, &digest))
        .collect();
    sigs.sort_by_key(|a| a.key);
    dup_cp.witness_sigs = sigs;
    assert!(matches!(
        try_make_checkpoint_signed(&dup_cp, &writer),
        Err(JournalError::DuplicateWitness)
    ));
}
