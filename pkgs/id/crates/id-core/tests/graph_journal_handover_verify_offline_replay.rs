//! Defensive offline-replay verification tests for `id_core::graph::journal_handover::verify`.
//!
//! Covers witness-set handover chain equivocation, duplicate/epoch-gap injection,
//! retired-epoch checkpoint replay, `FullChainOnly` refusal on pruned prefixes,
//! and suffix-entry-inside-pruned-prefix tamper detection (`IDEA-0655`, `#6487`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry,
    JournalGenesis, JournalMode, JournalPayload, JournalScope, OpenedJournalCheckpoint,
    OpenedJournalEntry, OpenedJournalGenesis, WitnessAttestation, WriterSetSpec,
    advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    HandoverError, HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload,
    PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
    verify_checkpoint_against_chain, verify_checkpoint_at_epoch, verify_handover_chain,
    verify_pruned_journal_continuity,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

/// Witness-attestation preimage, reconstructed test-side: production keeps
/// `witness_preimage` `pub(crate)` (graph/journal.rs internal helpers), so
/// this suite rebuilds the wire preimage from the published domain separator
/// (`WITNESS_ATTESTATION_DOMAIN` in graph/journal.rs) and the checkpoint's
/// public `attestation_digest`.
fn witness_preimage(checkpoint_digest: &[u8; DIGEST_BYTES]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b"id/journal-witness/v1\0".len() + DIGEST_BYTES);
    out.extend_from_slice(b"id/journal-witness/v1\0");
    out.extend_from_slice(checkpoint_digest);
    out
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(3);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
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
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x24; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    };
    genesis
        .sign(graph_id(7), "test/genesis", "writer-0", writer)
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
            .sign(graph_id(7), "test/entry", "writer-0", writer)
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
    cp.sign(graph_id(7), "test/cp", "writer-0", writer).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_handover_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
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
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy,
        reason: reason.to_owned(),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn offline_replay_rejects_witness_set_equivocation_on_same_epoch() {
    let writer = key_from_seed(1);
    let w0a = key_from_seed(10);
    let w0b = key_from_seed(11);
    let w1a = key_from_seed(20);
    let w1b = key_from_seed(21);
    let w1c = key_from_seed(22);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1_a = policy_of(4, 2, &[&w1a, &w1b]);
    let p1_b = policy_of(4, 2, &[&w1a, &w1c]);

    let genesis = make_genesis(&writer, p0.clone(), "equivocation");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    let h01_a = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        &p0,
        &[&w0a, &w0b],
        p1_a,
        &[&w1a, &w1b],
        "rotation-a",
    );
    let h01_b = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        &p0,
        &[&w0a, &w0b],
        p1_b,
        &[&w1a, &w1c],
        "rotation-b",
    );

    let err = verify_handover_chain(&genesis, &[h01_a, h01_b]).unwrap_err();
    assert!(matches!(
        err,
        HandoverError::WitnessSetEquivocation { epoch: 0, .. }
    ));
}

#[test]
fn offline_replay_rejects_duplicate_handover_and_epoch_gap() {
    let writer = key_from_seed(2);
    let w0a = key_from_seed(12);
    let w0b = key_from_seed(13);
    let w1a = key_from_seed(23);
    let w1b = key_from_seed(24);
    let w2a = key_from_seed(33);
    let w2b = key_from_seed(34);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let p2 = policy_of(4, 2, &[&w2a, &w2b]);

    let genesis = make_genesis(&writer, p0.clone(), "dup-and-gap");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 8);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
        "rotate-0-1",
    );
    let dup_err = verify_handover_chain(&genesis, &[h01.clone(), h01.clone()]).unwrap_err();
    assert!(matches!(
        dup_err,
        HandoverError::DuplicateHandover { epoch: 0, .. }
    ));

    let h01_id = h01.handover_id().unwrap();
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01_id),
        &entries[5],
        accs[5],
        &p1,
        &[&w1a, &w1b],
        p2,
        &[&w2a, &w2b],
        "rotate-1-2",
    );
    // Supplying epoch 1->2 without 0->1 must fail closed as EpochGap.
    let gap_err = verify_handover_chain(&genesis, &[h12]).unwrap_err();
    assert!(matches!(
        gap_err,
        HandoverError::EpochGap {
            expected: 0,
            found: 1
        }
    ));
}

#[test]
fn offline_replay_rejects_retired_epoch_checkpoint_past_handover_seq() {
    let writer = key_from_seed(3);
    let w0a = key_from_seed(14);
    let w0b = key_from_seed(15);
    let w1a = key_from_seed(25);
    let w1b = key_from_seed(26);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);

    let genesis = make_genesis(&writer, p0.clone(), "stale-epoch");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 8);

    // Handover occurs at seq 4 (entries[3]).
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
        "retire-epoch-0",
    );
    let chain = verify_handover_chain(&genesis, &[h01]).unwrap();
    assert_eq!(chain.active_epoch, 1);
    assert_eq!(chain.handover_out_seq(0), Some(4));

    // Retired epoch 0 witnesses attest seq 6 (> handover_out_seq 4): must be refused.
    let stale_cp = make_checkpoint(&genesis, &writer, &entries[5], accs[5], &[&w0a, &w0b]);
    let err = verify_checkpoint_at_epoch(&stale_cp, &genesis, &chain, 0).unwrap_err();
    assert!(matches!(
        err,
        HandoverError::StaleWitnessEpoch {
            epoch: 0,
            attested_seq: 6,
            handover_out_seq: 4
        }
    ));

    // Current epoch 1 witnesses attesting seq 6 succeed via both targeted and chain verification.
    let fresh_cp = make_checkpoint(&genesis, &writer, &entries[5], accs[5], &[&w1a, &w1b]);
    verify_checkpoint_at_epoch(&fresh_cp, &genesis, &chain, 1).unwrap();
    assert_eq!(
        verify_checkpoint_against_chain(&fresh_cp, &genesis, &chain).unwrap(),
        1
    );
}

#[test]
fn offline_replay_rejects_cross_journal_handover_splice() {
    let writer = key_from_seed(4);
    let w0a = key_from_seed(16);
    let w0b = key_from_seed(17);
    let w1a = key_from_seed(27);
    let w1b = key_from_seed(28);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);

    let genesis_a = make_genesis(&writer, p0.clone(), "journal-alpha");
    let genesis_b = make_genesis(&writer, p0.clone(), "journal-beta");
    let (entries_b, accs_b) = build_strict_chain(&genesis_b, &writer, 4);

    let foreign_handover = make_handover(
        &genesis_b,
        0,
        None,
        &entries_b[2],
        accs_b[2],
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
        "foreign-rotation",
    );

    let err = verify_handover_chain(&genesis_a, &[foreign_handover]).unwrap_err();
    assert!(matches!(err, HandoverError::JournalMismatch { .. }));
}

#[test]
fn offline_replay_full_chain_only_refuses_pruned_prefix_while_trusted_quorum_accepts() {
    let writer = key_from_seed(5);
    let w0a = key_from_seed(18);
    let w0b = key_from_seed(19);
    let w1a = key_from_seed(29);
    let w1b = key_from_seed(30);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);

    let genesis = make_genesis(&writer, p0.clone(), "prune-policy");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 8);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
        "rotate-before-prune",
    );
    let cp4 = make_checkpoint(&genesis, &writer, &entries[3], accs[3], &[&w1a, &w1b]);
    let prune_payload = PrefixPrunePayload::from_checkpoint(
        &cp4,
        1,
        &p1,
        None,
        Some([0xCD; 32]),
        "prune-prefix-through-4",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 1, &p1, &[&w1a, &w1b]).unwrap();

    // FullChainOnly must fail closed on a pruned journal prefix.
    let err = verify_pruned_journal_continuity(
        &genesis,
        &[h01.clone()],
        &tombstone,
        &entries[4..],
        Some(&cp4),
        None,
        CheckpointTrustPolicy::FullChainOnly,
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        HandoverError::TrustPolicyRefusesPrunedPrefix {
            pruned_through_seq: 4
        }
    ));

    // TrustedQuorum verifies the tombstone and folds the retained suffix 5..=8.
    let verified = verify_pruned_journal_continuity(
        &genesis,
        &[h01],
        &tombstone,
        &entries[4..],
        Some(&cp4),
        None,
        CheckpointTrustPolicy::TrustedQuorum,
        None,
    )
    .unwrap();
    assert_eq!(verified.pruned_through_seq, 4);
    assert_eq!(verified.retained_from_seq, 5);
    assert_eq!(verified.head_seq, 8);
    assert_eq!(verified.verified_suffix_len, 4);
    assert_eq!(verified.head_chain_acc_hash, accs[7]);
}

#[test]
fn offline_replay_rejects_suffix_entry_inside_pruned_prefix() {
    let writer = key_from_seed(6);
    let w0a = key_from_seed(31);
    let w0b = key_from_seed(32);

    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, p0.clone(), "suffix-overlap");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 7);

    let cp4 = make_checkpoint(&genesis, &writer, &entries[3], accs[3], &[&w0a, &w0b]);
    let prune_payload =
        PrefixPrunePayload::from_checkpoint(&cp4, 0, &p0, None, None, "prune-4").unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[&w0a, &w0b]).unwrap();

    // Supplying entries[3..] includes seq 4, which lies inside pruned prefix <= 4.
    let err = verify_pruned_journal_continuity(
        &genesis,
        &[],
        &tombstone,
        &entries[3..],
        Some(&cp4),
        None,
        CheckpointTrustPolicy::TrustedQuorum,
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        HandoverError::EntryInsidePrunedPrefix {
            seq: 4,
            pruned_through_seq: 4
        }
    ));

    // Verify anchor entry ID helper consistency against unused import warning.
    let _: EnvelopeId = entries[3].id;
}
