//! Property-based tests for `world::replica`, `world::upgrade`, and
//! `world::replication` invariants.
//!
//! Refs #20785

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::directory::Directory;
use id_worlds::world::{
    JournalEntry, MAX_PROGRAM_STATE_BYTES, MAX_REPLICATION_FRAME_BYTES,
    MAX_REPLICATION_PAYLOAD_BYTES, ProgramSnapshot, REPLICATION_DOMAIN,
    REPLICATION_ENVELOPE_VERSION, REPLICATION_FRAME_MAGIC, ReplicationEnvelope, ReplicationKind,
    RunningProgram, SESSION_NONCE_BYTES, SNAPSHOT_FORMAT_CURRENT, SNAPSHOT_FORMAT_V1,
    SNAPSHOT_MAGIC, SignedReplicationEnvelope, UpgradeOutcome, WorldLimits, advance_cursor,
    chain_base_cursor, frame_digest, journal_entry_line, parse_replica_journal, payload_digest,
    restore_replica_journal, split_entry_payload, upgrade_program,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_program_snapshot_encode_decode_roundtrip_and_magic_validation(
        state in proptest::collection::vec(any::<u8>(), 0..=4096),
        bad_prefix in proptest::collection::vec(any::<u8>(), 0..=8)
            .prop_filter("not snapshot magic", |b| !b.starts_with(&SNAPSHOT_MAGIC)),
    ) {
        let snap = ProgramSnapshot::new(state.clone());
        let encoded = snap.encode();
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            prop_assert!(bytes.starts_with(&SNAPSHOT_MAGIC));
            let decoded = ProgramSnapshot::decode(&bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed.state, state);
            }
            // Truncating any encoded snapshot must fail decode.
            if !bytes.is_empty() {
                prop_assert!(ProgramSnapshot::decode(&bytes[..bytes.len() - 1]).is_err());
            }
        }
        prop_assert!(ProgramSnapshot::decode(&bad_prefix).is_err());
    }

    #[test]
    fn prop_upgrade_program_preserves_state_without_migrator_and_applies_migrator(
        state in proptest::collection::vec(any::<u8>(), 0..=512),
        suffix in proptest::collection::vec(any::<u8>(), 1..=32),
        from_ver in 1_u32..1_000_u32,
        delta in 1_u32..100_u32,
    ) {
        let to_ver = from_ver.saturating_add(delta);
        let initial_bytes = ProgramSnapshot::new(state.clone()).encode();
        prop_assert!(initial_bytes.is_ok());
        if let Ok(snap_bytes) = initial_bytes {
            // Without migrator: state is carried unchanged and version updates.
            let mut unchanged = RunningProgram {
                version: from_ver,
                snapshot: snap_bytes.clone(),
            };
            let out = upgrade_program(&mut unchanged, to_ver, None);
            prop_assert!(out.is_ok());
            if let Ok(outcome) = out {
                prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
            }
            prop_assert_eq!(unchanged.version, to_ver);
            if let Ok(decoded) = ProgramSnapshot::decode(&unchanged.snapshot) {
                prop_assert_eq!(decoded.state, state.clone());
            }

            // With migrator: transformed bytes persist under target version.
            let mut migrated = RunningProgram {
                version: from_ver,
                snapshot: snap_bytes,
            };
            let suffix_ref = suffix.clone();
            let migrator = |raw: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                let mut next = raw.to_vec();
                next.extend_from_slice(&suffix_ref);
                Ok(next)
            };
            let out2 = upgrade_program(&mut migrated, to_ver, Some(&migrator));
            prop_assert!(out2.is_ok());
            if let Ok(outcome2) = out2 {
                prop_assert_eq!(outcome2, UpgradeOutcome::Migrated);
            }
            prop_assert_eq!(migrated.version, to_ver);
            if let Ok(decoded2) = ProgramSnapshot::decode(&migrated.snapshot) {
                let mut expected = state;
                expected.extend_from_slice(&suffix);
                prop_assert_eq!(decoded2.state, expected);
            }
        }
    }

    #[test]
    fn prop_replica_journal_parse_and_restore_binds_world_id(
        world_id in "[a-z][a-z0-9_-]{1,20}",
    ) {
        let created = JournalEntry::Created {
            version: 1,
            world_id: world_id.clone(),
        };
        let bytes = journal_entry_line(&created);

        let parsed = parse_replica_journal(&bytes, &world_id);
        prop_assert!(parsed.is_ok());
        if let Ok(entries) = parsed {
            prop_assert_eq!(entries.len(), 1);
        }

        let mismatched_world = format!("{world_id}-mismatch");
        prop_assert!(parse_replica_journal(&bytes, &mismatched_world).is_err());

        let dir = Directory::default();
        let subjects = BTreeSet::new();
        let restored = restore_replica_journal(
            &world_id,
            WorldLimits::default(),
            &bytes,
            &dir,
            &subjects,
        );
        prop_assert!(restored.is_ok());
        if let Ok(state) = restored {
            prop_assert_eq!(state.cursor.entries, 1);
            prop_assert_eq!(state.cursor.sequence, 0);
            prop_assert_eq!(state.cursor.header_version, 1);
            prop_assert!(state.program.is_none());
            prop_assert!(state.replay.is_empty());
        }
    }

    #[test]
    fn prop_replication_cursor_advances_deterministically_and_detects_bit_flip(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        source in any::<[u8; 32]>(),
        entry in proptest::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let base = chain_base_cursor(&world_id, &source, 1);
        prop_assert_eq!(base.ordinal, 0);

        let next_a = advance_cursor(base, &entry);
        let next_b = advance_cursor(base, &entry);
        prop_assert_eq!(next_a, next_b);
        prop_assert_eq!(next_a.ordinal, 1);

        let mut mutated = entry;
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= 0x01;
        let next_mut = advance_cursor(base, &mutated);
        prop_assert_ne!(next_a.digest, next_mut.digest);
    }

    #[test]
    fn prop_signed_replication_envelope_roundtrips_and_rejects_tampered_frame(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        nonce in any::<[u8; SESSION_NONCE_BYTES]>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let source = key.verifying_key().to_bytes();
        let base = chain_base_cursor(&world_id, &source, 1);
        let payload = journal_entry_line(&JournalEntry::Created {
            version: 1,
            world_id: world_id.clone(),
        });
        let after = advance_cursor(base, &payload);

        let env_opt = ReplicationEnvelope::snapshot(
            &world_id,
            source,
            1,
            nonce,
            [0_u8; 32],
            payload.clone(),
        );
        prop_assert!(env_opt.is_ok());
        if let Ok(env) = env_opt {
            prop_assert_eq!(env.kind, ReplicationKind::Snapshot);
            prop_assert_eq!(env.cursor_before, base);
            prop_assert_eq!(env.cursor_after, after);
            prop_assert_eq!(env.entry_count(), 1);
            prop_assert_eq!(env.payload_digest, payload_digest(&payload));

            let signed_opt = SignedReplicationEnvelope::sign(env, &key);
            prop_assert!(signed_opt.is_some());
            if let Some(signed) = signed_opt {
                let frame_res = signed.encode_frame();
                prop_assert!(frame_res.is_ok());
                if let Ok(frame) = frame_res {
                    prop_assert!(frame.starts_with(REPLICATION_FRAME_MAGIC));
                    prop_assert_ne!(frame_digest(&frame), [0_u8; 32]);

                    let decoded_res = SignedReplicationEnvelope::decode_frame(&frame);
                    prop_assert!(decoded_res.is_some());
                    if let Some(decoded) = decoded_res {
                        prop_assert!(decoded.verify_signature().is_ok());
                        if let Ok(lines) = split_entry_payload(&decoded.envelope.payload) {
                            prop_assert_eq!(lines.len(), 1);
                        }
                    }

                    // Flipping the last byte of the encoded frame invalidates decode or signature.
                    let mut tampered = frame;
                    if let Some(last) = tampered.last_mut() {
                        *last ^= 0x01;
                    }
                    let bad = SignedReplicationEnvelope::decode_frame(&tampered)
                        .and_then(|d| d.verify_signature().ok());
                    prop_assert!(bad.is_none());
                }
            }
        }
    }
}

#[test]
fn snapshot_and_replication_constants_match_protocol_bounds() {
    assert_eq!(SNAPSHOT_MAGIC, *b"IDWS");
    assert_eq!(SNAPSHOT_FORMAT_V1, 1);
    assert_eq!(SNAPSHOT_FORMAT_CURRENT, 2);
    assert_eq!(MAX_PROGRAM_STATE_BYTES, 4 * 1024 * 1024);
    assert!(!REPLICATION_DOMAIN.is_empty());
    assert_eq!(REPLICATION_ENVELOPE_VERSION, 1);
    assert_eq!(REPLICATION_FRAME_MAGIC, b"id-world-replication/v1\n");
    assert_eq!(SESSION_NONCE_BYTES, 16);
    assert!(MAX_REPLICATION_FRAME_BYTES > MAX_REPLICATION_PAYLOAD_BYTES);
}
