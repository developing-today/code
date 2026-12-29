#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::checkpoint_split_view`.
//!
//! Covers cross-journal separation, identical head agreement, non-splitting
//! metadata differences (`state_snapshot`, `prev_checkpoint_id`), sequence
//! mismatch `NeedsChainCheck` symmetry, and split-view detection on
//! conflicting `entry_id` or `chain_acc_hash` with canonical digest order.

use std::collections::BTreeSet;

use id_core::content_id::raw_content_id;
use id_core::graph::checkpoint_split_view::{HeadComparison, compare_checkpoint_heads};
use id_core::graph::journal::JournalCheckpoint;
use id_core::id_shape::DIGEST_BYTES;
use id_core::signed_envelope::EnvelopeId;

fn eid(label: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_content_id(label))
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

#[test]
fn spec_table_non_split_head_relations() {
    let base = checkpoint(b"j-main", 10, b"e-10", 0x11);
    let other_journal = checkpoint(b"j-other", 10, b"e-10", 0x11);

    assert_eq!(
        compare_checkpoint_heads(&base, &other_journal),
        HeadComparison::DifferentJournals
    );
    assert_eq!(
        compare_checkpoint_heads(&base, &base.clone()),
        HeadComparison::Agree
    );

    let mut metadata_only_diff = base.clone();
    metadata_only_diff.state_snapshot = Some(eid(b"snap-10"));
    metadata_only_diff.prev_checkpoint_id = Some(eid(b"cp-9"));
    assert_eq!(
        compare_checkpoint_heads(&base, &metadata_only_diff),
        HeadComparison::Agree
    );

    let ahead = checkpoint(b"j-main", 15, b"e-15", 0x22);
    assert_eq!(
        compare_checkpoint_heads(&base, &ahead),
        HeadComparison::NeedsChainCheck {
            local_seq: 10,
            peer_seq: 15,
        }
    );
    assert_eq!(
        compare_checkpoint_heads(&ahead, &base),
        HeadComparison::NeedsChainCheck {
            local_seq: 15,
            peer_seq: 10,
        }
    );
}

#[test]
fn spec_table_split_view_detection_and_symmetry() {
    let cases = [
        (
            "conflicting_entry_id",
            checkpoint(b"j-split", 7, b"entry-alice", 0x33),
            checkpoint(b"j-split", 7, b"entry-bob", 0x33),
        ),
        (
            "conflicting_chain_accumulator",
            checkpoint(b"j-split", 7, b"entry-same", 0x33),
            checkpoint(b"j-split", 7, b"entry-same", 0x44),
        ),
        (
            "conflicting_entry_and_accumulator",
            checkpoint(b"j-split", 7, b"entry-a", 0x01),
            checkpoint(b"j-split", 7, b"entry-b", 0x02),
        ),
    ];

    for (name, left, right) in cases {
        let lr = compare_checkpoint_heads(&left, &right);
        let rl = compare_checkpoint_heads(&right, &left);
        assert_eq!(lr, rl, "symmetry failed for {name}");

        let HeadComparison::SplitView(proof) = lr else {
            panic!("expected SplitView for {name}, got {lr:?}");
        };
        assert_eq!(proof.journal_id, left.journal_id, "case {name}");
        assert_eq!(proof.checkpoint_seq, 7, "case {name}");
        assert!(proof.first_digest < proof.second_digest, "case {name}");
        assert_eq!(
            BTreeSet::from([proof.first_digest, proof.second_digest]),
            BTreeSet::from([left.attestation_digest(), right.attestation_digest()]),
            "case {name}"
        );
        assert!(proof.equivocating_witnesses.is_empty(), "case {name}");
    }
}
