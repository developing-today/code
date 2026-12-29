//! Defensive offline-replay adversarial verification tests for
//! `id_core::graph::journal_archive` (Refs #27653).
//!
//! Exercises wire framing fail-closed decoding (bad magic, truncation at every
//! boundary, trailing bytes, oversized genesis/record-count caps, unknown record
//! tags), out-of-order witness rotation and prune tombstone replay promotion,
//! unplaced future-epoch records when a predecessor rotation is withheld,
//! cross-journal / wrong-scope / tampered-signature record rejection, and
//! wrong-domain genesis envelope rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalGenesis, JournalMode, JournalScope, OpenedJournalGenesis,
    WriterSetSpec,
};
use id_core::graph::journal_archive::{
    ArchiveError, JOURNAL_ARCHIVE_MAGIC, JournalArchive, MAX_ARCHIVE_ITEM_BYTES,
    MAX_ARCHIVE_RECORDS, verify_archive,
};
use id_core::graph::journal_gossip::GossipRecord;
use id_core::graph::journal_handover::{
    JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::graph::journal_reconcile::{WriterKeyFence, journal_scope_digest};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(3);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xA5;
    SigningKey::from_bytes(&bytes)
}

fn env_id(tag: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [tag; DIGEST_BYTES],
    ))
}

fn policy_for(witness: &SigningKey) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries: 64,
        quorum_m: 1,
        witness_keys: std::iter::once(witness.verifying_key().to_bytes()).collect(),
    }
}

fn make_signed_genesis(
    writer: &SigningKey,
    witness0: &SigningKey,
    session_id: &str,
) -> OpenedJournalGenesis {
    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: session_id.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"journal-archive-adversarial-app-v1"),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy_for(witness0),
    };
    genesis
        .sign(
            LogicalGraphId::new([0x11; 32]),
            "archive/test",
            "writer-0",
            writer,
        )
        .unwrap()
}

fn make_handover(
    journal_id: EnvelopeId,
    from_epoch: u64,
    prev_handover_id: Option<id_core::graph::journal_handover::HandoverId>,
    anchor_seq: u64,
    anchor_tag: u8,
    outgoing_policy: &JournalCheckpointPolicy,
    outgoing_witness: &SigningKey,
    incoming_policy: JournalCheckpointPolicy,
    incoming_witness: &SigningKey,
) -> WitnessHandoverCheckpoint {
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id,
        from_epoch,
        to_epoch: from_epoch + 1,
        prev_handover_id,
        anchor_seq,
        anchor_entry_id: env_id(anchor_tag),
        anchor_chain_acc_hash: [anchor_tag; DIGEST_BYTES],
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy: incoming_policy,
        reason: format!("offline-replay rotation {from_epoch}->{}", from_epoch + 1),
    };
    WitnessHandoverCheckpoint::sign(
        payload,
        outgoing_policy,
        &[outgoing_witness],
        &[incoming_witness],
    )
    .unwrap()
}

fn make_prune(
    journal_id: EnvelopeId,
    pruned_through_seq: u64,
    anchor_tag: u8,
    witness_epoch: u64,
    policy: &JournalCheckpointPolicy,
    witness: &SigningKey,
) -> PrefixPruneTombstone {
    let payload = PrefixPrunePayload::from_anchor(
        journal_id,
        pruned_through_seq,
        env_id(anchor_tag),
        [anchor_tag; DIGEST_BYTES],
        witness_epoch,
        policy,
        None,
        None,
        "offline-replay prefix prune",
    )
    .unwrap();
    PrefixPruneTombstone::sign(payload, witness_epoch, policy, &[witness]).unwrap()
}

#[test]
fn offline_replay_decode_rejects_bad_magic_truncation_trailing_and_oversized_frames() {
    let writer = signing_key(1);
    let witness0 = signing_key(2);
    let opened = make_signed_genesis(&writer, &witness0, "sess-decode");

    // Empty and wrong-magic inputs fail with BadMagic.
    assert!(matches!(
        JournalArchive::decode(&[]),
        Err(ArchiveError::BadMagic)
    ));
    assert!(matches!(
        JournalArchive::decode(b"IDJARC99\x00\x00\x00\x00"),
        Err(ArchiveError::BadMagic)
    ));

    // Encode a valid archive with one fence record, then test truncation and trailing bytes.
    let scope_digest = journal_scope_digest(&opened.genesis.scope).unwrap();
    let fence = WriterKeyFence {
        journal_id: opened.id,
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 4,
    };
    let archive = JournalArchive {
        genesis: opened.envelope.clone(),
        records: vec![GossipRecord::Fence(fence)],
    };
    let wire = archive.encode().unwrap();
    assert_eq!(JournalArchive::decode(&wire).unwrap(), archive);

    // Truncating at key offsets (mid-len, mid-genesis, missing count, mid-record) fails with Truncated.
    for cut in [8usize, 10, 14, wire.len() - 6, wire.len() - 1] {
        assert!(
            matches!(
                JournalArchive::decode(&wire[..cut]),
                Err(ArchiveError::Truncated)
            ),
            "expected Truncated at slice length {cut}"
        );
    }

    // Any trailing byte fails closed with Trailing.
    let mut with_trailing = wire.clone();
    with_trailing.push(0x00);
    assert!(matches!(
        JournalArchive::decode(&with_trailing),
        Err(ArchiveError::Trailing)
    ));

    // Oversized genesis item length (> MAX_ARCHIVE_ITEM_BYTES) fails closed before allocation.
    let mut oversized_item = JOURNAL_ARCHIVE_MAGIC.to_vec();
    oversized_item.extend_from_slice(&((MAX_ARCHIVE_ITEM_BYTES as u32) + 1).to_be_bytes());
    assert!(matches!(
        JournalArchive::decode(&oversized_item),
        Err(ArchiveError::TooLarge(n)) if n == MAX_ARCHIVE_ITEM_BYTES + 1
    ));

    // Oversized record count (> MAX_ARCHIVE_RECORDS) fails closed before allocation.
    let genesis_bytes = opened.envelope.canonical_bytes().unwrap();
    let mut oversized_count = JOURNAL_ARCHIVE_MAGIC.to_vec();
    oversized_count.extend_from_slice(&(genesis_bytes.len() as u32).to_be_bytes());
    oversized_count.extend_from_slice(&genesis_bytes);
    oversized_count.extend_from_slice(&((MAX_ARCHIVE_RECORDS as u32) + 1).to_be_bytes());
    assert!(matches!(
        JournalArchive::decode(&oversized_count),
        Err(ArchiveError::TooLarge(n)) if n == MAX_ARCHIVE_RECORDS + 1
    ));

    // Unknown gossip record tag at index 0 fails with ArchiveError::Record { index: 0, .. }.
    let mut bad_tag = JOURNAL_ARCHIVE_MAGIC.to_vec();
    bad_tag.extend_from_slice(&(genesis_bytes.len() as u32).to_be_bytes());
    bad_tag.extend_from_slice(&genesis_bytes);
    bad_tag.extend_from_slice(&1u32.to_be_bytes());
    bad_tag.extend_from_slice(&2u32.to_be_bytes());
    bad_tag.extend_from_slice(&[0xFF, 0x00]);
    assert!(matches!(
        JournalArchive::decode(&bad_tag),
        Err(ArchiveError::Record { index: 0, .. })
    ));
}

#[test]
fn offline_replay_out_of_order_rotation_prune_and_fence_verify_completely() {
    let writer = signing_key(10);
    let w0 = signing_key(11);
    let w1 = signing_key(12);
    let opened = make_signed_genesis(&writer, &w0, "sess-out-of-order");
    let p0 = policy_for(&w0);
    let p1 = policy_for(&w1);
    let scope_digest = journal_scope_digest(&opened.genesis.scope).unwrap();

    let h01 = make_handover(opened.id, 0, None, 5, 0x21, &p0, &w0, p1.clone(), &w1);
    let prune1 = make_prune(opened.id, 12, 0x22, 1, &p1, &w1);
    let fence = WriterKeyFence {
        journal_id: opened.id,
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 15,
    };

    // Place records in reverse dependency order to prove replay_key sorting works offline.
    let archive = JournalArchive {
        genesis: opened.envelope,
        records: vec![
            GossipRecord::Fence(fence),
            GossipRecord::Prune(Box::new(prune1)),
            GossipRecord::Handover(Box::new(h01)),
        ],
    };
    let wire = archive.encode().unwrap();
    let decoded = JournalArchive::decode(&wire).unwrap();
    let report = verify_archive(&decoded, None).unwrap();

    assert!(report.is_complete());
    assert_eq!(report.journal_id, opened.id);
    assert_eq!(report.active_epoch, 1);
    assert_eq!(report.rotations, 1);
    assert_eq!(report.prunes, 1);
    assert_eq!(report.pruned_through_seq, Some(12));
    assert_eq!(report.fences, 1);
    assert_eq!(report.resolutions, 0);
    assert!(report.rejected.is_empty());
    assert_eq!(report.unplaced, 0);
}

#[test]
fn offline_replay_missing_predecessor_rotation_leaves_future_records_unplaced() {
    let writer = signing_key(20);
    let w0 = signing_key(21);
    let w1 = signing_key(22);
    let w2 = signing_key(23);
    let opened = make_signed_genesis(&writer, &w0, "sess-gap");
    let p0 = policy_for(&w0);
    let p1 = policy_for(&w1);
    let p2 = policy_for(&w2);

    // Build 0->1 and 1->2, but withhold 0->1 from the archive.
    let h01 = make_handover(opened.id, 0, None, 5, 0x31, &p0, &w0, p1.clone(), &w1);
    let h01_id = h01.handover_id().unwrap();
    let h12 = make_handover(
        opened.id,
        1,
        Some(h01_id),
        10,
        0x32,
        &p1,
        &w1,
        p2.clone(),
        &w2,
    );
    let prune2 = make_prune(opened.id, 18, 0x33, 2, &p2, &w2);

    let archive = JournalArchive {
        genesis: opened.envelope,
        records: vec![
            GossipRecord::Handover(Box::new(h12)),
            GossipRecord::Prune(Box::new(prune2)),
        ],
    };
    let report = verify_archive(&archive, None).unwrap();

    assert!(!report.is_complete());
    assert_eq!(report.active_epoch, 0);
    assert_eq!(report.rotations, 0);
    assert_eq!(report.prunes, 0);
    assert_eq!(report.pruned_through_seq, None);
    assert!(report.rejected.is_empty());
    assert_eq!(report.unplaced, 2);
}

#[test]
fn offline_replay_cross_journal_wrong_scope_and_tampered_handover_are_rejected() {
    let writer = signing_key(30);
    let w0 = signing_key(31);
    let w1 = signing_key(32);
    let opened = make_signed_genesis(&writer, &w0, "sess-reject");
    let p0 = policy_for(&w0);
    let p1 = policy_for(&w1);
    let scope_digest = journal_scope_digest(&opened.genesis.scope).unwrap();

    let good_fence = WriterKeyFence {
        journal_id: opened.id,
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 3,
    };
    let other_journal_fence = WriterKeyFence {
        journal_id: env_id(0xEE),
        scope_digest,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 4,
    };
    let mut wrong_scope = scope_digest;
    wrong_scope[0] ^= 0xFF;
    let wrong_scope_fence = WriterKeyFence {
        journal_id: opened.id,
        scope_digest: wrong_scope,
        fenced_writer_key: writer.verifying_key().to_bytes(),
        fenced_after_seq: 5,
    };
    let mut tampered_handover = make_handover(opened.id, 0, None, 6, 0x41, &p0, &w0, p1, &w1);
    tampered_handover.prev_epoch_sigs[0].signature[0] ^= 0x01;

    let archive = JournalArchive {
        genesis: opened.envelope,
        records: vec![
            GossipRecord::Fence(good_fence),
            GossipRecord::Fence(other_journal_fence),
            GossipRecord::Fence(wrong_scope_fence),
            GossipRecord::Handover(Box::new(tampered_handover)),
        ],
    };
    let report = verify_archive(&archive, None).unwrap();

    assert!(!report.is_complete());
    assert_eq!(report.fences, 1);
    assert_eq!(report.rotations, 0);
    assert_eq!(report.active_epoch, 0);
    let rejected_indices: Vec<usize> = report.rejected.iter().map(|(idx, _)| *idx).collect();
    assert_eq!(rejected_indices, vec![1, 2, 3]);
}

#[test]
fn offline_replay_wrong_domain_genesis_envelope_fails_closed() {
    let key = signing_key(40);
    let pk = key.verifying_key().to_bytes();
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: "sess-bad-domain".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"journal-archive-bad-domain"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(pk).collect(),
        },
        checkpoint_policy: policy_for(&key),
    };
    let payload = genesis.payload_bytes().unwrap();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let body = Body {
        domain: "id/not-a-journal-genesis".to_owned(),
        context: "archive/test".to_owned(),
        subject: None,
        graph: Some(LogicalGraphId::new([0x40; 32])),
        predecessor: None,
        signer_id: "writer-0".to_owned(),
        key: pk,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let forged_genesis = Envelope::sign(body, payload, &key).unwrap();
    let archive = JournalArchive {
        genesis: forged_genesis,
        records: Vec::new(),
    };
    assert!(matches!(
        verify_archive(&archive, None),
        Err(ArchiveError::Genesis(_))
    ));
}
