//! Defensive offline-replay and split-view detection adversarial tests for
//! `id_core::graph::checkpoint_split_view` (Refs #23096).
//!
//! Covers cross-journal isolation, sequence-divergence precedence and symmetry,
//! non-history metadata invariance, canonical digest ordering under entry and
//! accumulator divergence, forged/replayed witness-attestation filtering, and
//! disjoint-quorum split-view proofs.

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

fn make_checkpoint(journal: &[u8], seq: u64, entry: &[u8], acc_byte: u8) -> JournalCheckpoint {
    JournalCheckpoint {
        journal_id: eid(journal),
        checkpoint_seq: seq,
        entry_id: eid(entry),
        prev_checkpoint_id: None,
        chain_acc_hash: [acc_byte; DIGEST_BYTES],
        state_snapshot: None,
        witness_sigs: Vec::new(),
    }
}

fn with_attestations(mut cp: JournalCheckpoint, signers: &[&SigningKey]) -> JournalCheckpoint {
    let digest = cp.attestation_digest();
    cp.witness_sigs = signers
        .iter()
        .map(|key| WitnessAttestation::sign(key, &digest))
        .collect();
    cp
}

#[test]
fn cross_journal_isolation_and_sequence_divergence_precedence() {
    // Different journals take precedence even when sequence, entry, and accumulator all differ.
    let j_a = make_checkpoint(b"journal-alpha", 0, b"entry-a", 0x01);
    let j_b = make_checkpoint(b"journal-beta", u64::MAX, b"entry-b", 0x02);
    assert_eq!(
        compare_checkpoint_heads(&j_a, &j_b),
        HeadComparison::DifferentJournals
    );
    assert_eq!(
        compare_checkpoint_heads(&j_b, &j_a),
        HeadComparison::DifferentJournals
    );

    // Same journal, different sequence numbers (including boundary 0 and u64::MAX)
    // yield anti-symmetric NeedsChainCheck rather than SplitView.
    let seq_zero = make_checkpoint(b"journal-alpha", 0, b"entry-0", 0x10);
    let seq_max = make_checkpoint(b"journal-alpha", u64::MAX, b"entry-max", 0x20);
    assert_eq!(
        compare_checkpoint_heads(&seq_zero, &seq_max),
        HeadComparison::NeedsChainCheck {
            local_seq: 0,
            peer_seq: u64::MAX,
        }
    );
    assert_eq!(
        compare_checkpoint_heads(&seq_max, &seq_zero),
        HeadComparison::NeedsChainCheck {
            local_seq: u64::MAX,
            peer_seq: 0,
        }
    );
}

#[test]
fn agreement_ignores_optional_snapshot_prev_link_and_witness_set_differences() {
    let w1 = witness(0x11);
    let w2 = witness(0x22);

    let local = with_attestations(make_checkpoint(b"journal-sync", 12, b"e12", 0xAA), &[&w1]);
    let mut peer = with_attestations(make_checkpoint(b"journal-sync", 12, b"e12", 0xAA), &[&w2]);
    peer.state_snapshot = Some(eid(b"snapshot-12"));
    peer.prev_checkpoint_id = Some(eid(b"cp-11"));

    assert_eq!(
        compare_checkpoint_heads(&local, &peer),
        HeadComparison::Agree
    );
    assert_eq!(
        compare_checkpoint_heads(&peer, &local),
        HeadComparison::Agree
    );

    // Empty witness set on one side and populated on the other still agrees when committed history matches.
    let unsigned_peer = make_checkpoint(b"journal-sync", 12, b"e12", 0xAA);
    assert_eq!(
        compare_checkpoint_heads(&local, &unsigned_peer),
        HeadComparison::Agree
    );
}

#[test]
fn split_view_symmetry_canonical_digest_ordering_and_dual_divergence() {
    let cases = [
        // (a) entry_id diverges alone.
        (
            make_checkpoint(b"j-split", 7, b"entry-alice", 0x33),
            make_checkpoint(b"j-split", 7, b"entry-bob", 0x33),
        ),
        // (b) chain_acc_hash diverges alone.
        (
            make_checkpoint(b"j-split", 7, b"entry-same", 0x33),
            make_checkpoint(b"j-split", 7, b"entry-same", 0x44),
        ),
        // (c) both entry_id and chain_acc_hash diverge.
        (
            make_checkpoint(b"j-split", 7, b"entry-left", 0x55),
            make_checkpoint(b"j-split", 7, b"entry-right", 0x66),
        ),
    ];

    for (left, right) in cases {
        let lr = compare_checkpoint_heads(&left, &right);
        let rl = compare_checkpoint_heads(&right, &left);
        assert_eq!(lr, rl);

        let d_left = left.attestation_digest();
        let d_right = right.attestation_digest();
        let (expected_first, expected_second) = if d_left <= d_right {
            (d_left, d_right)
        } else {
            (d_right, d_left)
        };

        assert_eq!(
            lr,
            HeadComparison::SplitView(CheckpointSplitView {
                journal_id: eid(b"j-split"),
                checkpoint_seq: 7,
                first_digest: expected_first,
                second_digest: expected_second,
                equivocating_witnesses: BTreeSet::new(),
            })
        );
        assert!(expected_first < expected_second);
    }
}

#[test]
fn equivocating_witness_attribution_filters_replayed_corrupted_and_duplicate_sigs() {
    let eq_a = witness(0x01);
    let eq_b = witness(0x02);
    let honest_left = witness(0x03);
    let honest_right = witness(0x04);
    let framed = witness(0x05);

    let mut left = with_attestations(
        make_checkpoint(b"j-quorum", 42, b"e42-left", 0x10),
        &[&eq_a, &eq_b, &honest_left, &framed],
    );
    let mut right = with_attestations(
        make_checkpoint(b"j-quorum", 42, b"e42-right", 0x20),
        &[&eq_a, &eq_b, &honest_right],
    );

    // 1. Replay `honest_left`'s valid left-side attestation verbatim onto `right`:
    // signature verifies for left's digest only, never right's.
    let replayed_left = WitnessAttestation::sign(&honest_left, &left.attestation_digest());
    right.witness_sigs.push(replayed_left);

    // 2. Inject a bit-flipped corrupted signature claiming `framed` on `right`.
    let mut corrupted_framed = WitnessAttestation::sign(&framed, &right.attestation_digest());
    corrupted_framed.signature[0] ^= 0x80;
    right.witness_sigs.push(corrupted_framed);

    // 3. Duplicate valid attestation from `eq_a` on both sides must deduplicate cleanly.
    left.witness_sigs
        .push(WitnessAttestation::sign(&eq_a, &left.attestation_digest()));
    right
        .witness_sigs
        .push(WitnessAttestation::sign(&eq_a, &right.attestation_digest()));

    let cmp_lr = compare_checkpoint_heads(&left, &right);
    let cmp_rl = compare_checkpoint_heads(&right, &left);
    assert_eq!(cmp_lr, cmp_rl);

    let expected_equivocators = BTreeSet::from([
        eq_a.verifying_key().to_bytes(),
        eq_b.verifying_key().to_bytes(),
    ]);
    assert!(matches!(
        cmp_lr,
        HeadComparison::SplitView(CheckpointSplitView {
            checkpoint_seq: 42,
            ref equivocating_witnesses,
            ..
        }) if equivocating_witnesses == &expected_equivocators
    ));
}

#[test]
fn disjoint_quorum_split_view_still_emits_canonical_proof_with_empty_equivocators() {
    let w1 = witness(0xA1);
    let w2 = witness(0xA2);
    let w3 = witness(0xB1);
    let w4 = witness(0xB2);

    // Disjoint witness quorums attesting conflicting histories at the same seq:
    // no single witness equivocated, yet a split view MUST still be reported.
    let alice_view = with_attestations(
        make_checkpoint(b"j-disjoint", 99, b"e99-alice", 0x01),
        &[&w1, &w2],
    );
    let bob_view = with_attestations(
        make_checkpoint(b"j-disjoint", 99, b"e99-bob", 0x02),
        &[&w3, &w4],
    );

    let res = compare_checkpoint_heads(&alice_view, &bob_view);
    assert_eq!(res, compare_checkpoint_heads(&bob_view, &alice_view));

    let d_a = alice_view.attestation_digest();
    let d_b = bob_view.attestation_digest();
    let (first_digest, second_digest) = if d_a <= d_b { (d_a, d_b) } else { (d_b, d_a) };

    assert_eq!(
        res,
        HeadComparison::SplitView(CheckpointSplitView {
            journal_id: eid(b"j-disjoint"),
            checkpoint_seq: 99,
            first_digest,
            second_digest,
            equivocating_witnesses: BTreeSet::new(),
        })
    );
}
