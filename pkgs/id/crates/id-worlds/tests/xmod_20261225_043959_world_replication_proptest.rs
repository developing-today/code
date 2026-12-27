// ABI scope: host-side Rust property-based integration test for
// `id_worlds::world::replication`; defines no C/WASM FFI exports or Roc
// platform shims.

use ed25519_dalek::SigningKey;
use id_worlds::world::{
    JOURNAL_VERSION, JournalEntry, MAX_JOURNAL_VERSION, MAX_REPLICATION_FRAME_BYTES,
    MAX_REPLICATION_PAYLOAD_BYTES, REPLICATION_DOMAIN, REPLICATION_ENVELOPE_VERSION,
    REPLICATION_FRAME_MAGIC, ReplicationEnvelope, ReplicationError, ReplicationKind,
    ReplicationTracker, SESSION_NONCE_BYTES, SignedReplicationEnvelope, advance_cursor,
    chain_base_cursor, frame_digest, journal_entry_line, payload_digest, split_entry_payload,
};
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn replication_cursor_base_domain_separation_and_length_prefixed_advance(
        world_a in world_id_strategy(),
        world_b in world_id_strategy(),
        source_seed in any::<u8>(),
        header_version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
        part_a in prop::collection::vec(any::<u8>(), 1..32),
        part_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let source = SigningKey::from_bytes(&[source_seed; 32]).verifying_key().to_bytes();
        let base_a = chain_base_cursor(&world_a, &source, header_version);
        prop_assert!(base_a.is_base());
        prop_assert_eq!(base_a.ordinal, 0);
        prop_assert_eq!(base_a.entries_ahead_of(&base_a), Some(0));

        let base_b = chain_base_cursor(&world_b, &source, header_version);
        if world_a != world_b {
            prop_assert_ne!(base_a.digest, base_b.digest);
        } else {
            prop_assert_eq!(base_a, base_b);
        }

        // Length-prefixed chaining separates two entries from their concatenation.
        let step1 = advance_cursor(base_a, &part_a);
        let step2 = advance_cursor(step1, &part_b);
        let mut concat = Vec::with_capacity(part_a.len() + part_b.len());
        concat.extend_from_slice(&part_a);
        concat.extend_from_slice(&part_b);
        let single = advance_cursor(base_a, &concat);

        prop_assert_eq!(step2.ordinal, 2);
        prop_assert_eq!(single.ordinal, 1);
        prop_assert_ne!(step2.digest, single.digest);
        prop_assert_eq!(step2.entries_ahead_of(&base_a), Some(2));
        prop_assert_eq!(base_a.entries_ahead_of(&step2), None);
    }

    #[test]
    fn replication_split_entry_payload_preserves_bytes_and_boundaries(
        lines in prop::collection::vec("[a-z0-9{}\":, ]{1,64}", 0..24),
    ) {
        let mut payload = Vec::new();
        for line in &lines {
            payload.extend_from_slice(line.as_bytes());
            payload.push(b'\n');
        }

        let Ok(chunks) = split_entry_payload(&payload) else {
            return Err(TestCaseError::fail("valid newline-delimited payload should split"));
        };
        if lines.is_empty() {
            prop_assert!(chunks.is_empty());
        } else {
            let mut reassembled = Vec::new();
            for chunk in &chunks {
                prop_assert!(!chunk.is_empty());
                prop_assert!(chunk.len() <= MAX_REPLICATION_PAYLOAD_BYTES);
                prop_assert!(chunk.ends_with(b"\n"));
                reassembled.extend_from_slice(chunk);
            }
            prop_assert_eq!(reassembled, payload.clone());
        }

        // Non-empty payload missing trailing newline is always MalformedPayload.
        if !lines.is_empty() {
            let truncated = &payload[..payload.len() - 1];
            prop_assert_eq!(
                split_entry_payload(truncated),
                Err(ReplicationError::MalformedPayload)
            );
        }
    }

    #[test]
    fn replication_tracker_full_snapshot_sidecar_terminal_and_tamper_guards(
        world_id in world_id_strategy(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        header_version in JOURNAL_VERSION..=MAX_JOURNAL_VERSION,
        dir_bytes in prop::collection::vec(any::<u8>(), 0..64),
        mod_bytes in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert!(!REPLICATION_DOMAIN.is_empty());
        prop_assert_eq!(REPLICATION_ENVELOPE_VERSION, 1);
        prop_assert_eq!(REPLICATION_FRAME_MAGIC, b"id-world-replication/v1\n");
        prop_assert!(MAX_REPLICATION_FRAME_BYTES > MAX_REPLICATION_PAYLOAD_BYTES);

        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let source = key.verifying_key().to_bytes();
        let Ok(mut tracker) = ReplicationTracker::new(&world_id, source, header_version, nonce) else {
            return Err(TestCaseError::fail("valid tracker construction should succeed"));
        };
        prop_assert_eq!(tracker.header_version(), header_version);
        prop_assert!(tracker.cursor().is_base());

        let created_line = journal_entry_line(&JournalEntry::Created {
            version: header_version,
            world_id: world_id.clone(),
        });
        let Ok(snap_env) = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            header_version,
            nonce,
            [0_u8; 32],
            created_line.clone(),
        ) else {
            return Err(TestCaseError::fail("snapshot envelope construction failed"));
        };
        prop_assert_eq!(snap_env.entry_count(), 1);
        prop_assert_eq!(snap_env.payload_digest, payload_digest(&created_line));

        let Some(signed_snap) = SignedReplicationEnvelope::sign(snap_env, &key) else {
            return Err(TestCaseError::fail("snapshot signing failed"));
        };
        prop_assert!(signed_snap.verify_signature().is_ok());
        let Ok(snap_frame) = signed_snap.encode_frame() else {
            return Err(TestCaseError::fail("snapshot encode_frame failed"));
        };
        prop_assert_eq!(SignedReplicationEnvelope::decode_frame(&snap_frame), Some(signed_snap));

        // Trailing bytes after a valid frame must be rejected by decode_frame.
        let mut suffixed = snap_frame.clone();
        suffixed.push(0xFF);
        prop_assert!(SignedReplicationEnvelope::decode_frame(&suffixed).is_none());

        // Accept snapshot.
        let Ok(acc_snap) = tracker.accept(&snap_frame) else {
            return Err(TestCaseError::fail("tracker should accept valid snapshot"));
        };
        prop_assert_eq!(acc_snap.kind, ReplicationKind::Snapshot);
        prop_assert_eq!(acc_snap.cursor_after, tracker.cursor());
        prop_assert_eq!(tracker.cursor().ordinal, 1);

        // Wrong-nonce frame must be rejected without advancing cursor.
        let mut wrong_nonce = nonce;
        wrong_nonce[0] ^= 0x01;
        let bad_nonce_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            header_version,
            wrong_nonce,
            tracker.cursor(),
            frame_digest(&snap_frame),
        );
        let Some(bad_nonce_signed) = SignedReplicationEnvelope::sign(bad_nonce_env, &key) else {
            return Err(TestCaseError::fail("terminal signing failed"));
        };
        let Ok(bad_nonce_frame) = bad_nonce_signed.encode_frame() else {
            return Err(TestCaseError::fail("terminal encode failed"));
        };
        let cursor_before_refusal = tracker.cursor();
        prop_assert_eq!(
            tracker.accept(&bad_nonce_frame),
            Err(ReplicationError::NonceMismatch)
        );
        prop_assert_eq!(tracker.cursor(), cursor_before_refusal);

        // Directory sidecar -> Module sidecar -> Terminal commit chain.
        let dir_env = ReplicationEnvelope::directory(
            &world_id,
            source,
            header_version,
            nonce,
            tracker.cursor(),
            frame_digest(&snap_frame),
            dir_bytes.clone(),
        );
        let Some(dir_signed) = SignedReplicationEnvelope::sign(dir_env, &key) else {
            return Err(TestCaseError::fail("directory signing failed"));
        };
        let Ok(dir_frame) = dir_signed.encode_frame() else {
            return Err(TestCaseError::fail("directory encode failed"));
        };
        let Ok(acc_dir) = tracker.accept(&dir_frame) else {
            return Err(TestCaseError::fail("tracker should accept directory sidecar"));
        };
        prop_assert_eq!(acc_dir.kind, ReplicationKind::Directory);
        prop_assert_eq!(acc_dir.payload, dir_bytes);
        prop_assert_eq!(tracker.cursor(), cursor_before_refusal);

        let mod_env = ReplicationEnvelope::module(
            &world_id,
            source,
            header_version,
            nonce,
            tracker.cursor(),
            frame_digest(&dir_frame),
            mod_bytes.clone(),
        );
        let Some(mod_signed) = SignedReplicationEnvelope::sign(mod_env, &key) else {
            return Err(TestCaseError::fail("module signing failed"));
        };
        let Ok(mod_frame) = mod_signed.encode_frame() else {
            return Err(TestCaseError::fail("module encode failed"));
        };
        let Ok(acc_mod) = tracker.accept(&mod_frame) else {
            return Err(TestCaseError::fail("tracker should accept module sidecar"));
        };
        prop_assert_eq!(acc_mod.kind, ReplicationKind::Module);
        prop_assert_eq!(acc_mod.payload, mod_bytes);

        let term_env = ReplicationEnvelope::terminal(
            &world_id,
            source,
            header_version,
            nonce,
            tracker.cursor(),
            frame_digest(&mod_frame),
        );
        let Some(term_signed) = SignedReplicationEnvelope::sign(term_env, &key) else {
            return Err(TestCaseError::fail("terminal signing failed"));
        };
        let Ok(term_frame) = term_signed.encode_frame() else {
            return Err(TestCaseError::fail("terminal encode failed"));
        };
        let Ok(acc_term) = tracker.accept(&term_frame) else {
            return Err(TestCaseError::fail("tracker should accept terminal frame"));
        };
        prop_assert_eq!(acc_term.kind, ReplicationKind::Terminal);
        prop_assert!(acc_term.payload.is_empty());
        prop_assert_eq!(acc_term.cursor_after, cursor_before_refusal);
    }

    #[test]
    fn replication_tracker_rejects_invalid_and_downgrade_versions(
        world_id in world_id_strategy(),
        key_seed in any::<u8>(),
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
        extra in 1_u32..100,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let source = key.verifying_key().to_bytes();

        prop_assert!(matches!(
            ReplicationTracker::new(&world_id, source, 0, nonce),
            Err(ReplicationError::UnsupportedJournalVersion(0))
        ));
        let too_high = MAX_JOURNAL_VERSION.saturating_add(extra);
        prop_assert!(matches!(
            ReplicationTracker::new(&world_id, source, too_high, nonce),
            Err(ReplicationError::UnsupportedJournalVersion(v)) if v == too_high
        ));

        if MAX_JOURNAL_VERSION > JOURNAL_VERSION {
            let Ok(mut tracker) =
                ReplicationTracker::new(&world_id, source, MAX_JOURNAL_VERSION, nonce)
            else {
                return Err(TestCaseError::fail("tracker at MAX_JOURNAL_VERSION should build"));
            };
            let lower_line = journal_entry_line(&JournalEntry::Created {
                version: JOURNAL_VERSION,
                world_id: world_id.clone(),
            });
            let Ok(lower_snap) = ReplicationEnvelope::snapshot(
                &world_id,
                source,
                JOURNAL_VERSION,
                nonce,
                [0_u8; 32],
                lower_line,
            ) else {
                return Err(TestCaseError::fail("lower snapshot build failed"));
            };
            let Some(lower_signed) = SignedReplicationEnvelope::sign(lower_snap, &key) else {
                return Err(TestCaseError::fail("lower snapshot sign failed"));
            };
            let Ok(lower_frame) = lower_signed.encode_frame() else {
                return Err(TestCaseError::fail("lower snapshot encode failed"));
            };
            prop_assert_eq!(
                tracker.accept(&lower_frame),
                Err(ReplicationError::HeaderVersionChanged)
            );
            prop_assert_eq!(tracker.header_version(), MAX_JOURNAL_VERSION);
        }
    }
}

#[test]
fn replication_kind_predicates_partition_all_variants() {
    let all = [
        ReplicationKind::Snapshot,
        ReplicationKind::Tail,
        ReplicationKind::Directory,
        ReplicationKind::Module,
        ReplicationKind::Terminal,
    ];
    for kind in all {
        let count = usize::from(kind.carries_journal_entries())
            + usize::from(kind.is_sidecar_chunk())
            + usize::from(kind.is_terminal());
        assert_eq!(count, 1);
    }
}
