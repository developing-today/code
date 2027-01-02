//! Offline-replay verification tests for `id_core::graph::checkpoint_split_view` (#23096).
//!
//! Covers forged/replayed witness-signature framing resistance, chain-accumulator-only
//! divergence with symmetric canonical digest ordering, disjoint witness-set split views,
//! duplicate-attestation deduplication, cross-journal and sequence-mismatch precedence,
//! and metadata-only (`prev_checkpoint_id`/`state_snapshot`) agreement invariance.

use std::collections::BTreeSet;
use std::error::Error;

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

fn make_checkpoint(journal: &[u8], seq: u64, entry: &[u8], acc: u8) -> JournalCheckpoint {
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
fn offline_replay_forged_witness_signature_cannot_frame_honest_witness()
-> Result<(), Box<dyn Error>> {
    let w_honest = witness(1);
    let w_equiv = witness(2);

    let local = attest(
        make_checkpoint(b"journal-frame", 12, b"entry-alice", 0x10),
        &[&w_honest, &w_equiv],
    );
    let mut peer = attest(
        make_checkpoint(b"journal-frame", 12, b"entry-bob", 0x10),
        &[&w_equiv],
    );

    // Attempt 1: replay honest witness's valid signature from `local` onto `peer`.
    let replayed = local.witness_sigs[0].clone();
    // Attempt 2: corrupt a signature byte over `peer`'s digest under honest witness's key.
    let mut corrupted = WitnessAttestation::sign(&w_honest, &peer.attestation_digest());
    corrupted.signature[0] ^= 0xff;
    peer.witness_sigs.push(replayed);
    peer.witness_sigs.push(corrupted);

    let HeadComparison::SplitView(sv) = compare_checkpoint_heads(&local, &peer) else {
        return Err("expected SplitView for conflicting entries at seq 12".into());
    };
    let expected = BTreeSet::from([w_equiv.verifying_key().to_bytes()]);
    assert_eq!(sv.equivocating_witnesses, expected);
    assert!(
        !sv.equivocating_witnesses
            .contains(&w_honest.verifying_key().to_bytes())
    );

    Ok(())
}

#[test]
fn offline_replay_chain_accumulator_only_divergence_is_symmetric_split_view()
-> Result<(), Box<dyn Error>> {
    let w_equiv = witness(5);
    let local = attest(
        make_checkpoint(b"journal-acc", 42, b"same-entry", 0x11),
        &[&w_equiv],
    );
    let peer = attest(
        make_checkpoint(b"journal-acc", 42, b"same-entry", 0x22),
        &[&w_equiv],
    );

    let ab = compare_checkpoint_heads(&local, &peer);
    let ba = compare_checkpoint_heads(&peer, &local);
    assert_eq!(ab, ba);

    let HeadComparison::SplitView(sv) = ab else {
        return Err("expected SplitView when chain_acc_hash diverges".into());
    };
    assert_eq!(sv.journal_id, eid(b"journal-acc"));
    assert_eq!(sv.checkpoint_seq, 42);
    assert!(sv.first_digest < sv.second_digest);
    assert_eq!(
        sv.equivocating_witnesses,
        BTreeSet::from([w_equiv.verifying_key().to_bytes()])
    );

    Ok(())
}

#[test]
fn offline_replay_disjoint_witness_sets_still_report_split_view_with_empty_equivocators()
-> Result<(), Box<dyn Error>> {
    let w1 = witness(11);
    let w2 = witness(12);
    let w3 = witness(13);
    let w4 = witness(14);

    let local = attest(
        make_checkpoint(b"journal-disjoint", 7, b"entry-left", 0x33),
        &[&w1, &w2],
    );
    let peer = attest(
        make_checkpoint(b"journal-disjoint", 7, b"entry-right", 0x44),
        &[&w3, &w4],
    );

    let HeadComparison::SplitView(sv) = compare_checkpoint_heads(&local, &peer) else {
        return Err("expected SplitView for disjoint witness quorums on conflicting heads".into());
    };
    assert!(sv.equivocating_witnesses.is_empty());
    assert_ne!(sv.first_digest, sv.second_digest);

    Ok(())
}

#[test]
fn offline_replay_duplicate_witness_attestations_deduplicate_in_equivocator_set()
-> Result<(), Box<dyn Error>> {
    let w_equiv = witness(21);
    let w_other = witness(22);

    let local = attest(
        make_checkpoint(b"journal-dup", 9, b"entry-one", 0x55),
        &[&w_equiv, &w_equiv, &w_other],
    );
    let peer = attest(
        make_checkpoint(b"journal-dup", 9, b"entry-two", 0x55),
        &[&w_equiv, &w_equiv],
    );

    let ab = compare_checkpoint_heads(&local, &peer);
    let ba = compare_checkpoint_heads(&peer, &local);
    assert_eq!(ab, ba);

    let HeadComparison::SplitView(sv) = ab else {
        return Err("expected SplitView for duplicated equivocating witness".into());
    };
    assert_eq!(sv.equivocating_witnesses.len(), 1);
    assert!(
        sv.equivocating_witnesses
            .contains(&w_equiv.verifying_key().to_bytes())
    );

    Ok(())
}

#[test]
fn offline_replay_cross_journal_precedes_seq_and_history_mismatch() {
    let cp_a = make_checkpoint(b"journal-alpha", 0, b"entry-a", 0x01);
    let cp_b = make_checkpoint(b"journal-beta", u64::MAX, b"entry-b", 0x02);
    assert_eq!(
        compare_checkpoint_heads(&cp_a, &cp_b),
        HeadComparison::DifferentJournals
    );
    assert_eq!(
        compare_checkpoint_heads(&cp_b, &cp_a),
        HeadComparison::DifferentJournals
    );

    // Same journal at extreme sequence bounds returns NeedsChainCheck with exact seq order.
    let early = make_checkpoint(b"journal-seq", 0, b"e0", 0x01);
    let late = make_checkpoint(b"journal-seq", u64::MAX, b"e-max", 0x99);
    assert_eq!(
        compare_checkpoint_heads(&early, &late),
        HeadComparison::NeedsChainCheck {
            local_seq: 0,
            peer_seq: u64::MAX,
        }
    );
    assert_eq!(
        compare_checkpoint_heads(&late, &early),
        HeadComparison::NeedsChainCheck {
            local_seq: u64::MAX,
            peer_seq: 0,
        }
    );
}

#[test]
fn offline_replay_metadata_only_differences_agree_without_false_split_view() {
    let w1 = witness(31);
    let mut local = make_checkpoint(b"journal-meta", 15, b"entry-15", 0x77);
    local.prev_checkpoint_id = Some(eid(b"cp-14-a"));
    local.state_snapshot = Some(eid(b"snap-15-a"));
    let local = attest(local, &[&w1]);

    let mut peer = make_checkpoint(b"journal-meta", 15, b"entry-15", 0x77);
    peer.prev_checkpoint_id = Some(eid(b"cp-14-b"));
    peer.state_snapshot = Some(eid(b"snap-15-b"));

    assert_eq!(
        compare_checkpoint_heads(&local, &peer),
        HeadComparison::Agree
    );
    assert_eq!(
        compare_checkpoint_heads(&peer, &local),
        HeadComparison::Agree
    );
}
