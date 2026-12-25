#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_client::enrollment::{
    BACKUP_EXCLUDED_SUFFIXES, DOC_DERIVED_DIRECT_ED25519_API, SecretBuffer, StoragePosture,
    WrappingKeyLevel, direct_keystore_ed25519_supported, is_backup_excluded, recommended_posture,
};

#[test]
fn enrollment_posture_and_backup_exclusion_rules() {
    assert_eq!(DOC_DERIVED_DIRECT_ED25519_API, 33);
    assert!(!direct_keystore_ed25519_supported(32));
    assert!(direct_keystore_ed25519_supported(33));

    assert_eq!(
        recommended_posture(34, true),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
    );
    assert_eq!(
        recommended_posture(34, false),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
    );

    assert!(!BACKUP_EXCLUDED_SUFFIXES.is_empty());
    assert!(is_backup_excluded("/data/user/0/app/main.keyenvelope"));
    assert!(is_backup_excluded("backup.idkey"));
    assert!(!is_backup_excluded("journal.sqlite"));
}

#[test]
fn secret_buffer_exposes_and_zeroizes() {
    let mut buf = SecretBuffer::new(b"top-secret");
    assert_eq!(buf.expose(), b"top-secret");
    assert!(!buf.is_zeroed());
    buf.zeroize();
    assert!(buf.is_zeroed());
}
