//! Split-view detection for gossiped journal checkpoint heads (#23096, E5).
//!
//! A journal's chained checkpoints already reject splicing, broken chains,
//! short witness quorums and rollback below a locally pinned high-water mark
//! (see [`crate::graph::journal`]). None of that catches a hub, or a colluding
//! witness quorum, that shows Alice one history and Bob another: each view is
//! internally consistent. Certificate Transparency (RFC 6962) answers this by
//! having clients gossip signed tree heads and compare them.
//!
//! This module is that comparison for `id.journal.checkpoint/v1`. Two peers
//! exchange the newest checkpoint each holds for a journal and call
//! [`compare_checkpoint_heads`]. Two checkpoints at the same sequence number
//! that commit different entries or different chain accumulators are a split
//! view; the returned [`CheckpointSplitView`] names both attestation digests in
//! canonical order and every witness key that validly attested both sides,
//! which is proof that witness equivocated. Heads at different sequence numbers
//! are not comparable here; the caller verifies the longer chain against the
//! shorter one with the existing checkpoint-chain checks.
//!
//! Callers verify each checkpoint's envelope and quorum before comparing; this
//! module only judges the relation between two already-accepted heads.

use std::collections::BTreeSet;

use crate::graph::journal::{JournalCheckpoint, JournalId};
use crate::id_shape::DIGEST_BYTES;

/// Evidence that two accepted checkpoints of one journal disagree about history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointSplitView {
    /// Journal both checkpoints claim.
    pub journal_id: JournalId,
    /// Sequence number both checkpoints commit.
    pub checkpoint_seq: u64,
    /// The smaller of the two attestation digests.
    pub first_digest: [u8; DIGEST_BYTES],
    /// The larger of the two attestation digests.
    pub second_digest: [u8; DIGEST_BYTES],
    /// Witness keys with a valid attestation on both checkpoints.
    pub equivocating_witnesses: BTreeSet<[u8; 32]>,
}

/// How a locally held checkpoint head relates to one a peer gossiped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadComparison {
    /// The checkpoints name different journals; nothing to compare.
    DifferentJournals,
    /// Same sequence number, same entry and same chain accumulator.
    Agree,
    /// Different sequence numbers; check the longer chain extends the shorter.
    NeedsChainCheck {
        /// Sequence number of the local head.
        local_seq: u64,
        /// Sequence number of the peer's head.
        peer_seq: u64,
    },
    /// Same sequence number with conflicting history.
    SplitView(CheckpointSplitView),
}

/// Compare a local checkpoint head with a peer's head for the same journal.
///
/// The result is symmetric: swapping the arguments yields the same
/// [`CheckpointSplitView`] (and swaps the sequence numbers in
/// [`HeadComparison::NeedsChainCheck`]). A difference only in the optional
/// state snapshot or the previous-checkpoint link is not a split view, since
/// the committed history is the same.
#[must_use]
pub fn compare_checkpoint_heads(
    local: &JournalCheckpoint,
    peer: &JournalCheckpoint,
) -> HeadComparison {
    if local.journal_id != peer.journal_id {
        return HeadComparison::DifferentJournals;
    }
    if local.checkpoint_seq != peer.checkpoint_seq {
        return HeadComparison::NeedsChainCheck {
            local_seq: local.checkpoint_seq,
            peer_seq: peer.checkpoint_seq,
        };
    }
    if local.entry_id == peer.entry_id && local.chain_acc_hash == peer.chain_acc_hash {
        return HeadComparison::Agree;
    }

    let local_digest = local.attestation_digest();
    let peer_digest = peer.attestation_digest();
    let (first_digest, second_digest) = if local_digest <= peer_digest {
        (local_digest, peer_digest)
    } else {
        (peer_digest, local_digest)
    };
    let local_signers = valid_signers(local, &local_digest);
    let peer_signers = valid_signers(peer, &peer_digest);
    HeadComparison::SplitView(CheckpointSplitView {
        journal_id: local.journal_id,
        checkpoint_seq: local.checkpoint_seq,
        first_digest,
        second_digest,
        equivocating_witnesses: local_signers.intersection(&peer_signers).copied().collect(),
    })
}

fn valid_signers(
    checkpoint: &JournalCheckpoint,
    digest: &[u8; DIGEST_BYTES],
) -> BTreeSet<[u8; 32]> {
    checkpoint
        .witness_sigs
        .iter()
        .filter(|att| att.verify(digest).is_ok())
        .map(|att| att.key)
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::content_id::raw_content_id;
    use crate::graph::journal::WitnessAttestation;
    use crate::signed_envelope::EnvelopeId;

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
    fn different_journals_are_not_compared() {
        let a = checkpoint(b"journal-a", 4, b"e4", 1);
        let b = checkpoint(b"journal-b", 4, b"e4", 1);
        assert_eq!(
            compare_checkpoint_heads(&a, &b),
            HeadComparison::DifferentJournals
        );
    }

    #[test]
    fn identical_heads_agree() {
        let w = witness(7);
        let a = attest(checkpoint(b"j", 4, b"e4", 1), &[&w]);
        assert_eq!(
            compare_checkpoint_heads(&a, &a.clone()),
            HeadComparison::Agree
        );
    }

    #[test]
    fn snapshot_or_prev_link_difference_is_not_a_split_view() {
        let a = checkpoint(b"j", 4, b"e4", 1);
        let mut b = a.clone();
        b.state_snapshot = Some(eid(b"snapshot"));
        b.prev_checkpoint_id = Some(eid(b"cp3"));
        assert_eq!(compare_checkpoint_heads(&a, &b), HeadComparison::Agree);
    }

    #[test]
    fn different_sequence_numbers_need_a_chain_check() {
        let a = checkpoint(b"j", 4, b"e4", 1);
        let b = checkpoint(b"j", 9, b"e9", 2);
        assert_eq!(
            compare_checkpoint_heads(&a, &b),
            HeadComparison::NeedsChainCheck {
                local_seq: 4,
                peer_seq: 9
            }
        );
        assert_eq!(
            compare_checkpoint_heads(&b, &a),
            HeadComparison::NeedsChainCheck {
                local_seq: 9,
                peer_seq: 4
            }
        );
    }

    #[test]
    fn conflicting_entry_at_same_seq_is_a_symmetric_split_view() {
        let a = checkpoint(b"j", 4, b"e4-alice", 1);
        let b = checkpoint(b"j", 4, b"e4-bob", 1);
        let ab = compare_checkpoint_heads(&a, &b);
        let ba = compare_checkpoint_heads(&b, &a);
        assert_eq!(ab, ba);
        let HeadComparison::SplitView(proof) = ab else {
            panic!("expected a split view, got {ab:?}");
        };
        assert_eq!(proof.journal_id, eid(b"j"));
        assert_eq!(proof.checkpoint_seq, 4);
        assert!(proof.first_digest < proof.second_digest);
        let digests = BTreeSet::from([a.attestation_digest(), b.attestation_digest()]);
        assert_eq!(
            digests,
            BTreeSet::from([proof.first_digest, proof.second_digest])
        );
        assert!(proof.equivocating_witnesses.is_empty());
    }

    #[test]
    fn conflicting_chain_accumulator_alone_is_a_split_view() {
        let a = checkpoint(b"j", 4, b"e4", 1);
        let b = checkpoint(b"j", 4, b"e4", 2);
        assert!(matches!(
            compare_checkpoint_heads(&a, &b),
            HeadComparison::SplitView(_)
        ));
    }

    #[test]
    fn only_witnesses_that_validly_signed_both_sides_are_named() {
        let both = witness(1);
        let only_alice = witness(2);
        let only_bob = witness(3);
        let a = attest(checkpoint(b"j", 4, b"e4-alice", 1), &[&both, &only_alice]);
        let mut b = attest(checkpoint(b"j", 4, b"e4-bob", 1), &[&both, &only_bob]);
        // A forged attestation claiming `only_alice` on Bob's view: the key is
        // real but the signature covers Alice's digest, so it must not count.
        let forged = a
            .witness_sigs
            .iter()
            .find(|att| att.key == only_alice.verifying_key().to_bytes())
            .copied()
            .expect("alice attestation");
        b.witness_sigs.push(forged);

        let HeadComparison::SplitView(proof) = compare_checkpoint_heads(&a, &b) else {
            panic!("expected a split view");
        };
        assert_eq!(
            proof.equivocating_witnesses,
            BTreeSet::from([both.verifying_key().to_bytes()])
        );
    }
}
