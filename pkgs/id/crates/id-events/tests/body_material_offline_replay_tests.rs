//! Offline-replay verification tests for `id_events::event_store::body_material`.
//!
//! Exercises `EventStore::store_talk_body_material`, `EventStore::talk_body_material`,
//! and `EventStore::remove_talk_body_material` across idempotent duplicate replay,
//! conflicting-byte corruption rejection, cross-profile digest isolation, absent
//! key handling, deletion and cold-reopen persistence, empty-material semantics,
//! full binary round-trips, and order-independent convergence.

use anyhow::Result;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::waiting::WaitingLimits;
use id_events::event_store::{EventStore, StoreError};
use tempfile::TempDir;

fn open_store() -> Result<(TempDir, EventStore)> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    Ok((dir, store))
}

#[test]
fn test_store_read_and_idempotent_duplicate_replay() -> Result<()> {
    let (_dir, store) = open_store()?;
    let payload = b"salt-01|encrypted-talk-body-alpha";
    let commitment = ContentId::of_bytes(HashProfile::RawBlake3_256, payload)?;

    store.store_talk_body_material(&commitment, payload)?;
    assert_eq!(
        store.talk_body_material(&commitment)?,
        Some(payload.to_vec())
    );

    // Replaying identical bytes is strictly idempotent.
    store.store_talk_body_material(&commitment, payload)?;
    store.store_talk_body_material(&commitment, payload)?;
    assert_eq!(
        store.talk_body_material(&commitment)?,
        Some(payload.to_vec())
    );
    Ok(())
}

#[test]
fn test_conflicting_replay_returns_corrupt_and_preserves_original_material() -> Result<()> {
    let (_dir, store) = open_store()?;
    let original = b"authentic-talk-body-material";
    let commitment = ContentId::of_bytes(HashProfile::RawBlake3_256, original)?;

    store.store_talk_body_material(&commitment, original)?;

    let mut flipped = original.to_vec();
    flipped[0] ^= 0x01;
    let truncated = &original[..original.len() - 1];
    let mut extended = original.to_vec();
    extended.push(0xFF);

    for conflicting in [flipped.as_slice(), truncated, extended.as_slice()] {
        let err = store.store_talk_body_material(&commitment, conflicting);
        assert!(matches!(err, Err(StoreError::Corrupt(_))));
    }

    assert_eq!(
        store.talk_body_material(&commitment)?,
        Some(original.to_vec())
    );
    Ok(())
}

#[test]
fn test_distinct_hash_profiles_with_identical_digest_bytes_are_isolated() -> Result<()> {
    let (_dir, store) = open_store()?;
    let shared_digest = [0x5A; 32];
    let blake3_id = ContentId::new(HashProfile::RawBlake3_256, shared_digest);
    let atlas_id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, shared_digest);

    let blake3_bytes = b"blake3-profile-material";
    let atlas_bytes = b"atlas-profile-material";

    store.store_talk_body_material(&blake3_id, blake3_bytes)?;
    store.store_talk_body_material(&atlas_id, atlas_bytes)?;

    assert_eq!(
        store.talk_body_material(&blake3_id)?,
        Some(blake3_bytes.to_vec())
    );
    assert_eq!(
        store.talk_body_material(&atlas_id)?,
        Some(atlas_bytes.to_vec())
    );

    // Removing one profile's row must leave the other profile untouched.
    assert!(store.remove_talk_body_material(&blake3_id)?);
    assert_eq!(store.talk_body_material(&blake3_id)?, None);
    assert_eq!(
        store.talk_body_material(&atlas_id)?,
        Some(atlas_bytes.to_vec())
    );
    Ok(())
}

#[test]
fn test_absent_commitment_reads_none_and_remove_returns_false() -> Result<()> {
    let (_dir, store) = open_store()?;
    let absent = ContentId::new(HashProfile::RawBlake3_256, [0x99; 32]);

    assert_eq!(store.talk_body_material(&absent)?, None);
    assert!(!store.remove_talk_body_material(&absent)?);
    assert!(!store.remove_talk_body_material(&absent)?);
    assert_eq!(store.talk_body_material(&absent)?, None);
    Ok(())
}

#[test]
fn test_remove_is_idempotent_and_persists_across_cold_reopen() -> Result<()> {
    let (dir, store) = open_store()?;
    let keep_bytes = b"retained-talk-body";
    let drop_bytes = b"removed-talk-body";
    let keep_id = ContentId::of_bytes(HashProfile::RawBlake3_256, keep_bytes)?;
    let drop_id = ContentId::of_bytes(HashProfile::RawBlake3_256, drop_bytes)?;

    store.store_talk_body_material(&keep_id, keep_bytes)?;
    store.store_talk_body_material(&drop_id, drop_bytes)?;

    assert!(store.remove_talk_body_material(&drop_id)?);
    assert!(!store.remove_talk_body_material(&drop_id)?);
    drop(store);

    let reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    assert_eq!(reopened.talk_body_material(&drop_id)?, None);
    assert_eq!(
        reopened.talk_body_material(&keep_id)?,
        Some(keep_bytes.to_vec())
    );

    // Post-reopen identical replay stays idempotent; conflicting replay stays rejected.
    reopened.store_talk_body_material(&keep_id, keep_bytes)?;
    let conflict = reopened.store_talk_body_material(&keep_id, b"tampered-after-reopen");
    assert!(matches!(conflict, Err(StoreError::Corrupt(_))));
    assert_eq!(
        reopened.talk_body_material(&keep_id)?,
        Some(keep_bytes.to_vec())
    );
    Ok(())
}

#[test]
fn test_empty_material_is_distinct_from_absent_and_blocks_conflicting_replay() -> Result<()> {
    let (_dir, store) = open_store()?;
    let commitment = ContentId::of_bytes(HashProfile::RawBlake3_256, b"")?;

    assert_eq!(store.talk_body_material(&commitment)?, None);
    store.store_talk_body_material(&commitment, &[])?;
    assert_eq!(store.talk_body_material(&commitment)?, Some(Vec::new()));

    // Identical empty replay succeeds; non-empty replay at same commitment fails.
    store.store_talk_body_material(&commitment, &[])?;
    let err = store.store_talk_body_material(&commitment, b"non-empty");
    assert!(matches!(err, Err(StoreError::Corrupt(_))));
    assert_eq!(store.talk_body_material(&commitment)?, Some(Vec::new()));
    Ok(())
}

#[test]
fn test_binary_payload_preserves_all_byte_values_across_reopen() -> Result<()> {
    let (dir, store) = open_store()?;
    let all_bytes: Vec<u8> = (0u8..=u8::MAX).collect();
    let commitment = ContentId::of_bytes(HashProfile::RawBlake3_256, &all_bytes)?;

    store.store_talk_body_material(&commitment, &all_bytes)?;
    drop(store);

    let reopened = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
    assert_eq!(reopened.talk_body_material(&commitment)?, Some(all_bytes));
    Ok(())
}

#[test]
fn test_multiple_commitments_replay_independently_in_any_order() -> Result<()> {
    let p1 = b"talk-material-one";
    let p2 = b"talk-material-two";
    let p3 = b"talk-material-three";
    let c1 = ContentId::of_bytes(HashProfile::RawBlake3_256, p1)?;
    let c2 = ContentId::of_bytes(HashProfile::RawBlake3_256, p2)?;
    let c3 = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, p3)?;

    let (_dir_a, store_a) = open_store()?;
    store_a.store_talk_body_material(&c1, p1)?;
    store_a.store_talk_body_material(&c2, p2)?;
    store_a.store_talk_body_material(&c3, p3)?;
    store_a.store_talk_body_material(&c2, p2)?;

    let (_dir_b, store_b) = open_store()?;
    store_b.store_talk_body_material(&c3, p3)?;
    store_b.store_talk_body_material(&c1, p1)?;
    store_b.store_talk_body_material(&c2, p2)?;
    store_b.store_talk_body_material(&c1, p1)?;

    for (cid, expected) in [
        (c1, p1.as_slice()),
        (c2, p2.as_slice()),
        (c3, p3.as_slice()),
    ] {
        assert_eq!(store_a.talk_body_material(&cid)?, Some(expected.to_vec()));
        assert_eq!(
            store_a.talk_body_material(&cid)?,
            store_b.talk_body_material(&cid)?
        );
    }
    Ok(())
}
