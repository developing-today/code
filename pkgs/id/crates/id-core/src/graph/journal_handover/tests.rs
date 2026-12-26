//! Unit, adversarial, mutation-killer (`MH-01..MH-19`), and `proptest!` suites
//! for [`super`].

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use curve25519_dalek::constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::{EnvelopeId, LogicalGraphId};

use super::super::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, WitnessAttestation,
    WriterSetSpec, advance_chain_acc, fold_strict_chain, genesis_chain_acc, witness_preimage,
};
use super::*;

fn env_proptest_config(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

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
    mode: JournalMode,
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
        mode,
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
        reason: format!("rotate epoch {from_epoch} -> {}", from_epoch + 1),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn domain_tags_are_nul_terminated_and_pairwise_distinct() {
    let tags: [&[u8]; 7] = [
        HANDOVER_OUTGOING_SIGNING_DOMAIN,
        HANDOVER_INCOMING_SIGNING_DOMAIN,
        PRUNE_TOMBSTONE_SIGNING_DOMAIN,
        HANDOVER_ID_DIGEST_DOMAIN,
        PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN,
        HANDOVER_POLICY_DIGEST_DOMAIN,
        HANDOVER_ANCHOR_DIGEST_DOMAIN,
    ];
    let mut set = BTreeSet::new();
    for tag in tags {
        assert_eq!(tag.last(), Some(&0u8));
        assert!(set.insert(tag));
    }
    assert_eq!(set.len(), 7);
}

#[test]
fn multi_epoch_handover_and_pruned_continuity_roundtrip() {
    let writer = key_from_seed(1);
    let w0a = key_from_seed(10);
    let w0b = key_from_seed(11);
    let w1a = key_from_seed(20);
    let w1b = key_from_seed(21);
    let w2a = key_from_seed(30);
    let w2b = key_from_seed(31);

    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let p2 = policy_of(5, 2, &[&w2a, &w2b]);

    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "multi-epoch");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 12);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h01_id = h01.handover_id().unwrap();
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01_id),
        &entries[7],
        accs[7],
        None,
        &p1,
        &[&w1a, &w1b],
        p2.clone(),
        &[&w2a, &w2b],
    );

    // CBOR roundtrip + ID determinism.
    let h01_bytes = h01.to_canonical_cbor().unwrap();
    let h01_dec = WitnessHandoverCheckpoint::decode_canonical(&h01_bytes).unwrap();
    assert_eq!(h01_dec, h01);
    assert_eq!(h01_dec.handover_id().unwrap(), h01_id);

    let chain = verify_handover_chain(&genesis, &[h01.clone(), h12.clone()]).unwrap();
    assert_eq!(chain.active_epoch, 2);
    assert_eq!(chain.active_policy, p2);
    assert_eq!(chain.handover_out_seq(0), Some(4));
    assert_eq!(chain.handover_out_seq(1), Some(8));

    // Anchor checkpoint at seq 8 attested by epoch 2 witnesses.
    let cp8 = make_checkpoint(&genesis, &writer, &entries[7], accs[7], None, &[&w2a, &w2b]);
    verify_checkpoint_at_epoch(&cp8, &genesis, &chain, 2).unwrap();
    assert_eq!(
        verify_checkpoint_against_chain(&cp8, &genesis, &chain).unwrap(),
        2
    );

    let prune_payload = PrefixPrunePayload::from_checkpoint(
        &cp8,
        2,
        &p2,
        None,
        Some([0xAB; 32]),
        "compact pre-year-2 entries",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 2, &p2, &[&w2a, &w2b]).unwrap();
    let tomb_bytes = tombstone.to_canonical_cbor().unwrap();
    assert_eq!(
        PrefixPruneTombstone::decode_canonical(&tomb_bytes).unwrap(),
        tombstone
    );

    let hw = JournalHighWater {
        seq: 10,
        entry_id: entries[9].id,
        chain_acc_hash: accs[9],
    };
    let verified = verify_pruned_journal_continuity(
        &genesis,
        &[h01, h12],
        &tombstone,
        &entries[8..],
        Some(&cp8),
        Some(&hw),
        CheckpointTrustPolicy::TrustedQuorum,
        None,
    )
    .unwrap();
    assert_eq!(verified.active_witness_epoch, 2);
    assert_eq!(verified.pruned_through_seq, 8);
    assert_eq!(verified.retained_from_seq, 9);
    assert_eq!(verified.head_seq, 12);
    assert_eq!(verified.head_entry_id, entries[11].id);
    assert_eq!(verified.head_chain_acc_hash, accs[11]);
    assert_eq!(verified.verified_suffix_len, 4);
}

// MH-01: epoch jump / regression rejected.
#[test]
fn rejects_epoch_jump_and_regression() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh01");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 3);

    let jump = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 2,
        prev_handover_id: None,
        anchor_seq: 1,
        anchor_entry_id: entries[0].id,
        anchor_chain_acc_hash: accs[0],
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(&p0).unwrap(),
        next_policy: p1.clone(),
        reason: "skip epoch".to_owned(),
    };
    assert!(matches!(
        jump.validate(),
        Err(HandoverError::InvalidField {
            field: "to_epoch",
            ..
        })
    ));

    let regress = WitnessHandoverPayload {
        from_epoch: 2,
        to_epoch: 1,
        prev_handover_id: Some(HandoverId::new([1u8; 32])),
        ..jump
    };
    assert!(matches!(
        regress.validate(),
        Err(HandoverError::InvalidField {
            field: "to_epoch",
            ..
        })
    ));

    // Also test epoch gap in verify_handover_chain (starting at from_epoch=1 without 0->1).
    let h12 = make_handover(
        &genesis,
        1,
        Some(HandoverId::new([9u8; 32])),
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1],
    );
    assert!(matches!(
        verify_handover_chain(&genesis, &[h12]),
        Err(HandoverError::EpochGap {
            expected: 0,
            found: 1
        })
    ));
}

// MH-02: epoch 0 with prev_handover_id and epoch > 0 without prev_handover_id rejected.
#[test]
fn rejects_epoch0_with_prev_handover_id_and_epoch1_without() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh02");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let bad_e0 = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: Some(HandoverId::new([7u8; 32])),
        anchor_seq: 1,
        anchor_entry_id: entries[0].id,
        anchor_chain_acc_hash: accs[0],
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(&p0).unwrap(),
        next_policy: p1,
        reason: "bad e0".to_owned(),
    };
    assert!(matches!(
        bad_e0.validate(),
        Err(HandoverError::BrokenHandoverChain { epoch: 0, .. })
    ));

    let bad_e1 = WitnessHandoverPayload {
        from_epoch: 1,
        to_epoch: 2,
        prev_handover_id: None,
        ..bad_e0
    };
    assert!(matches!(
        bad_e1.validate(),
        Err(HandoverError::BrokenHandoverChain { epoch: 1, .. })
    ));
}

// MH-03: rotation to quorum_m == 0 rejected.
#[test]
fn rejects_rotation_to_quorum_zero_policy() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let p0 = policy_of(5, 1, &[&w0]);
    let p_zero = policy_of(5, 0, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh03");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: None,
        anchor_seq: 1,
        anchor_entry_id: entries[0].id,
        anchor_chain_acc_hash: accs[0],
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(&p0).unwrap(),
        next_policy: p_zero,
        reason: "drop quorum to 0".to_owned(),
    };
    assert!(matches!(
        payload.validate(),
        Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0
        })
    ));
}

// MH-04: handover or prune from quorum_m == 0 genesis rejected.
#[test]
fn rejects_handover_or_prune_from_quorum_zero_genesis() {
    let writer = key_from_seed(1);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 0, &[]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh04");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    // Empty handover chain is valid for quorum-0 genesis,
    let chain = verify_handover_chain(&genesis, &[]).unwrap();
    assert_eq!(chain.active_epoch, 0);

    // But attempting an actual handover fails closed with InsufficientQuorum.
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: None,
        anchor_seq: 1,
        anchor_entry_id: entries[0].id,
        anchor_chain_acc_hash: accs[0],
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(&p0).unwrap(),
        next_policy: p1,
        reason: "boot from quorum 0".to_owned(),
    };
    assert!(matches!(
        WitnessHandoverCheckpoint::sign(payload, &p0, &[], &[&w1]),
        Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0
        })
    ));

    // Prune tombstone under quorum-0 policy also fails closed.
    let prune_payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        1,
        entries[0].id,
        accs[0],
        0,
        &p0,
        None,
        None,
        "prune quorum 0",
    )
    .unwrap();
    assert!(matches!(
        PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[]),
        Err(HandoverError::InsufficientQuorum {
            required: 1,
            verified: 0
        })
    ));
}

// MH-05: mismatched prev_policy_digest rejected.
#[test]
fn rejects_mismatched_prev_policy_digest() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh05");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let mut payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: None,
        anchor_seq: 1,
        anchor_entry_id: entries[0].id,
        anchor_chain_acc_hash: accs[0],
        anchor_checkpoint_id: None,
        prev_policy_digest: [0xEE; 32],
        next_policy: p1,
        reason: "wrong digest".to_owned(),
    };
    assert!(matches!(
        WitnessHandoverCheckpoint::sign(payload.clone(), &p0, &[&w0], &[&w1]),
        Err(HandoverError::PolicyDigestMismatch { epoch: 0 })
    ));

    // Also forge valid sigs with wrong prev_policy_digest and test verify_against_policy directly.
    payload.prev_policy_digest = [0xEE; 32];
    let cbor = payload.to_canonical_cbor().unwrap();
    let prev_sigs = sign_with_witnesses(
        HANDOVER_OUTGOING_SIGNING_DOMAIN,
        &cbor,
        &[&w0],
        "prev_epoch_sigs",
    )
    .unwrap();
    let next_sigs = sign_with_witnesses(
        HANDOVER_INCOMING_SIGNING_DOMAIN,
        &cbor,
        &[&w1],
        "next_epoch_sigs",
    )
    .unwrap();
    let forged = WitnessHandoverCheckpoint {
        payload,
        prev_epoch_sigs: prev_sigs,
        next_epoch_sigs: next_sigs,
    };
    assert!(matches!(
        forged.verify_against_policy(&p0),
        Err(HandoverError::PolicyDigestMismatch { epoch: 0 })
    ));
}

// MH-06: outgoing witness signature replayed as incoming ack rejected on overlapping witness set.
#[test]
fn rejects_outgoing_sig_replayed_as_incoming_ack() {
    let writer = key_from_seed(1);
    let shared_w = key_from_seed(2);
    let p0 = policy_of(5, 1, &[&shared_w]);
    let p1 = policy_of(10, 1, &[&shared_w]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh06");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let mut handover = make_handover(
        &genesis,
        0,
        None,
        &entries[0],
        accs[0],
        None,
        &p0,
        &[&shared_w],
        p1,
        &[&shared_w],
    );
    // Replay outgoing sig directly into next_epoch_sigs!
    handover.next_epoch_sigs = handover.prev_epoch_sigs.clone();
    assert!(matches!(
        handover.verify_against_policy(&p0),
        Err(HandoverError::InvalidSignature {
            field: "next_epoch_sigs",
            index: 0
        })
    ));
}

// MH-07: insufficient incoming witness quorum rejected.
#[test]
fn rejects_insufficient_incoming_witness_quorum() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1a = key_from_seed(3);
    let w1b = key_from_seed(4);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh07");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let mut handover = make_handover(
        &genesis,
        0,
        None,
        &entries[0],
        accs[0],
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1a, &w1b],
    );
    handover.next_epoch_sigs.truncate(1);
    assert!(matches!(
        handover.verify_against_policy(&p0),
        Err(HandoverError::InsufficientQuorum {
            required: 2,
            verified: 1
        })
    ));
}

// MH-08: duplicate witness signer cannot reach quorum.
#[test]
fn rejects_duplicate_witness_signer_reaching_quorum() {
    let writer = key_from_seed(1);
    let w0a = key_from_seed(2);
    let w0b = key_from_seed(3);
    let w1 = key_from_seed(4);
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh08");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

    let mut handover = make_handover(
        &genesis,
        0,
        None,
        &entries[0],
        accs[0],
        None,
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1],
    );
    handover.prev_epoch_sigs[1] = handover.prev_epoch_sigs[0];
    assert!(matches!(
        handover.verify_against_policy(&p0),
        Err(HandoverError::DuplicateWitness)
    ));
}

// MH-09: all 8 EIGHT_TORSION and mixed-order keys rejected everywhere.
#[test]
fn rejects_all_eight_torsion_and_mixed_order_keys_everywhere() {
    for point in &EIGHT_TORSION {
        let compressed = point.compress().to_bytes();
        assert!(matches!(
            verify_handover_public_key(&compressed, "test"),
            Err(HandoverError::WeakKey { field: "test" })
        ));
    }
    // Mixed-order key: prime-order basepoint + order-8 torsion point.
    let mixed = (ED25519_BASEPOINT_POINT + EIGHT_TORSION[1])
        .compress()
        .to_bytes();
    assert!(matches!(
        verify_handover_public_key(&mixed, "mixed"),
        Err(HandoverError::WeakKey { field: "mixed" })
    ));
    let mut weak_set = BTreeSet::new();
    weak_set.insert(EIGHT_TORSION[0].compress().to_bytes());
    let weak_policy = JournalCheckpointPolicy {
        max_entries: 5,
        quorum_m: 1,
        witness_keys: weak_set,
    };
    assert!(matches!(
        policy_digest(&weak_policy),
        Err(HandoverError::WeakKey { .. })
    ));
}

// MH-10: slice-wide witness-set equivocation detected canonically.
#[test]
fn detects_witness_set_equivocation_canonically() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1a = key_from_seed(3);
    let w1b = key_from_seed(4);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1_a = policy_of(5, 1, &[&w1a]);
    let p1_b = policy_of(5, 1, &[&w1b]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh10");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 3);

    let h_a = make_handover(
        &genesis,
        0,
        None,
        &entries[0],
        accs[0],
        None,
        &p0,
        &[&w0],
        p1_a,
        &[&w1a],
    );
    let h_b = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w0],
        p1_b,
        &[&w1b],
    );

    let err_ab = verify_handover_chain(&genesis, &[h_a.clone(), h_b.clone()]).unwrap_err();
    let err_ba = verify_handover_chain(&genesis, &[h_b, h_a.clone()]).unwrap_err();
    assert_eq!(err_ab, err_ba);
    assert!(matches!(
        err_ab,
        HandoverError::WitnessSetEquivocation { epoch: 0, handover_a, handover_b } if handover_a < handover_b
    ));

    // Identical duplicate handover -> DuplicateHandover.
    assert!(matches!(
        verify_handover_chain(&genesis, &[h_a.clone(), h_a]),
        Err(HandoverError::DuplicateHandover { epoch: 0, .. })
    ));
}

// MH-11: non-monotonic handover anchor_seq rejected.
#[test]
fn rejects_non_monotonic_handover_anchor_seq() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let w2 = key_from_seed(4);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let p2 = policy_of(5, 1, &[&w2]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh11");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 5);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0],
        p1.clone(),
        &[&w1],
    );
    let h12_regress = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[1],
        accs[1],
        None,
        &p1,
        &[&w1],
        p2,
        &[&w2],
    );
    assert!(matches!(
        verify_handover_chain(&genesis, &[h01, h12_regress]),
        Err(HandoverError::NonMonotonicSeq {
            prev_seq: 4,
            found_seq: 2
        })
    ));
}

// MH-12: invalid prune boundary (gap or overlap) rejected.
#[test]
fn rejects_invalid_prune_boundary_gap_or_overlap() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let p0 = policy_of(5, 1, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh12");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 3);

    let mut payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        2,
        entries[1].id,
        accs[1],
        0,
        &p0,
        None,
        None,
        "bad boundary",
    )
    .unwrap();
    payload.retained_from_seq = 4; // gap
    assert!(matches!(
        payload.validate(),
        Err(HandoverError::InvalidPruneBoundary {
            pruned_through_seq: 2,
            retained_from_seq: 4
        })
    ));
    payload.retained_from_seq = 2; // overlap
    assert!(matches!(
        payload.validate(),
        Err(HandoverError::InvalidPruneBoundary {
            pruned_through_seq: 2,
            retained_from_seq: 2
        })
    ));
}

// MH-13: retired witness epoch signing prune or checkpoint past handover_out_seq rejected.
#[test]
fn rejects_stale_retired_epoch_signing_prune_past_handover() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh13");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 8);

    // Handover 0 -> 1 anchored at seq 3. Epoch 0 is retired after seq 3!
    let h01 = make_handover(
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
    );
    let chain = verify_handover_chain(&genesis, std::slice::from_ref(&h01)).unwrap();

    // Epoch 0 tries to sign a checkpoint at seq 5 (> 3) -> StaleWitnessEpoch!
    let stale_cp = make_checkpoint(&genesis, &writer, &entries[4], accs[4], None, &[&w0]);
    assert!(matches!(
        verify_checkpoint_at_epoch(&stale_cp, &genesis, &chain, 0),
        Err(HandoverError::StaleWitnessEpoch {
            epoch: 0,
            attested_seq: 5,
            handover_out_seq: 3
        })
    ));

    // Epoch 0 tries to sign a prune tombstone at seq 5 (> 3) -> StaleWitnessEpoch!
    let stale_payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        5,
        entries[4].id,
        accs[4],
        0,
        &p0,
        None,
        None,
        "stale epoch prune",
    )
    .unwrap();
    let stale_tombstone = PrefixPruneTombstone::sign(stale_payload, 0, &p0, &[&w0]).unwrap();
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[h01],
            &stale_tombstone,
            &entries[5..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::StaleWitnessEpoch {
            epoch: 0,
            attested_seq: 5,
            handover_out_seq: 3
        })
    ));
}

// MH-14: FullChainOnly refuses pruned prefix fail-closed.
#[test]
fn full_chain_only_refuses_pruned_prefix() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let p0 = policy_of(5, 1, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh14");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 4);

    let payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        2,
        entries[1].id,
        accs[1],
        0,
        &p0,
        None,
        None,
        "prune",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(payload, 0, &p0, &[&w0]).unwrap();

    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[2..],
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
            None,
        ),
        Err(HandoverError::TrustPolicyRefusesPrunedPrefix {
            pruned_through_seq: 2
        })
    ));
}

// MH-15: unanchored suffix entry & sequence gap rejected.
#[test]
fn rejects_unanchored_suffix_and_sequence_gaps() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let p0 = policy_of(5, 1, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh15");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    let payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        2,
        entries[1].id,
        accs[1],
        0,
        &p0,
        None,
        None,
        "prune",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(payload, 0, &p0, &[&w0]).unwrap();

    // Gap: drop seq 3 (`entries[2]`).
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &entries[3..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::SequenceGap {
            expected_seq: 3,
            found_seq: 4
        })
    ));

    // Unanchored: seq 3 pointing to wrong prev (entries[0].id instead of entries[1].id).
    let unanchored_entry = JournalEntry {
        journal_id: genesis.id,
        seq: 3,
        prev: vec![entries[0].id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(99)).unwrap()),
    }
    .sign(graph_id(1), "test/entry", "writer-0", &writer)
    .unwrap();
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tombstone,
            &[unanchored_entry],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::UnanchoredSuffixEntry { seq: 3, .. })
    ));
}

// MH-16: tampered handover or tombstone chain_acc_hash rejected.
#[test]
fn rejects_tampered_handover_or_tombstone_chain_acc_hash() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh16");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);

    // Prune at seq 2; handover at seq 4 carries tampered chain_acc_hash!
    let mut bad_acc = accs[3];
    bad_acc[0] ^= 0xFF;
    let h01_tampered = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        bad_acc,
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1],
    );
    let prune_payload = PrefixPrunePayload::from_anchor(
        genesis.id,
        2,
        entries[1].id,
        accs[1],
        0,
        &p0,
        None,
        None,
        "prune before tampered handover",
    )
    .unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[&w0]).unwrap();
    assert!(matches!(
        verify_pruned_journal_continuity(
            &genesis,
            &[h01_tampered],
            &tombstone,
            &entries[2..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ),
        Err(HandoverError::AnchorMismatch { seq: 4, .. })
    ));
}

#[test]
fn closed_cbor_rejects_unknown_fields_null_optionals_and_trailing_bytes() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(2);
    let w1 = key_from_seed(3);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "cbor-closed");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 2);
    let h = make_handover(
        &genesis,
        0,
        None,
        &entries[0],
        accs[0],
        None,
        &p0,
        &[&w0],
        p1,
        &[&w1],
    );

    let mut bytes = h.to_canonical_cbor().unwrap();
    bytes.push(0x00);
    assert!(matches!(
        WitnessHandoverCheckpoint::decode_canonical(&bytes),
        Err(HandoverError::Cbor(_))
    ));

    // Inject unknown field into payload CBOR.
    let Value::Map(mut pairs) = decode_canonical(&h.payload.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected map");
    };
    pairs.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    let bad_cbor = encode_canonical(&Value::Map(pairs)).unwrap();
    assert!(matches!(
        WitnessHandoverPayload::decode_canonical(&bad_cbor),
        Err(HandoverError::UnknownField { .. })
    ));

    // Inject explicit null for optional prev_handover_id.
    let Value::Map(mut pairs2) = decode_canonical(&h.payload.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected map");
    };
    pairs2.push((Value::Text("prev_handover_id".to_owned()), Value::Null));
    let null_cbor = encode_canonical(&Value::Map(pairs2)).unwrap();
    assert!(matches!(
        WitnessHandoverPayload::decode_canonical(&null_cbor),
        Err(HandoverError::InvalidField {
            field: "prev_handover_id",
            ..
        })
    ));
}

#[test]
fn rejects_local_high_water_rollback_on_pruned_continuity() {
    // Kills MH-17 (verify.rs:676-689, 736-748, 760-776) without mutual masking.
    let writer = key_from_seed(101);
    let w0 = key_from_seed(102);
    let p0 = policy_of(5, 1, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh17");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);
    let cp2 = make_checkpoint(&genesis, &writer, &entries[1], accs[1], None, &[&w0]);
    let tomb_payload =
        PrefixPrunePayload::from_checkpoint(&cp2, 0, &p0, None, None, "prune at 2").unwrap();
    let tomb = PrefixPruneTombstone::sign(tomb_payload, 0, &p0, &[&w0]).unwrap();
    let suffix = &entries[2..];

    let check_rollback = |hw: JournalHighWater, exp_seq: u64, needle: &str| {
        let err = verify_pruned_journal_continuity(
            &genesis,
            &[],
            &tomb,
            suffix,
            Some(&cp2),
            Some(&hw),
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        )
        .unwrap_err();
        match err {
            HandoverError::RollbackDetected { pinned_seq, detail } => {
                assert_eq!(pinned_seq, exp_seq);
                assert!(detail.contains(needle), "unexpected detail: {detail}");
            }
            other => panic!("expected RollbackDetected({exp_seq}, {needle}), got {other:?}"),
        }
    };

    // Subcase 1: hw.seq > head_seq (7 > 6) -> cur_seq < hw.seq branch.
    check_rollback(
        JournalHighWater {
            seq: 7,
            entry_id: entries[5].id,
            chain_acc_hash: accs[5],
        },
        7,
        "behind locally pinned high-water",
    );
    // Subcases 2a & 2b: wrong entry_id or chain_acc_hash at pruned_through_seq == 2.
    check_rollback(
        JournalHighWater {
            seq: 2,
            entry_id: entries[0].id,
            chain_acc_hash: accs[1],
        },
        2,
        "tombstone anchor",
    );
    let mut bad_acc_2 = accs[1];
    bad_acc_2[0] ^= 0xFF;
    check_rollback(
        JournalHighWater {
            seq: 2,
            entry_id: entries[1].id,
            chain_acc_hash: bad_acc_2,
        },
        2,
        "tombstone anchor",
    );
    // Subcases 3a & 3b: wrong entry_id or chain_acc_hash on retained suffix at seq == 4.
    check_rollback(
        JournalHighWater {
            seq: 4,
            entry_id: entries[2].id,
            chain_acc_hash: accs[3],
        },
        4,
        "retained suffix entry",
    );
    let mut bad_acc_4 = accs[3];
    bad_acc_4[0] ^= 0xFF;
    check_rollback(
        JournalHighWater {
            seq: 4,
            entry_id: entries[3].id,
            chain_acc_hash: bad_acc_4,
        },
        4,
        "retained suffix entry",
    );
}

#[test]
fn rejects_mismatched_anchor_checkpoint_fields_digest_or_id() {
    // Kills MH-18 (all 5 clauses at verify.rs:598-614 in strict 1-variable isolation).
    fn sign_custom_cp(
        genesis: &OpenedJournalGenesis,
        writer: &SigningKey,
        checkpoint_seq: u64,
        entry_id: EnvelopeId,
        chain_acc_hash: [u8; DIGEST_BYTES],
        graph_seed: u8,
        witnesses: &[&SigningKey],
    ) -> OpenedJournalCheckpoint {
        let mut cp = JournalCheckpoint {
            journal_id: genesis.id,
            checkpoint_seq,
            entry_id,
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
        cp.sign(graph_id(graph_seed), "test/cp", "writer-0", writer)
            .unwrap()
    }

    let writer = key_from_seed(111);
    let w0 = key_from_seed(112);
    let p0 = policy_of(5, 1, &[&w0]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh18");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 5);
    let suffix = &entries[2..];

    let build_tomb = |cp: &OpenedJournalCheckpoint| {
        PrefixPruneTombstone::sign(
            PrefixPrunePayload {
                v: JOURNAL_HANDOVER_WIRE_VERSION,
                journal_id: genesis.id,
                pruned_through_seq: 2,
                retained_from_seq: 3,
                anchor_entry_id: entries[1].id,
                anchor_chain_acc_hash: accs[1],
                anchor_checkpoint_digest: cp.checkpoint.attestation_digest(),
                anchor_checkpoint_id: None,
                witness_epoch: 0,
                witness_policy_digest: policy_digest(&p0).unwrap(),
                prev_tombstone_id: None,
                cold_archive_digest: None,
                reason: "isolated mh18 check".to_owned(),
            },
            0,
            &p0,
            &[&w0],
        )
        .unwrap()
    };
    let assert_cp_mismatch = |tomb: &PrefixPruneTombstone, cp: &OpenedJournalCheckpoint| {
        verify_pruned_journal_continuity(
            &genesis,
            &[],
            tomb,
            suffix,
            Some(cp),
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        )
        .unwrap_err()
    };

    // Clauses 1..=3: checkpoint_seq, entry_id, chain_acc_hash isolated with matching digest.
    let mut bad_acc = accs[1];
    bad_acc[0] ^= 0x5A;
    for cp_bad in [
        sign_custom_cp(&genesis, &writer, 3, entries[1].id, accs[1], 1, &[&w0]),
        sign_custom_cp(&genesis, &writer, 2, entries[0].id, accs[1], 1, &[&w0]),
        sign_custom_cp(&genesis, &writer, 2, entries[1].id, bad_acc, 1, &[&w0]),
    ] {
        let tomb = build_tomb(&cp_bad);
        assert!(matches!(
            assert_cp_mismatch(&tomb, &cp_bad),
            HandoverError::CheckpointAnchorMismatch { .. }
        ));
    }

    // Clause 4 (attestation_digest ONLY): valid cp_good vs from_anchor tombstone digest.
    let cp_good = sign_custom_cp(&genesis, &writer, 2, entries[1].id, accs[1], 1, &[&w0]);
    let tomb_anchor = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            2,
            entries[1].id,
            accs[1],
            0,
            &p0,
            None,
            None,
            "anchor-only digest",
        )
        .unwrap(),
        0,
        &p0,
        &[&w0],
    )
    .unwrap();
    assert!(matches!(
        assert_cp_mismatch(&tomb_anchor, &cp_good),
        HandoverError::CheckpointAnchorMismatch { .. }
    ));

    // Clause 5 (anchor_checkpoint_id ONLY): identical payload/digest, distinct envelope ID.
    let cp_alt = sign_custom_cp(&genesis, &writer, 2, entries[1].id, accs[1], 9, &[&w0]);
    assert_eq!(
        cp_good.checkpoint.attestation_digest(),
        cp_alt.checkpoint.attestation_digest()
    );
    assert_ne!(cp_good.id, cp_alt.id);
    let tomb_with_id = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp_good, 0, &p0, None, None, "bound cp id").unwrap(),
        0,
        &p0,
        &[&w0],
    )
    .unwrap();
    match assert_cp_mismatch(&tomb_with_id, &cp_alt) {
        HandoverError::CheckpointAnchorMismatch { detail } => {
            assert!(
                detail.contains("envelope ID"),
                "unexpected detail: {detail}"
            );
        }
        other => panic!("expected CheckpointAnchorMismatch on envelope ID, got {other:?}"),
    }
}

#[test]
fn rejects_handover_at_pruned_through_seq_disagreeing_with_tombstone() {
    // Kills MH-19 (both clauses at verify.rs:583-592).
    let writer = key_from_seed(121);
    let w0 = key_from_seed(122);
    let w1 = key_from_seed(123);
    let p0 = policy_of(5, 1, &[&w0]);
    let p1 = policy_of(5, 1, &[&w1]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "mh19");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 6);
    let tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            2,
            entries[1].id,
            accs[1],
            1,
            &p1,
            None,
            None,
            "prune at 2",
        )
        .unwrap(),
        1,
        &p1,
        &[&w1],
    )
    .unwrap();

    let mut bad_acc = accs[1];
    bad_acc[0] ^= 0xAA;
    for (anchor_entry_id, anchor_chain_acc_hash) in
        [(entries[0].id, accs[1]), (entries[1].id, bad_acc)]
    {
        let bad_h = WitnessHandoverCheckpoint::sign(
            WitnessHandoverPayload {
                v: JOURNAL_HANDOVER_WIRE_VERSION,
                journal_id: genesis.id,
                from_epoch: 0,
                to_epoch: 1,
                prev_handover_id: None,
                anchor_seq: 2,
                anchor_entry_id,
                anchor_chain_acc_hash,
                anchor_checkpoint_id: None,
                prev_policy_digest: policy_digest(&p0).unwrap(),
                next_policy: p1.clone(),
                reason: "disagreeing handover anchor".to_owned(),
            },
            &p0,
            &[&w0],
            &[&w1],
        )
        .unwrap();
        assert!(matches!(
            verify_pruned_journal_continuity(
                &genesis,
                &[bad_h],
                &tomb,
                &entries[2..],
                None,
                None,
                CheckpointTrustPolicy::TrustedQuorum,
                None,
            ),
            Err(HandoverError::AnchorMismatch { seq: 2, .. })
        ));
    }
}

#[test]
fn rejects_unsorted_handover_and_tombstone_sigs_on_wire() {
    // Kills codec.rs:300 (prev/next_epoch_sigs), codec.rs:378 (witness_sigs), and witness_keys.
    fn reverse_map_array_field(bytes: &[u8], field: &str) -> Vec<u8> {
        let Value::Map(mut pairs) = decode_canonical(bytes).unwrap() else {
            panic!("expected CBOR map");
        };
        for (k, v) in &mut pairs {
            if matches!(k, Value::Text(s) if s == field) {
                let Value::Array(items) = v else {
                    panic!("expected array for {field}");
                };
                assert!(items.len() >= 2);
                items.reverse();
            }
        }
        encode_canonical(&Value::Map(pairs)).unwrap()
    }

    let writer = key_from_seed(131);
    let w0a = key_from_seed(132);
    let w0b = key_from_seed(133);
    let w1a = key_from_seed(134);
    let w1b = key_from_seed(135);
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "wire-sort");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 3);
    let h = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h_cbor = h.to_canonical_cbor().unwrap();

    for field in ["prev_epoch_sigs", "next_epoch_sigs"] {
        let bad = reverse_map_array_field(&h_cbor, field);
        assert!(matches!(
            WitnessHandoverCheckpoint::decode_canonical(&bad),
            Err(HandoverError::InvalidField { field: f, .. }) if f == field
        ));
    }

    let tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            2,
            entries[1].id,
            accs[1],
            1,
            &p1,
            None,
            None,
            "2-of-2 prune",
        )
        .unwrap(),
        1,
        &p1,
        &[&w1a, &w1b],
    )
    .unwrap();
    let bad_tomb = reverse_map_array_field(&tomb.to_canonical_cbor().unwrap(), "witness_sigs");
    assert!(matches!(
        PrefixPruneTombstone::decode_canonical(&bad_tomb),
        Err(HandoverError::InvalidField {
            field: "witness_sigs",
            ..
        })
    ));

    // Also reverse witness_keys inside next_policy of payload CBOR.
    let Value::Map(mut payload_pairs) =
        decode_canonical(&h.payload.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected payload map");
    };
    for (k, v) in &mut payload_pairs {
        if matches!(k, Value::Text(s) if s == "next_policy")
            && let Value::Map(pol_pairs) = v
        {
            for (pk, pv) in pol_pairs {
                if matches!(pk, Value::Text(s) if s == "witness_keys")
                    && let Value::Array(keys) = pv
                {
                    assert!(keys.len() >= 2);
                    keys.reverse();
                }
            }
        }
    }
    let bad_keys_cbor = encode_canonical(&Value::Map(payload_pairs)).unwrap();
    assert!(matches!(
        WitnessHandoverPayload::decode_canonical(&bad_keys_cbor),
        Err(HandoverError::InvalidField {
            field: "witness_keys",
            ..
        })
    ));
}

proptest! {
    #![proptest_config(env_proptest_config(32))]

    // Property 1: canonical CBOR roundtrip, ID determinism, and bitflip/trailing rejection.
    #[test]
    fn prop_handover_cbor_roundtrip_and_id_determinism(
        anchor_seq in 1usize..=20usize,
        flip_idx in 0usize..64usize,
    ) {
        let writer = key_from_seed(1);
        let w0 = key_from_seed(2);
        let w1 = key_from_seed(3);
        let p0 = policy_of(10, 1, &[&w0]);
        let p1 = policy_of(10, 1, &[&w1]);
        let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "prop1");
        let (entries, accs) = build_strict_chain(&genesis, &writer, anchor_seq);
        let idx = anchor_seq - 1;
        let h = make_handover(
            &genesis, 0, None, &entries[idx], accs[idx], None, &p0, &[&w0], p1.clone(), &[&w1],
        );
        let cbor = h.to_canonical_cbor().unwrap();
        let dec = WitnessHandoverCheckpoint::decode_canonical(&cbor).unwrap();
        prop_assert_eq!(&dec, &h);
        prop_assert_eq!(dec.handover_id().unwrap(), h.handover_id().unwrap());

        let mut trailing = cbor.clone();
        trailing.push(0xAA);
        prop_assert!(WitnessHandoverCheckpoint::decode_canonical(&trailing).is_err());

        let mut flipped = cbor;
        let pos = flip_idx % flipped.len();
        flipped[pos] ^= 0x01;
        let tampered_ok = WitnessHandoverCheckpoint::decode_canonical(&flipped)
            .and_then(|t| t.verify_against_policy(&p0));
        prop_assert!(tampered_ok.is_err());

        let pp = PrefixPrunePayload::from_anchor(
            genesis.id, anchor_seq as u64, entries[idx].id, accs[idx], 1, &p1, None, None, "prop-prune",
        ).unwrap();
        let tomb = PrefixPruneTombstone::sign(pp, 1, &p1, &[&w1]).unwrap();
        let tcbor = tomb.to_canonical_cbor().unwrap();
        let tdec = PrefixPruneTombstone::decode_canonical(&tcbor).unwrap();
        prop_assert_eq!(&tdec, &tomb);
        prop_assert_eq!(tdec.tombstone_id().unwrap(), tomb.tombstone_id().unwrap());
    }

    // Property 2: multi-epoch rotation monotonicity; swap/drop fails closed.
    #[test]
    fn prop_handover_chain_epoch_evolution_monotonicity(
        rotations in 1usize..=5usize,
    ) {
        let writer = key_from_seed(1);
        let keys: Vec<SigningKey> = (0..=(rotations + 1))
            .map(|i| key_from_seed(u8::try_from(i + 10).unwrap()))
            .collect();
        let policies: Vec<JournalCheckpointPolicy> = (0..=rotations)
            .map(|i| policy_of(5, 1, &[&keys[i], &keys[i + 1]]))
            .collect();
        let genesis = make_genesis(JournalMode::StrictChain, &writer, policies[0].clone(), "prop2");
        let (entries, accs) = build_strict_chain(&genesis, &writer, rotations + 2);

        let mut handovers = Vec::with_capacity(rotations);
        let mut prev_id = None;
        for epoch in 0..rotations {
            let h = make_handover(
                &genesis,
                epoch as u64,
                prev_id,
                &entries[epoch],
                accs[epoch],
                None,
                &policies[epoch],
                &[&keys[epoch]],
                policies[epoch + 1].clone(),
                &[&keys[epoch + 1]],
            );
            prev_id = Some(h.handover_id().unwrap());
            handovers.push(h);
        }
        let verified = verify_handover_chain(&genesis, &handovers).unwrap();
        prop_assert_eq!(verified.active_epoch, rotations as u64);

        if rotations >= 2 {
            let mut swapped = handovers.clone();
            swapped.swap(0, 1);
            prop_assert!(verify_handover_chain(&genesis, &swapped).is_err());

            let dropped = handovers[1..].to_vec();
            prop_assert!(verify_handover_chain(&genesis, &dropped).is_err());
        }
    }

    // Property 3: pruned continuity matches full-chain fold_strict_chain accumulator.
    #[test]
    fn prop_pruned_continuity_matches_full_chain_accumulator(
        total_len in 2usize..=20usize,
        prune_ratio in 0usize..100usize,
        rotations in 0usize..=2usize,
    ) {
        let writer = key_from_seed(1);
        let w0 = key_from_seed(40);
        let w1 = key_from_seed(41);
        let w2 = key_from_seed(42);
        let policies = [
            policy_of(4, 1, &[&w0]),
            policy_of(4, 1, &[&w1]),
            policy_of(4, 1, &[&w2]),
        ];
        let signers = [&w0, &w1, &w2];

        let genesis = make_genesis(JournalMode::StrictChain, &writer, policies[0].clone(), "prop3");
        let (entries, accs) = build_strict_chain(&genesis, &writer, total_len);
        let prune_seq = 1 + (prune_ratio % total_len);

        let mut handovers = Vec::new();
        let mut prev_id = None;
        for r in 0..rotations {
            let anchor_idx = ((r + 1) * prune_seq / (rotations + 1)).max(1) - 1;
            let h = make_handover(
                &genesis,
                r as u64,
                prev_id,
                &entries[anchor_idx],
                accs[anchor_idx],
                None,
                &policies[r],
                &[signers[r]],
                policies[r + 1].clone(),
                &[signers[r + 1]],
            );
            prev_id = Some(h.handover_id().unwrap());
            handovers.push(h);
        }

        let active_epoch = rotations as u64;
        let pp = PrefixPrunePayload::from_anchor(
            genesis.id,
            prune_seq as u64,
            entries[prune_seq - 1].id,
            accs[prune_seq - 1],
            active_epoch,
            &policies[rotations],
            None,
            None,
            "prop3 prune",
        ).unwrap();
        let tombstone = PrefixPruneTombstone::sign(
            pp,
            active_epoch,
            &policies[rotations],
            &[signers[rotations]],
        ).unwrap();

        let pruned = verify_pruned_journal_continuity(
            &genesis,
            &handovers,
            &tombstone,
            &entries[prune_seq..],
            None,
            None,
            CheckpointTrustPolicy::TrustedQuorum,
            None,
        ).unwrap();

        let full = fold_strict_chain(
            &genesis,
            &entries,
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        ).unwrap();

        if let JournalStatus::Clean { head_seq, heads, chain_acc_hash, .. } = full.status {
            prop_assert_eq!(pruned.head_seq, head_seq);
            prop_assert_eq!(pruned.head_entry_id, heads[0]);
            prop_assert_eq!(pruned.head_chain_acc_hash, chain_acc_hash);
        } else {
            prop_assert!(false, "expected Clean status");
        }
    }

    // Property 4: dropping any suffix entry or tampering anchor fails closed.
    #[test]
    fn prop_pruned_continuity_rejects_any_gap_or_tamper(
        total_len in 4usize..=14usize,
        drop_offset in 0usize..10usize,
    ) {
        let writer = key_from_seed(1);
        let w0 = key_from_seed(50);
        let p0 = policy_of(4, 1, &[&w0]);
        let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "prop4");
        let (entries, accs) = build_strict_chain(&genesis, &writer, total_len);
        let prune_seq = 2usize;

        let pp = PrefixPrunePayload::from_anchor(
            genesis.id,
            prune_seq as u64,
            entries[prune_seq - 1].id,
            accs[prune_seq - 1],
            0,
            &p0,
            None,
            None,
            "prop4",
        ).unwrap();
        let tombstone = PrefixPruneTombstone::sign(pp, 0, &p0, &[&w0]).unwrap();

        let suffix = &entries[prune_seq..];
        let drop_idx = drop_offset % (suffix.len() - 1); // drop non-tail to create gap
        let mut gapped = suffix.to_vec();
        gapped.remove(drop_idx);
        prop_assert!(verify_pruned_journal_continuity(
            &genesis, &[], &tombstone, &gapped, None, None, CheckpointTrustPolicy::TrustedQuorum, None
        ).is_err());

        let mut bad_tomb = tombstone;
        bad_tomb.payload.anchor_chain_acc_hash[0] ^= 0x80;
        prop_assert!(verify_pruned_journal_continuity(
            &genesis, &[], &bad_tomb, suffix, None, None, CheckpointTrustPolicy::TrustedQuorum, None
        ).is_err());
    }

    // Property 5: exact quorum_m threshold boundary (`quorum_m - 1` fails, `quorum_m` passes).
    #[test]
    fn prop_quorum_threshold_boundary_exact(
        n in 1usize..=6usize,
        m_seed in 0usize..6usize,
    ) {
        let m = 1 + (m_seed % n);
        let writer = key_from_seed(1);
        let keys: Vec<SigningKey> = (0..n)
            .map(|i| key_from_seed(u8::try_from(60 + i).unwrap()))
            .collect();
        let refs: Vec<&SigningKey> = keys.iter().collect();
        let policy = policy_of(5, u16::try_from(m).unwrap(), &refs);
        let genesis = make_genesis(JournalMode::StrictChain, &writer, policy.clone(), "prop5");
        let (entries, accs) = build_strict_chain(&genesis, &writer, 2);

        let pp = PrefixPrunePayload::from_anchor(
            genesis.id, 1, entries[0].id, accs[0], 0, &policy, None, None, "prop5",
        ).unwrap();
        let ok = PrefixPruneTombstone::sign(pp.clone(), 0, &policy, &refs[..m]);
        prop_assert!(ok.is_ok());

        if m > 1 {
            let under = PrefixPruneTombstone::sign(pp, 0, &policy, &refs[..(m - 1)]);
            let is_under_quorum = matches!(under, Err(HandoverError::InsufficientQuorum { .. }));
            prop_assert!(is_under_quorum);
        }
    }
}

// IDEA-0686: the gossip policy check verifies rotations in order, holds
// back records that arrive ahead of their rotation, and promotes them once
// the gap closes.
#[test]
fn gossip_verifier_orders_rotations_and_promotes_waiting_records() {
    use crate::graph::journal_gossip::GossipRecord;
    use crate::graph::journal_gossip_verify::{JournalGossipVerifier, Verdict};
    use crate::graph::journal_reconcile::{WriterKeyFence, journal_scope_digest};

    let writer = key_from_seed(1);
    let (w0a, w0b) = (key_from_seed(10), key_from_seed(11));
    let (w1a, w1b) = (key_from_seed(20), key_from_seed(21));
    let (w2a, w2b) = (key_from_seed(30), key_from_seed(31));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let p2 = policy_of(5, 2, &[&w2a, &w2b]);
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &writer,
        p0.clone(),
        "gossip-verify",
    );
    let (entries, accs) = build_strict_chain(&genesis, &writer, 12);
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[7],
        accs[7],
        None,
        &p1,
        &[&w1a, &w1b],
        p2.clone(),
        &[&w2a, &w2b],
    );
    let rival = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0a, &w0b],
        p2.clone(),
        &[&w2a, &w2b],
    );
    let cp8 = make_checkpoint(&genesis, &writer, &entries[7], accs[7], None, &[&w2a, &w2b]);
    let payload =
        PrefixPrunePayload::from_checkpoint(&cp8, 2, &p2, None, Some([0xAB; 32]), "compact")
            .unwrap();
    let tombstone = PrefixPruneTombstone::sign(payload, 2, &p2, &[&w2a, &w2b]).unwrap();

    let mut verifier = JournalGossipVerifier::new(genesis.clone()).unwrap();
    let prune = GossipRecord::Prune(Box::new(tombstone.clone()));
    let second = GossipRecord::Handover(Box::new(h12));
    assert_eq!(verifier.check(&prune), Verdict::Wait);
    assert_eq!(verifier.check(&second), Verdict::Wait);
    assert_eq!(verifier.check(&second), Verdict::Wait);
    assert_eq!(verifier.waiting(), 2);

    let first = GossipRecord::Handover(Box::new(h01));
    assert_eq!(verifier.check(&first), Verdict::Accept);
    assert_eq!(verifier.chain().active_epoch, 2);
    assert_eq!(verifier.waiting(), 0);
    let promoted = verifier.take_promoted();
    assert_eq!(promoted.len(), 2);
    assert!(promoted.contains(&prune) && promoted.contains(&second));
    assert_eq!(verifier.take_promoted(), Vec::new());

    // Held rotations answer again; a rival for a held epoch does not.
    assert_eq!(verifier.check(&first), Verdict::Accept);
    assert!(matches!(
        verifier.check(&GossipRecord::Handover(Box::new(rival))),
        Verdict::Reject(_)
    ));

    // A tombstone short of its quorum is rejected.
    let mut short = tombstone;
    short.witness_sigs.truncate(1);
    assert!(matches!(
        verifier.check(&GossipRecord::Prune(Box::new(short))),
        Verdict::Reject(_)
    ));

    // A fence must name this journal's scope.
    let scope_digest = journal_scope_digest(&genesis.genesis.scope).unwrap();
    let fence = WriterKeyFence {
        journal_id: genesis.id,
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 4,
    };
    assert_eq!(
        verifier.check(&GossipRecord::Fence(fence.clone())),
        Verdict::Accept
    );
    let mut elsewhere = fence;
    elsewhere.scope_digest = [7; 32];
    assert!(matches!(
        verifier.check(&GossipRecord::Fence(elsewhere)),
        Verdict::Reject(_)
    ));

    // Another journal's records are rejected outright.
    let other = make_genesis(JournalMode::StrictChain, &writer, p0, "another-journal");
    let mut foreign = JournalGossipVerifier::new(other).unwrap();
    assert!(matches!(foreign.check(&first), Verdict::Reject(_)));
}

// IDEA-0687: a journal's genesis and maintenance records in one file verify
// offline in any order, and the report names what is missing or wrong.
#[test]
fn offline_archive_verifies_in_any_order_and_reports_gaps() {
    use crate::graph::journal_archive::{ArchiveError, JournalArchive, verify_archive};
    use crate::graph::journal_gossip::GossipRecord;
    use crate::graph::journal_reconcile::{WriterKeyFence, journal_scope_digest};

    let writer = key_from_seed(1);
    let (w0a, w0b) = (key_from_seed(10), key_from_seed(11));
    let (w1a, w1b) = (key_from_seed(20), key_from_seed(21));
    let (w2a, w2b) = (key_from_seed(30), key_from_seed(31));
    let p0 = policy_of(5, 2, &[&w0a, &w0b]);
    let p1 = policy_of(5, 2, &[&w1a, &w1b]);
    let p2 = policy_of(5, 2, &[&w2a, &w2b]);
    let genesis = make_genesis(JournalMode::StrictChain, &writer, p0.clone(), "archive");
    let (entries, accs) = build_strict_chain(&genesis, &writer, 12);
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[7],
        accs[7],
        None,
        &p1,
        &[&w1a, &w1b],
        p2.clone(),
        &[&w2a, &w2b],
    );
    let cp8 = make_checkpoint(&genesis, &writer, &entries[7], accs[7], None, &[&w2a, &w2b]);
    let payload =
        PrefixPrunePayload::from_checkpoint(&cp8, 2, &p2, None, Some([0xAB; 32]), "archive")
            .unwrap();
    let tombstone = PrefixPruneTombstone::sign(payload, 2, &p2, &[&w2a, &w2b]).unwrap();
    let fence = WriterKeyFence {
        journal_id: genesis.id,
        scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 4,
    };

    // Listed newest first: the verifier replays them in epoch order.
    let archive = JournalArchive {
        genesis: genesis.envelope.clone(),
        records: vec![
            GossipRecord::Fence(fence),
            GossipRecord::Prune(Box::new(tombstone)),
            GossipRecord::Handover(Box::new(h12)),
            GossipRecord::Handover(Box::new(h01)),
        ],
    };
    let bytes = archive.encode().unwrap();
    let decoded = JournalArchive::decode(&bytes).unwrap();
    assert_eq!(decoded, archive);
    let report = verify_archive(&decoded, None).unwrap();
    assert!(report.is_complete(), "{report:?}");
    assert_eq!(report.journal_id, genesis.id);
    assert_eq!(
        (
            report.active_epoch,
            report.rotations,
            report.prunes,
            report.fences
        ),
        (2, 2, 1, 1)
    );
    assert_eq!(report.pruned_through_seq, Some(8));

    // Without the first rotation, the rest cannot be placed.
    let mut gap = archive.clone();
    gap.records.pop();
    let report = verify_archive(&gap, None).unwrap();
    assert!(!report.is_complete());
    assert_eq!((report.active_epoch, report.unplaced), (0, 2));
    assert_eq!(report.fences, 1);

    // A tampered tombstone is rejected at its own position.
    let mut tampered = archive;
    if let GossipRecord::Prune(tombstone) = &mut tampered.records[1] {
        tombstone.witness_sigs.truncate(1);
    }
    let report = verify_archive(&tampered, None).unwrap();
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(report.rejected[0].0, 1);
    assert_eq!(report.active_epoch, 2);

    // The file form refuses a wrong magic, a truncation and trailing bytes.
    let mut wrong = bytes.clone();
    wrong[0] = b'X';
    assert!(matches!(
        JournalArchive::decode(&wrong),
        Err(ArchiveError::BadMagic)
    ));
    assert!(matches!(
        JournalArchive::decode(&bytes[..bytes.len() - 1]),
        Err(ArchiveError::Truncated)
    ));
    let mut trailing = bytes;
    trailing.push(0);
    assert!(matches!(
        JournalArchive::decode(&trailing),
        Err(ArchiveError::Trailing)
    ));
}
