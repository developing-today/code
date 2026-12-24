#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::keyset::KeysetEntry;
use id_directory::keyset_file::KeysetFile;
use id_directory::restored_key::{
    RestoreStatus, mark_restored, pending, restored_key, rotation_pending, settle, warning,
};
use tempfile::tempdir;

#[test]
fn restored_key_marker_settles_after_rotation_and_revocation() {
    let dir = tempdir().unwrap();
    let marker = dir.path().join(".id-key-restored");
    let keyset_path = dir.path().join(".id-keyset.jsonl");
    let old_key = SigningKey::from_bytes(&[45u8; 32]);
    let new_admin = SigningKey::from_bytes(&[46u8; 32]);
    let old_hex = hex_encode(&old_key.verifying_key().to_bytes());
    let new_hex = hex_encode(&new_admin.verifying_key().to_bytes());

    assert_eq!(restored_key(&marker).unwrap(), None);
    assert_eq!(settle(&marker, None).unwrap(), RestoreStatus::NotRestored);

    mark_restored(&marker, &old_hex).unwrap();
    assert_eq!(restored_key(&marker).unwrap(), Some(old_hex.clone()));
    assert!(warning(&old_hex).contains(&old_hex[..8]));

    let (mut kf, _) = KeysetFile::open_or_migrate(&keyset_path, &old_key).unwrap();
    let st = kf.state().unwrap();
    assert!(rotation_pending(Some(&st), &old_hex));
    assert_eq!(
        settle(&marker, Some(&st)).unwrap(),
        RestoreStatus::RotationPending(old_hex.clone())
    );
    assert_eq!(
        pending(&marker, &keyset_path).unwrap(),
        Some(old_hex.clone())
    );

    // Rotate admin and revoke old device so the restored key is retired.
    kf.append(
        &old_key,
        KeysetEntry::AdminKeyRotated {
            new_admin_key: new_hex,
        },
        Some(&new_admin),
    )
    .unwrap();
    kf.append(
        &new_admin,
        KeysetEntry::DeviceRevoked {
            device_key: old_hex.clone(),
            reason: "restored key rotated".to_owned(),
        },
        None,
    )
    .unwrap();

    let after = kf.state().unwrap();
    assert!(!rotation_pending(Some(&after), &old_hex));
    assert_eq!(
        settle(&marker, Some(&after)).unwrap(),
        RestoreStatus::Retired(old_hex)
    );
    assert_eq!(restored_key(&marker).unwrap(), None);
}
