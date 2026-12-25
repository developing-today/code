//! Defensive offline-replay verification tests for gossiped checkpoint
//! split-view detection (`id_core::graph::checkpoint_split_view`, Refs #23096).
//!
//! Covers cross-journal confusion rejection, strict symmetry and canonical
//! digest ordering, forged/corrupted witness attestation filtering, duplicate
//! attestation handling, and metadata vs. history divergence semantics.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::checkpoint_split_view::{HeadComparison, compare_checkpoint_heads};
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
fn split_view_rejects_cross_journal_confusion_even_with_shared_witnesses() {
    let shared_witness = witness(11);
    let a = attest(
        checkpoint(b"journal-alpha", 8, b"e8-a", 1),
        &[&shared_witness],
    );
    let b = attest(
        checkpoint(b"journal-beta", 8, b"e8-b", 2),
        &[&shared_witness],
    );

    assert_eq!(
        compare_checkpoint_heads(&a, &b),
        HeadComparison::DifferentJournals
    );
    assert_eq!(
        compare_checkpoint_heads(&b, &a),
        HeadComparison::DifferentJournals
    );
}

#[test]
fn split_view_is_strictly_symmetric_and_orders_digests_canonically() {
    let a = checkpoint(b"journal-sym", 12, b"entry-12-alice", 0x10);
    let b = checkpoint(b"journal-sym", 12, b"entry-12-bob", 0x10);

    let ab = compare_checkpoint_heads(&a, &b);
    let ba = compare_checkpoint_heads(&b, &a);
    assert_eq!(ab, ba);

    let HeadComparison::SplitView(proof) = ab else {
        panic!("expected SplitView, got {ab:?}");
    };
    assert_eq!(proof.journal_id, eid(b"journal-sym"));
    assert_eq!(proof.checkpoint_seq, 12);
    assert!(proof.first_digest < proof.second_digest);
    assert_eq!(
        BTreeSet::from([proof.first_digest, proof.second_digest]),
        BTreeSet::from([a.attestation_digest(), b.attestation_digest()])
    );
    assert!(proof.equivocating_witnesses.is_empty());
}

#[test]
fn split_view_filters_forged_and_corrupted_witness_attestations() {
    let equivocator = witness(21);
    let honest_alice = witness(22);
    let honest_bob = witness(23);

    let a = attest(
        checkpoint(b"journal-w", 5, b"e5-alice", 0x22),
        &[&equivocator, &honest_alice],
    );
    let mut b = attest(
        checkpoint(b"journal-w", 5, b"e5-bob", 0x22),
        &[&equivocator, &honest_bob],
    );

    // Replay honest_alice's attestation from view A onto view B (wrong digest).
    let replayed = a
        .witness_sigs
        .iter()
        .find(|att| att.key == honest_alice.verifying_key().to_bytes())
        .copied()
        .expect("honest_alice attestation");
    b.witness_sigs.push(replayed);

    // Also append a bit-flipped attestation claiming honest_alice on view B.
    let mut corrupted = WitnessAttestation::sign(&honest_alice, &b.attestation_digest());
    corrupted.signature[0] ^= 0x01;
    b.witness_sigs.push(corrupted);

    let HeadComparison::SplitView(proof) = compare_checkpoint_heads(&a, &b) else {
        panic!("expected SplitView");
    };
    assert_eq!(
        proof.equivocating_witnesses,
        BTreeSet::from([equivocator.verifying_key().to_bytes()])
    );
}

#[test]
fn split_view_deduplicates_repeated_witness_attestations() {
    let equivocator = witness(31);
    let mut a = attest(
        checkpoint(b"journal-dup", 6, b"e6-a", 0x30),
        &[&equivocator],
    );
    let dup = a.witness_sigs[0];
    a.witness_sigs.push(dup);
    let b = attest(
        checkpoint(b"journal-dup", 6, b"e6-b", 0x31),
        &[&equivocator],
    );

    let HeadComparison::SplitView(proof) = compare_checkpoint_heads(&a, &b) else {
        panic!("expected SplitView");
    };
    assert_eq!(proof.equivocating_witnesses.len(), 1);
    assert!(
        proof
            .equivocating_witnesses
            .contains(&equivocator.verifying_key().to_bytes())
    );
}

#[test]
fn split_view_distinguishes_metadata_differences_from_history_divergence() {
    let base = checkpoint(b"journal-meta", 9, b"e9", 0x44);
    let mut meta_only = base.clone();
    meta_only.prev_checkpoint_id = Some(eid(b"prev-cp-8"));
    meta_only.state_snapshot = Some(eid(b"snapshot-9"));
    assert_eq!(
        compare_checkpoint_heads(&base, &meta_only),
        HeadComparison::Agree
    );

    let acc_diff = checkpoint(b"journal-meta", 9, b"e9", 0x45);
    assert!(matches!(
        compare_checkpoint_heads(&base, &acc_diff),
        HeadComparison::SplitView(_)
    ));

    let later = checkpoint(b"journal-meta", 15, b"e15", 0x46);
    assert_eq!(
        compare_checkpoint_heads(&base, &later),
        HeadComparison::NeedsChainCheck {
            local_seq: 9,
            peer_seq: 15,
        }
    );
    assert_eq!(
        compare_checkpoint_heads(&later, &base),
        HeadComparison::NeedsChainCheck {
            local_seq: 15,
            peer_seq: 9,
        }
    );
}
