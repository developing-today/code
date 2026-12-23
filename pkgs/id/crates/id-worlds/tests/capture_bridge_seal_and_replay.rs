//! The flat-file capture bridge (#21503): frames sealed into blob segments
//! committed by one signed journal entry each, replayed exactly, with
//! crash recovery and fail-closed tamper detection.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    missing_docs
)]

use std::fs::OpenOptions;
use std::io::{Seek, SeekFrom, Write};

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, JournalStatus, OpenedJournalGenesis, WriterSetSpec,
    fold_strict_chain,
};
use id_core::signed_envelope::LogicalGraphId;
use id_worlds::capture_bridge::{
    CaptureConfig, CaptureError, CaptureRing, MAX_FRAME_BYTES, MAX_VERIFY_BATCH_SEGMENTS,
    ReplayBatchError, ReplayCursor, ReplaySegmentRef, SealedSegment, SegmentSealer, genesis_state,
};

const MAC_KEY: [u8; 32] = [7u8; 32];

const fn graph() -> LogicalGraphId {
    LogicalGraphId::new([9u8; 32])
}

fn writer() -> SigningKey {
    SigningKey::from_bytes(&[41u8; 32])
}

fn writer_set() -> WriterSetSpec {
    WriterSetSpec {
        epoch: 0,
        writers: std::iter::once(writer().verifying_key().to_bytes()).collect(),
    }
}

fn genesis() -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::Session {
            session_id: "capture".to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"sim"),
        initial_writer_set: writer_set(),
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 8,
            quorum_m: 1,
            witness_keys: std::iter::once(writer().verifying_key().to_bytes()).collect(),
        },
    }
    .sign(graph(), "ctx", "writer", &writer())
    .unwrap()
}

fn new_sealer(genesis: &OpenedJournalGenesis) -> SegmentSealer {
    SegmentSealer::new(
        graph(),
        genesis.id,
        JournalMode::StrictChain,
        writer_set(),
        writer(),
    )
}

fn frame(i: u64) -> Vec<u8> {
    // Variable-length, partly repetitive frames, like input or telemetry.
    let mut f = i.to_le_bytes().to_vec();
    f.extend(std::iter::repeat_n((i % 251) as u8, (i % 40) as usize));
    f
}

fn replay_all(genesis: &OpenedJournalGenesis, sealed: &[SealedSegment]) -> Vec<Vec<u8>> {
    let mut cursor = ReplayCursor::new(&genesis.id);
    let mut frames = Vec::new();
    for s in sealed {
        frames.extend(cursor.apply(&s.entry, &s.blob, &s.bytes).unwrap().frames);
    }
    frames
}

#[test]
fn frames_seal_into_signed_segments_and_replay_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let config = CaptureConfig {
        seal_every_frames: 256,
        seal_every_ms: 60_000,
    };
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        config,
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();

    let mut sealed = Vec::new();
    let total = 600u64;
    for i in 1..=total {
        assert_eq!(ring.append(&frame(i), i).unwrap(), i);
        if ring.should_seal(i) {
            sealed.push(ring.seal(&mut journal).unwrap());
        }
    }
    assert_eq!(sealed.len(), 2, "two full segments of 256");
    sealed.push(ring.seal(&mut journal).unwrap());
    assert!(matches!(
        ring.seal(&mut journal),
        Err(CaptureError::EmptySegment)
    ));

    let ranges: Vec<_> = sealed
        .iter()
        .map(|s| (s.commit.first_seq, s.commit.last_seq()))
        .collect();
    assert_eq!(ranges, vec![(1, 256), (257, 512), (513, 600)]);
    for s in &sealed {
        assert_eq!(s.blob.blob.byte_len, s.bytes.len() as u64);
        s.blob.blob.verify_bytes(&s.bytes).unwrap();
    }

    let expected: Vec<_> = (1..=total).map(frame).collect();
    assert_eq!(replay_all(&genesis, &sealed), expected);

    // One signed entry per segment, folding as a clean strict chain.
    let entries: Vec<_> = sealed.iter().map(|s| s.entry.clone()).collect();
    let fold = fold_strict_chain(
        &genesis,
        &entries,
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert!(matches!(
        fold.status,
        JournalStatus::Clean { head_seq: 3, .. }
    ));
    assert_eq!(ring.state(), sealed[2].commit.state);
}

#[test]
fn persisted_replay_cursor_resumes_at_each_sealed_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let config = CaptureConfig {
        seal_every_frames: 3,
        seal_every_ms: 60_000,
    };
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        config,
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    let input: Vec<_> = (1..=10).map(frame).collect();
    let mut sealed = Vec::new();
    for (i, bytes) in input.iter().enumerate() {
        let seq = i as u64 + 1;
        assert_eq!(ring.append(bytes, seq).unwrap(), seq);
        if ring.should_seal(seq) {
            sealed.push(ring.seal(&mut journal).unwrap());
        }
    }
    sealed.push(ring.seal(&mut journal).unwrap());
    assert_eq!(sealed.len(), 4);
    drop(ring);

    // The caller still verifies the journal; stored cursor bytes alone carry
    // no authenticity or writer authority.
    let entries: Vec<_> = sealed.iter().map(|s| s.entry.clone()).collect();
    let fold = fold_strict_chain(
        &genesis,
        &entries,
        None,
        None,
        None,
        CheckpointTrustPolicy::FullChainOnly,
    )
    .unwrap();
    assert!(matches!(
        fold.status,
        JournalStatus::Clean { head_seq: 4, .. }
    ));

    let mut uninterrupted = ReplayCursor::new(&genesis.id);
    let mut output = Vec::new();
    for segment in &sealed {
        output.extend(
            uninterrupted
                .apply(&segment.entry, &segment.blob, &segment.bytes)
                .unwrap()
                .frames,
        );
    }
    assert_eq!(output, input);
    for cut in 1..sealed.len() {
        let mut prefix = ReplayCursor::new(&genesis.id);
        let mut seen = 0;
        for segment in &sealed[..cut] {
            seen += prefix
                .apply(&segment.entry, &segment.blob, &segment.bytes)
                .unwrap()
                .frames
                .len();
        }
        assert_eq!(seen, cut * 3);
        let path = dir.path().join(format!("checkpoint-{cut}"));
        let mut bytes = prefix.next_seq().to_le_bytes().to_vec();
        bytes.extend_from_slice(&prefix.state());
        std::fs::write(&path, bytes).unwrap();
        let saved = std::fs::read(&path).unwrap();
        let mut suffix_cursor = ReplayCursor::resume(
            u64::from_le_bytes(saved[..8].try_into().unwrap()),
            saved[8..].try_into().unwrap(),
        );
        assert_eq!(suffix_cursor.next_seq(), seen as u64 + 1);
        let mut suffix = Vec::new();
        for segment in &sealed[cut..] {
            suffix.extend(
                suffix_cursor
                    .apply(&segment.entry, &segment.blob, &segment.bytes)
                    .unwrap()
                    .frames,
            );
        }
        assert_eq!(suffix.as_slice(), &output[seen..]);
        assert_eq!(suffix_cursor, uninterrupted);
        eprintln!(
            "CAPTURE_CURSOR_RESUME_OK cut={cut} prefix={seen} suffix={}",
            suffix.len()
        );
    }
}

#[test]
fn time_bound_seals_a_short_segment() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let config = CaptureConfig {
        seal_every_frames: 256,
        seal_every_ms: 2_000,
    };
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        config,
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    assert!(!ring.should_seal(10_000), "an empty ring never seals");
    ring.append(&frame(1), 1_000).unwrap();
    ring.append(&frame(2), 2_500).unwrap();
    assert!(!ring.should_seal(2_999));
    assert!(ring.should_seal(3_000));
    let s = ring.seal(&mut journal).unwrap();
    assert_eq!((s.commit.first_seq, s.commit.frame_count), (1, 2));
    assert!(!ring.should_seal(1_000_000));
    assert_eq!(journal.next_entry_seq(), 2);
    assert_eq!(journal.head(), s.entry.id);
}

#[test]
fn recovery_keeps_flushed_frames_and_drops_a_torn_tail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ring");
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let config = CaptureConfig::DEFAULT;

    let mut ring =
        CaptureRing::create(&path, MAC_KEY, config, 1, genesis_state(&genesis.id)).unwrap();
    let mut sealed = Vec::new();
    for i in 1..=300 {
        ring.append(&frame(i), 0).unwrap();
        if ring.should_seal(0) {
            sealed.push(ring.seal(&mut journal).unwrap());
        }
    }
    ring.sync().unwrap();
    drop(ring);

    // A crash mid-write leaves a partial record at the tail.
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(&301u64.to_le_bytes()).unwrap();
    file.write_all(&100u32.to_le_bytes()).unwrap();
    file.write_all(&[1, 2, 3]).unwrap();
    drop(file);

    let (mut ring, recovery) = CaptureRing::recover(&path, MAC_KEY, config, 5).unwrap();
    assert_eq!(recovery.frames_recovered, 300 - 256);
    assert_eq!(recovery.torn_bytes_dropped, 15);
    assert_eq!(ring.next_seq(), 301);
    for i in 301..=320 {
        assert_eq!(ring.append(&frame(i), 6).unwrap(), i);
    }
    sealed.push(ring.seal(&mut journal).unwrap());

    let expected: Vec<_> = (1..=320).map(frame).collect();
    assert_eq!(replay_all(&genesis, &sealed), expected);

    // Recovering a cleanly sealed ring finds nothing pending.
    drop(ring);
    let (ring, recovery) = CaptureRing::recover(&path, MAC_KEY, config, 7).unwrap();
    assert_eq!(recovery.frames_recovered, 0);
    assert_eq!(recovery.torn_bytes_dropped, 0);
    assert_eq!(ring.next_seq(), 321);
}

#[test]
fn recovery_fails_closed_on_an_altered_record_or_wrong_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ring");
    let genesis = genesis();
    let config = CaptureConfig::DEFAULT;
    let mut ring =
        CaptureRing::create(&path, MAC_KEY, config, 1, genesis_state(&genesis.id)).unwrap();
    for i in 1..=10 {
        ring.append(&frame(i), 0).unwrap();
    }
    ring.sync().unwrap();
    drop(ring);

    let err = CaptureRing::recover(&path, [8u8; 32], config, 0).unwrap_err();
    assert!(matches!(err, CaptureError::Tampered { seq: 1 }));
    assert_eq!(err.class(), "tampered");

    // Flip one byte inside the third frame (header 48, records 44 + len).
    let mut data = std::fs::read(&path).unwrap();
    let mut file = OpenOptions::new().write(true).open(&path).unwrap();
    let offset = 48 + (44 + frame(1).len()) + (44 + frame(2).len()) + 12;
    data[offset] ^= 0xff;
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(&data).unwrap();
    drop(file);
    assert!(matches!(
        CaptureRing::recover(&path, MAC_KEY, config, 0),
        Err(CaptureError::Tampered { seq: 3 })
    ));
}

#[test]
fn replay_rejects_swapped_altered_or_out_of_order_segments() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let config = CaptureConfig {
        seal_every_frames: 4,
        seal_every_ms: 60_000,
    };
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        config,
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    let mut sealed = Vec::new();
    for i in 1..=8 {
        ring.append(&frame(i), 0).unwrap();
        if ring.should_seal(0) {
            sealed.push(ring.seal(&mut journal).unwrap());
        }
    }
    let (a, b) = (&sealed[0], &sealed[1]);

    // Altered bytes no longer match the signed blob object.
    let mut altered = a.bytes.clone();
    *altered.last_mut().unwrap() ^= 1;
    let err = ReplayCursor::new(&genesis.id)
        .apply(&a.entry, &a.blob, &altered)
        .unwrap_err();
    assert_eq!(err.class(), "blob");

    // An entry paired with another segment's blob is refused.
    let err = ReplayCursor::new(&genesis.id)
        .apply(&a.entry, &b.blob, &b.bytes)
        .unwrap_err();
    assert_eq!(err.class(), "mismatch");

    // Skipping the first segment breaks continuity.
    let err = ReplayCursor::new(&genesis.id)
        .apply(&b.entry, &b.blob, &b.bytes)
        .unwrap_err();
    assert!(matches!(
        err,
        CaptureError::Discontinuous {
            expected: 1,
            found: 5
        }
    ));

    // A resumed cursor with the wrong state refuses the next segment.
    let err = ReplayCursor::resume(5, [0u8; 32])
        .apply(&b.entry, &b.blob, &b.bytes)
        .unwrap_err();
    assert_eq!(err.class(), "mismatch");
    // ... and with the right state accepts it.
    let resumed = ReplayCursor::resume(5, a.commit.state)
        .apply(&b.entry, &b.blob, &b.bytes)
        .unwrap();
    assert_eq!(resumed.frames, (5..=8).map(frame).collect::<Vec<_>>());

    // A journal entry that is not a capture segment is refused.
    let other = JournalEntry {
        journal_id: genesis.id,
        seq: 3,
        prev: vec![b.entry.id],
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(encode_canonical(&Value::UInt(1)).unwrap()),
    }
    .sign(graph(), "ctx", "writer", &writer())
    .unwrap();
    let err = ReplayCursor::new(&genesis.id)
        .apply(&other, &a.blob, &a.bytes)
        .unwrap_err();
    assert_eq!(err.class(), "not_a_segment");
}

#[test]
fn oversize_frames_and_foreign_signers_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        CaptureConfig::DEFAULT,
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    let err = ring.append(&vec![0u8; 64 * 1024 + 1], 0).unwrap_err();
    assert_eq!(err.class(), "frame_too_large");
    ring.append(&frame(1), 0).unwrap();

    // A sealer whose key is not in the writer set cannot seal, and the
    // pending frame survives the failed seal.
    let mut rogue = SegmentSealer::new(
        graph(),
        genesis.id,
        JournalMode::StrictChain,
        writer_set(),
        SigningKey::from_bytes(&[42u8; 32]),
    );
    let err = ring.seal(&mut rogue).unwrap_err();
    assert_eq!(err.class(), "journal");
    assert_eq!(ring.pending().len(), 1);
    let s = ring.seal(&mut new_sealer(&genesis)).unwrap();
    assert_eq!(s.commit.frame_count, 1);
}

#[test]
fn replay_reads_empty_and_full_frames_in_the_same_segment() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        CaptureConfig::default(),
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    let full = (0..MAX_FRAME_BYTES).map(|i| (i % 251) as u8).collect();
    let expected = vec![Vec::new(), full, vec![1, 2], Vec::new()];
    for (i, bytes) in expected.iter().enumerate() {
        let seq = i as u64 + 1;
        assert_eq!(ring.append(bytes, seq).unwrap(), seq);
    }
    let sealed = ring.seal(&mut journal).unwrap();
    let mut cursor = ReplayCursor::new(&genesis.id);
    let actual = cursor
        .apply(&sealed.entry, &sealed.blob, &sealed.bytes)
        .unwrap();
    assert_eq!(actual.frames, expected);
    assert_eq!(cursor.next_seq(), 5);
    assert_eq!(cursor.state(), sealed.commit.state);
}

#[test]
fn verifying_a_segment_without_frames_keeps_the_same_replay_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        CaptureConfig::default(),
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    ring.append(b"first", 1).unwrap();
    ring.append(b"", 2).unwrap();
    let first = ring.seal(&mut journal).unwrap();
    ring.append(b"third", 3).unwrap();
    let second = ring.seal(&mut journal).unwrap();

    let mut verifier = ReplayCursor::new(&genesis.id);
    let mut player = ReplayCursor::new(&genesis.id);
    let commitment = verifier
        .verify(&first.entry, &first.blob, &first.bytes)
        .unwrap();
    let replayed = player
        .apply(&first.entry, &first.blob, &first.bytes)
        .unwrap();
    assert_eq!(commitment, replayed.commit);
    assert_eq!(verifier, player);
    assert_eq!(verifier.next_seq(), 3);
    let continued = verifier
        .apply(&second.entry, &second.blob, &second.bytes)
        .unwrap();
    assert_eq!(continued.frames, vec![b"third".to_vec()]);
    assert_eq!(verifier.state(), second.commit.state);
}

#[test]
fn verification_batch_rolls_back_on_a_late_gap_and_matches_sequential_replay() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        CaptureConfig::default(),
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    ring.append(b"first", 1).unwrap();
    let first = ring.seal(&mut journal).unwrap();
    ring.append(b"second", 2).unwrap();
    let second = ring.seal(&mut journal).unwrap();

    let one = ReplaySegmentRef {
        entry: &first.entry,
        blob: &first.blob,
        bytes: &first.bytes,
    };
    let two = ReplaySegmentRef {
        entry: &second.entry,
        blob: &second.blob,
        bytes: &second.bytes,
    };
    let start = ReplayCursor::new(&genesis.id);
    let mut cursor = start;
    assert!(matches!(
        cursor.verify_batch(&[one, one], usize::MAX),
        Err(ReplayBatchError::Segment {
            index: 1,
            error: CaptureError::Discontinuous { .. }
        })
    ));
    assert_eq!(cursor, start);
    let commits = cursor
        .verify_batch(&[one, two], first.bytes.len() + second.bytes.len())
        .unwrap();
    assert_eq!(commits, [first.commit, second.commit]);
    let mut sequential = start;
    sequential.verify(one.entry, one.blob, one.bytes).unwrap();
    sequential.verify(two.entry, two.blob, two.bytes).unwrap();
    assert_eq!(cursor, sequential);
}

#[test]
fn verification_batch_refuses_limits_without_advancing() {
    let dir = tempfile::tempdir().unwrap();
    let genesis = genesis();
    let mut journal = new_sealer(&genesis);
    let mut ring = CaptureRing::create(
        dir.path().join("ring"),
        MAC_KEY,
        CaptureConfig::default(),
        1,
        genesis_state(&genesis.id),
    )
    .unwrap();
    ring.append(b"first", 1).unwrap();
    let sealed = ring.seal(&mut journal).unwrap();
    let segment = ReplaySegmentRef {
        entry: &sealed.entry,
        blob: &sealed.blob,
        bytes: &sealed.bytes,
    };
    let start = ReplayCursor::new(&genesis.id);
    let mut cursor = start;
    assert!(matches!(
        cursor.verify_batch(&[segment; MAX_VERIFY_BATCH_SEGMENTS + 1], usize::MAX),
        Err(ReplayBatchError::TooManySegments)
    ));
    assert!(matches!(
        cursor.verify_batch(&[segment], sealed.bytes.len() - 1),
        Err(ReplayBatchError::ByteBudget)
    ));
    assert!(cursor.verify_batch(&[], 0).unwrap().is_empty());
    assert_eq!(cursor, start);
}
