//! Defensive offline-replay rejection integration tests for
//! `id_core::graph::journal_handover` (#6487, #20785).
//!
//! Exercises dual-quorum witness rotation, cross-role signature replay,
//! witness-set equivocation, stale retired-epoch rejection, prefix-pruning
//! continuity, and local high-water rollback enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, WitnessAttestation,
    WriterSetSpec, advance_chain_acc, genesis_chain_acc, witness_preimage,
};
use id_core::graph::journal_handover::{
    HandoverError, HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload,
    PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
    verify_checkpoint_against_chain, verify_checkpoint_at_epoch, verify_handover_chain,
    verify_pruned_journal_continuity,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(1);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn policy_of(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn make_genesis(
    writer: &SigningKey,
    policy: JournalCheckpointPolicy,
    scope_tag: &str,
) -> OpenedJournalGenesis {
    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: scope_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x42; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    };
    genesis
        .sign(graph_id(1), "test/genesis", "writer-0", writer)
        .unwrap()
}

fn build_strict_chain(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    len: usize,
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    let mut entries = Vec::with_capacity(len);
    let mut accs = Vec::with_capacity(len);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=(len as u64) {
        let payload_bytes = encode_canonical(&Value::Map(vec![(
            Value::Text("seq".to_owned()),
            Value::UInt(seq),
        )]))
        .unwrap();
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: JournalPayload::InlineCbor(payload_bytes),
        };
        let opened = entry
            .sign(graph_id(1), "test/entry", "writer-0", writer)
            .unwrap();
        acc = advance_chain_acc(&acc, &opened.id);
        prev = opened.id;
        entries.push(opened);
        accs.push(acc);
    }
    (entries, accs)
}

fn make_checkpoint(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    entry: &OpenedJournalEntry,
    chain_acc_hash: [u8; DIGEST_BYTES],
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: None,
        chain_acc_hash,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let preimage = witness_preimage(&cp.attestation_digest());
    let mut atts: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation {
            key: w.verifying_key().to_bytes(),
            signature: w.sign(&preimage).to_bytes(),
        })
        .collect();
    atts.sort_by_key(|a| a.key);
    cp.witness_sigs = atts;
    cp.sign(graph_id(1), "test/cp", "writer-0", writer).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_handover_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
    anchor_cp: Option<EnvelopeId>,
    outgoing_policy: &JournalCheckpointPolicy,
    outgoing_signers: &[&SigningKey],
    next_policy: JournalCheckpointPolicy,
    incoming_signers: &[&SigningKey],
    reason: &str,
) -> WitnessHandoverCheckpoint {
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch,
        to_epoch: from_epoch + 1,
        prev_handover_id,
        anchor_seq: anchor_entry.entry.seq,
        anchor_entry_id: anchor_entry.id,
        anchor_chain_acc_hash: anchor_acc,
        anchor_checkpoint_id: anchor_cp,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy,
        reason: reason.to_owned(),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn cross_role_signature_replay_on_overlapping_witness_set_is_rejected() {
    let writer = key_from_seed(1);
    let w_shared = key_from_seed(2);
    let p0 = policy_of(10, 1, &[&w_shared]);
    let p1 = policy_of(10, 1, &[&w_shared]);
    let genesis = make_genesis(&writer, p0.clone(), "cross-role-replay");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 3);

    let mut handover = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w_shared],
        p1,
        &[&w_shared],
        "scheduled-rotation",
    );

    // Replace incoming acknowledgement signature with the outgoing authorization
    // signature produced by the exact same witness key. Disjoint signing domains
    // must reject cross-role replay.
    handover.next_epoch_sigs = handover.prev_epoch_sigs.clone();
    assert!(matches!(
        handover.verify_against_policy(&p0),
        Err(HandoverError::InvalidSignature {
            field: "next_epoch_sigs",
            index: 0
        })
    ));
}

#[test]
fn witness_set_equivocation_and_duplicate_handover_are_rejected() {
    let writer = key_from_seed(10);
    let w0 = key_from_seed(11);
    let w1 = key_from_seed(12);
    let p0 = policy_of(10, 1, &[&w0]);
    let p1 = policy_of(10, 1, &[&w1]);
    let genesis = make_genesis(&writer, p0.clone(), "equivocation");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 4);

    let h_a = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w0],
        p1.clone(),
        &[&w1],
        "rotation-a",
    );
    let h_b = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1],
        "rotation-b",
    );

    // Identical duplicate handover fails closed.
    assert!(matches!(
        verify_handover_chain(&genesis, &[h_a.clone(), h_a.clone()]),
        Err(HandoverError::DuplicateHandover { epoch: 0, .. })
    ));

    // Two distinct handovers for from_epoch == 0 fail closed as equivocation.
    assert!(matches!(
        verify_handover_chain(&genesis, &[h_a, h_b]),
        Err(HandoverError::WitnessSetEquivocation { epoch: 0, .. })
    ));
}

#[test]
fn stale_epoch_past_handover_out_seq_and_premature_epoch_in_chain_scan_are_rejected() {
    let writer = key_from_seed(20);
    let w0 = key_from_seed(21);
    let w1 = key_from_seed(22);
    let p0 = policy_of(10, 1, &[&w0]);
    let p1 = policy_of(10, 1, &[&w1]);
    let genesis = make_genesis(&writer, p0.clone(), "epoch-bounds");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    // Handover 0 -> 1 occurs at anchor_seq = 4.
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1],
        "epoch-0-to-1",
    );
    let chain = verify_handover_chain(&genesis, std::slice::from_ref(&h01)).unwrap();

    // Retired epoch 0 attempting to attest seq 5 (> 4) is rejected.
    let stale_cp = make_checkpoint(&genesis, &writer, &entries[4], accs[4], &[&w0]);
    assert!(matches!(
        verify_checkpoint_at_epoch(&stale_cp, &genesis, &chain, 0),
        Err(HandoverError::StaleWitnessEpoch {
            epoch: 0,
            attested_seq: 5,
            handover_out_seq: 4
        })
    ));

    // Incoming epoch 1 attempting to attest seq 2 (< 4) is rejected by
    // verify_checkpoint_against_chain (which enforces the lower bound).
    let premature_cp = make_checkpoint(&genesis, &writer, &entries[1], accs[1], &[&w1]);
    assert!(verify_checkpoint_against_chain(&premature_cp, &genesis, &chain).is_err());
}

#[test]
fn pruned_journal_continuity_rejects_full_chain_policy_gaps_and_high_water_rollback() {
    let writer = key_from_seed(30);
    let w0 = key_from_seed(31);
    let p0 = policy_of(10, 1, &[&w0]);
    let genesis = make_genesis(&writer, p0.clone(), "pruned-continuity");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    // Prune through seq 3 (retained suffix starts at seq 4).
    let prune_payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        3,
        entries[2].id,
        accs[2],
        0,
        &p0,
        None,
        None,
        "cold-compaction",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[&w0]).unwrap();

    // 1. FullChainOnly refuses any pruned prefix.
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[3..],
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
            None,
        ),
        Err(HandoverError::TrustPolicyRefusesPrunedPrefix {
            pruned_through_seq: 3
        })
    ));

    // 2. Suffix entry inside pruned prefix (seq <= 3) fails closed.
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[2..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::EntryInsidePrunedPrefix {
            seq: 3,
            pruned_through_seq: 3
        })
    ));

    // 3. Sequence gap in retained suffix (missing seq 4) fails closed.
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[4..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::SequenceGap {
            expected_seq: 4,
            found_seq: 5
        })
    ));

    // 4. Local high-water pin ahead of verified head fails closed as rollback.
    let future_hw = JournalHighWater {
        seq: 7,
        entry_id: entries[5].id,
        chain_acc_hash: accs[5],
    };
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[3..],
            None,
            Some(&future_hw),
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::RollbackDetected { pinned_seq: 7, .. })
    ));

    // 5. Local high-water pin at seq 5 with mismatched chain_acc_hash fails closed.
    let tampered_hw = JournalHighWater {
        seq: 5,
        entry_id: entries[4].id,
        chain_acc_hash: [0xFF; DIGEST_BYTES],
    };
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[3..],
            None,
            Some(&tampered_hw),
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::RollbackDetected { pinned_seq: 5, .. })
    ));

    // 6. Valid retained suffix with matching high-water pin at seq 5 succeeds.
    let valid_hw = JournalHighWater {
        seq: 5,
        entry_id: entries[4].id,
        chain_acc_hash: accs[4],
    };
    let verified = verify_pruned_journal_continuity(
        &genesis,
        &[],
        &tombstone,
        &entries[3..],
        None,
        Some(&valid_hw),
        CheckpointTrustPolicy::TrustedQuorum,
        None,
    )
    .unwrap();
    assert_eq!(verified.head_seq, 6);
    assert_eq!(verified.verified_suffix_len, 3);
}
