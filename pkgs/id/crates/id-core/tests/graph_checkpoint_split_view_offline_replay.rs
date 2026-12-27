//! Defensive offline-replay verification tests for
//! `id_core::graph::checkpoint_split_view` (#23096).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::checkpoint_split_view::{
    CheckpointSplitView, HeadComparison, compare_checkpoint_heads,
};
use id_core::graph::journal::{JournalCheckpoint, WitnessAttestation};
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::EnvelopeId;

fn eid(label: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_content_id(label))
}

fn witness(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn checkpoint(journal: &[u8], seq: u64, entry: &[u8], acc: u8) -> JournalCheckpoint {
    JournalCheckpoint {
        journal_id: eid(journal),
        checkpoint_seq: seq,
        entry_id: eid(entry),
        prev_checkpoint_id: None,
        chain_acc_hash: [acc; DIGEST_BYTES],
        state_snapshot: None,
        witness_sigs: Vec::new(),
    }
}

fn attest(mut cp: JournalCheckpoint, witnesses: &[&SigningKey]) -> JournalCheckpoint {
    let digest = cp.attestation_digest();
    cp.witness_sigs = witnesses
        .iter()
        .map(|key| WitnessAttestation::sign(key, &digest))
        .collect();
    cp
}

#[test]
fn cross_journal_isolation_and_sequence_mismatch_fail_safe() {
    let w = witness(11);
    let a = attest(checkpoint(b"journal-alpha", 7, b"entry-7", 0xAA), &[&w]);
    let b = attest(checkpoint(b"journal-beta", 7, b"entry-7", 0xAA), &[&w]);
    assert_eq!(
        compare_checkpoint_heads(&a, &b),
        HeadComparison::DifferentJournals
    );
    assert_eq!(
        compare_checkpoint_heads(&b, &a),
        HeadComparison::DifferentJournals
    );

    let low = checkpoint(b"journal-alpha", 0, b"entry-0", 0x01);
    let high = checkpoint(b"journal-alpha", u64::MAX, b"entry-max", 0xFF);
    assert_eq!(
        compare_checkpoint_heads(&low, &high),
        HeadComparison::NeedsChainCheck {
            local_seq: 0,
            peer_seq: u64::MAX,
        }
    );
    assert_eq!(
        compare_checkpoint_heads(&high, &low),
        HeadComparison::NeedsChainCheck {
            local_seq: u64::MAX,
            peer_seq: 0,
        }
    );
}

#[test]
fn split_view_is_symmetric_and_orders_attestation_digests_canonically() {
    let a = checkpoint(b"journal-sym", 12, b"entry-12-a", 0x10);
    let b = checkpoint(b"journal-sym", 12, b"entry-12-b", 0x20);
    let da = a.attestation_digest();
    let db = b.attestation_digest();
    assert_ne!(da, db);

    let ab = compare_checkpoint_heads(&a, &b);
    let ba = compare_checkpoint_heads(&b, &a);
    assert_eq!(ab, ba);

    let HeadComparison::SplitView(proof) = ab else {
        panic!("expected SplitView, got {ab:?}");
    };
    let (expected_first, expected_second) = if da <= db { (da, db) } else { (db, da) };
    assert_eq!(
        proof,
        CheckpointSplitView {
            journal_id: eid(b"journal-sym"),
            checkpoint_seq: 12,
            first_digest: expected_first,
            second_digest: expected_second,
            equivocating_witnesses: BTreeSet::new(),
        }
    );
    assert!(proof.first_digest < proof.second_digest);
}

#[test]
fn equivocation_proof_rejects_forged_corrupted_and_weak_witness_attestations() {
    let colluder = witness(1);
    let honest_a = witness(2);
    let honest_b = witness(3);

    let mut a = attest(
        checkpoint(b"journal-eq", 5, b"entry-a", 0x31),
        &[&colluder, &honest_a],
    );
    let mut b = attest(
        checkpoint(b"journal-eq", 5, b"entry-b", 0x32),
        &[&colluder, &honest_b],
    );

    // Duplicate valid colluder signature on A must deduplicate cleanly.
    let dup_colluder = WitnessAttestation::sign(&colluder, &a.attestation_digest());
    a.witness_sigs.push(dup_colluder);

    // Replay honest_a's signature from A onto B (wrong digest) -> must not accuse honest_a.
    let replayed_honest_a = WitnessAttestation::sign(&honest_a, &a.attestation_digest());
    b.witness_sigs.push(replayed_honest_a);

    // Bit-flip honest_b's signature onto A -> must not accuse honest_b.
    let mut corrupted_honest_b = WitnessAttestation::sign(&honest_b, &a.attestation_digest());
    corrupted_honest_b.signature[0] ^= 0x80;
    a.witness_sigs.push(corrupted_honest_b);

    // Weak all-zero witness key on both sides -> verify() rejects and must never be accused.
    let weak = WitnessAttestation {
        key: [0u8; 32],
        signature: [0u8; 64],
    };
    a.witness_sigs.push(weak);
    b.witness_sigs.push(weak);

    let HeadComparison::SplitView(proof) = compare_checkpoint_heads(&a, &b) else {
        panic!("expected SplitView");
    };
    assert_eq!(
        proof.equivocating_witnesses,
        BTreeSet::from([colluder.verifying_key().to_bytes()])
    );
}

#[test]
fn entry_only_and_accumulator_only_divergences_both_trigger_split_view() {
    let base = checkpoint(b"journal-acc", 9, b"entry-9", 0x44);

    // Same entry_id, different chain_acc_hash (silent prefix rewrite).
    let mut diff_acc = base.clone();
    diff_acc.chain_acc_hash[DIGEST_BYTES - 1] ^= 0x01;
    assert!(matches!(
        compare_checkpoint_heads(&base, &diff_acc),
        HeadComparison::SplitView(_)
    ));

    // Same chain_acc_hash, different entry_id.
    let mut diff_entry = base.clone();
    diff_entry.entry_id = eid(b"entry-9-fork");
    assert!(matches!(
        compare_checkpoint_heads(&base, &diff_entry),
        HeadComparison::SplitView(_)
    ));
}

#[test]
fn non_history_metadata_differences_do_not_produce_false_split_view() {
    let w1 = witness(21);
    let w2 = witness(22);

    let mut a = checkpoint(b"journal-meta", 15, b"entry-15", 0x77);
    a.state_snapshot = Some(eid(b"snap-local"));
    a.prev_checkpoint_id = Some(eid(b"cp-14-local"));
    let a = attest(a, &[&w1]);

    let mut b = checkpoint(b"journal-meta", 15, b"entry-15", 0x77);
    b.state_snapshot = Some(eid(b"snap-peer"));
    b.prev_checkpoint_id = Some(eid(b"cp-14-peer"));
    let b = attest(b, &[&w2, &w1]);

    assert_eq!(compare_checkpoint_heads(&a, &b), HeadComparison::Agree);
}

#[test]
fn multi_witness_quorum_split_view_isolates_exact_colluding_intersection() {
    let w1 = witness(31);
    let w2 = witness(32);
    let w3 = witness(33);
    let w4 = witness(34);
    let w5 = witness(35);

    // Quorum A signed by {w1, w2, w3}; Quorum B signed by {w5, w3, w2, w4}.
    // Exact equivocating intersection is {w2, w3} regardless of signature order.
    let a = attest(
        checkpoint(b"journal-quorum", 42, b"entry-42-left", 0xA1),
        &[&w1, &w2, &w3],
    );
    let b = attest(
        checkpoint(b"journal-quorum", 42, b"entry-42-right", 0xB2),
        &[&w5, &w3, &w2, &w4],
    );

    let HeadComparison::SplitView(proof) = compare_checkpoint_heads(&a, &b) else {
        panic!("expected SplitView");
    };
    let expected = BTreeSet::from([
        w2.verifying_key().to_bytes(),
        w3.verifying_key().to_bytes(),
    ]);
    assert_eq!(proof.equivocating_witnesses, expected);
    assert_eq!(compare_checkpoint_heads(&b, &a), HeadComparison::SplitView(proof));
}
