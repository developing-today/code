//! Defensive offline-replay verification tests for `id_directory::restored_key`
//! (`mark_restored`, `restored_key`, `rotation_pending`, `settle`, and `pending`).
//!
//! Covers keyset-log tamper rejection during offline replay, non-UTF-8 marker
//! tamper rejection, stale `.tmp` file resilience, idempotent multi-pass settle
//! replays, multi-hop admin rotation, server/client marker isolation, and pins
//! current behavior for uppercase-hex and zero-byte marker edge cases
//! (Refs #2381, #12420, #4409).

use std::fs::{self, OpenOptions};
use std::io::Write as _;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::KeysetEntry;
use id_directory::keyset_file::KeysetFile;
use id_directory::restored_key::{
    CLIENT_RESTORED_KEY_FILE, RESTORED_KEY_FILE, RestoreStatus, mark_restored, pending,
    restored_key, rotation_pending, settle,
};
use tempfile::tempdir;

fn public_hex(key: &SigningKey) -> String {
    hex_encode(&key.verifying_key().to_bytes())
}

#[test]
fn offline_replay_pending_rejects_tampered_keyset_log_fail_closed() -> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    let restored = SigningKey::from_bytes(&[21_u8; 32]);
    let restored_hex = public_hex(&restored);

    mark_restored(&marker, &restored_hex)?;
    let (_kf, _) = KeysetFile::open_or_migrate(&keyset_path, &restored)?;

    // Append a malformed/tampered record to the on-disk keyset log.
    let mut file = OpenOptions::new().append(true).open(&keyset_path)?;
    writeln!(file, r#"{{"corrupt_entry":true}}"#)?;
    file.sync_all()?;

    assert!(pending(&marker, &keyset_path).is_err());
    assert!(marker.exists());
    assert_eq!(restored_key(&marker)?, Some(restored_hex));
    Ok(())
}

#[test]
fn offline_replay_pending_rejects_non_utf8_tampered_marker_without_silencing() -> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    fs::write(&marker, [0xff_u8, 0xfe, 0x00, 0x80])?;

    assert!(restored_key(&marker).is_err());
    assert!(pending(&marker, &keyset_path).is_err());
    assert!(settle(&marker, None).is_err());
    assert!(marker.exists());
    Ok(())
}

#[test]
fn offline_replay_stale_sibling_tmp_file_is_replaced_cleanly_on_mark_restored() -> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let stale_tmp = dir.path().join(format!("{RESTORED_KEY_FILE}.tmp"));
    fs::write(&stale_tmp, b"partial-crash-garbage")?;

    let key = SigningKey::from_bytes(&[22_u8; 32]);
    let key_hex = public_hex(&key);
    mark_restored(&marker, &key_hex)?;

    assert_eq!(restored_key(&marker)?, Some(key_hex));
    assert!(!stale_tmp.exists());
    Ok(())
}

#[test]
fn offline_replay_settle_is_idempotent_across_repeated_pre_and_post_rotation_replays() -> Result<()>
{
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    let restored = SigningKey::from_bytes(&[23_u8; 32]);
    let fresh = SigningKey::from_bytes(&[24_u8; 32]);
    let restored_hex = public_hex(&restored);
    let fresh_hex = public_hex(&fresh);

    mark_restored(&marker, &restored_hex)?;
    let (mut kf, _) = KeysetFile::open_or_migrate(&keyset_path, &restored)?;
    let before = kf.state()?;

    for _ in 0..3_u8 {
        assert_eq!(
            settle(&marker, Some(&before))?,
            RestoreStatus::RotationPending(restored_hex.clone())
        );
        assert!(marker.exists());
    }

    kf.append(
        &restored,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: fresh_hex,
        },
        Some(&fresh),
    )?;
    let after = kf.state()?;

    assert_eq!(
        settle(&marker, Some(&after))?,
        RestoreStatus::Retired(restored_hex)
    );
    assert!(!marker.exists());
    assert_eq!(settle(&marker, Some(&after))?, RestoreStatus::NotRestored);
    assert_eq!(settle(&marker, None)?, RestoreStatus::NotRestored);
    Ok(())
}

#[test]
fn offline_replay_multi_hop_rotation_retires_original_and_re_restore_of_active_key_re_flags()
-> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    let k1 = SigningKey::from_bytes(&[25_u8; 32]);
    let k2 = SigningKey::from_bytes(&[26_u8; 32]);
    let k3 = SigningKey::from_bytes(&[27_u8; 32]);
    let k1_hex = public_hex(&k1);
    let k2_hex = public_hex(&k2);
    let k3_hex = public_hex(&k3);

    let (mut kf, _) = KeysetFile::open_or_migrate(&keyset_path, &k1)?;
    kf.append(
        &k1,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: k2_hex.clone(),
        },
        Some(&k2),
    )?;
    kf.append(
        &k2,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: k3_hex.clone(),
        },
        Some(&k3),
    )?;
    let state = kf.state()?;

    assert!(!rotation_pending(Some(&state), &k1_hex));
    assert!(!rotation_pending(Some(&state), &k2_hex));
    assert!(rotation_pending(Some(&state), &k3_hex));

    // Re-marking the currently active key (k3) as restored must flag it as pending.
    mark_restored(&marker, &k3_hex)?;
    assert_eq!(pending(&marker, &keyset_path)?, Some(k3_hex.clone()));
    assert_eq!(
        settle(&marker, Some(&state))?,
        RestoreStatus::RotationPending(k3_hex)
    );
    assert!(marker.exists());
    Ok(())
}

#[test]
fn offline_replay_server_and_client_restore_markers_are_isolated() -> Result<()> {
    let dir = tempdir()?;
    let server_marker = dir.path().join(RESTORED_KEY_FILE);
    let client_marker = dir.path().join(CLIENT_RESTORED_KEY_FILE);
    let server_keyset = dir.path().join("server-keyset.jsonl");

    let server_old = SigningKey::from_bytes(&[28_u8; 32]);
    let server_new = SigningKey::from_bytes(&[29_u8; 32]);
    let client_key = SigningKey::from_bytes(&[30_u8; 32]);
    let server_old_hex = public_hex(&server_old);
    let server_new_hex = public_hex(&server_new);
    let client_hex = public_hex(&client_key);

    mark_restored(&server_marker, &server_old_hex)?;
    mark_restored(&client_marker, &client_hex)?;

    let (mut kf, _) = KeysetFile::open_or_migrate(&server_keyset, &server_old)?;
    kf.append(
        &server_old,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: server_new_hex,
        },
        Some(&server_new),
    )?;
    let state = kf.state()?;

    assert_eq!(
        settle(&server_marker, Some(&state))?,
        RestoreStatus::Retired(server_old_hex)
    );
    assert!(!server_marker.exists());
    assert!(client_marker.exists());
    assert_eq!(
        settle(&client_marker, None)?,
        RestoreStatus::RotationPending(client_hex)
    );
    Ok(())
}

#[test]
fn offline_replay_documents_uppercase_hex_marker_bypass_on_settle() -> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    let restored = SigningKey::from_bytes(&[31_u8; 32]);
    let restored_lower = public_hex(&restored);
    let restored_upper = restored_lower.to_ascii_uppercase();

    let (kf, _) = KeysetFile::open_or_migrate(&keyset_path, &restored)?;
    let state = kf.state()?;
    assert!(rotation_pending(Some(&state), &restored_lower));

    // Current behavior: mark_restored accepts uppercase hex without normalizing,
    // so exact-case lookup in KeysetState::admin_keys misses the active key and
    // settle() removes the marker prematurely.
    mark_restored(&marker, &restored_upper)?;
    assert!(!rotation_pending(Some(&state), &restored_upper));
    assert_eq!(
        settle(&marker, Some(&state))?,
        RestoreStatus::Retired(restored_upper)
    );
    assert!(!marker.exists());
    Ok(())
}

#[test]
fn offline_replay_documents_truncated_zero_byte_marker_returns_not_restored() -> Result<()> {
    let dir = tempdir()?;
    let marker = dir.path().join(RESTORED_KEY_FILE);
    let keyset_path = dir.path().join("keyset.jsonl");
    fs::write(&marker, b"")?;

    // Current behavior: a 0-byte marker file is treated identically to an absent
    // marker rather than failing closed, and the empty file remains on disk.
    assert_eq!(restored_key(&marker)?, None);
    assert_eq!(pending(&marker, &keyset_path)?, None);
    assert_eq!(settle(&marker, None)?, RestoreStatus::NotRestored);
    assert!(marker.exists());
    Ok(())
}
