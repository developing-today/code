//! Integration contract tests for `id-client` Android keystore enrollment
//! posture, backup-exclusion rules, secret-buffer zeroization, and journal
//! supervisor modes (`Refs #7938`, `Refs #13403`).

use id_client::enrollment::{
    BACKUP_EXCLUDED_SUFFIXES, DOC_DERIVED_DIRECT_ED25519_API, SecretBuffer, StoragePosture,
    WrappingKeyLevel, direct_keystore_ed25519_supported, is_backup_excluded, recommended_posture,
};
use id_client::supervisor::JournalMode;

#[test]
fn direct_ed25519_api_threshold_matches_android_13_boundary() {
    assert_eq!(DOC_DERIVED_DIRECT_ED25519_API, 33);
    assert!(!direct_keystore_ed25519_supported(26));
    assert!(!direct_keystore_ed25519_supported(32));
    assert!(direct_keystore_ed25519_supported(33));
    assert!(direct_keystore_ed25519_supported(35));
}

#[test]
fn wrapping_key_level_and_storage_posture_classifications() {
    assert!(WrappingKeyLevel::StrongBox.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::StrongBox.label(), "strongbox");
    assert!(WrappingKeyLevel::Tee.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::Tee.label(), "tee");
    assert!(!WrappingKeyLevel::Software.is_hardware_backed());
    assert_eq!(WrappingKeyLevel::Software.label(), "software");

    let direct = StoragePosture::DirectHardwareEd25519;
    assert!(direct.is_hardware_backed());
    assert!(!direct.is_enveloped());
    assert_eq!(direct.wrapping_level(), None);

    let strongbox = StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox);
    assert!(strongbox.is_hardware_backed());
    assert!(strongbox.is_enveloped());
    assert_eq!(
        strongbox.wrapping_level(),
        Some(WrappingKeyLevel::StrongBox)
    );

    let software = StoragePosture::EnvelopedSoftwareWrap;
    assert!(!software.is_hardware_backed());
    assert!(software.is_enveloped());
    assert_eq!(software.wrapping_level(), Some(WrappingKeyLevel::Software));

    assert_eq!(
        recommended_posture(34, true),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
    );
    assert_eq!(
        recommended_posture(31, false),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
    );
}

#[test]
fn backup_excluded_suffixes_protect_key_material_only() {
    assert!(BACKUP_EXCLUDED_SUFFIXES.contains(&".keyenvelope"));
    assert!(BACKUP_EXCLUDED_SUFFIXES.contains(&".idkey"));
    assert!(BACKUP_EXCLUDED_SUFFIXES.contains(&".recoverycodes"));
    assert!(BACKUP_EXCLUDED_SUFFIXES.contains(&".delegation"));

    assert!(is_backup_excluded(
        "/data/user/0/app/files/device.keyenvelope"
    ));
    assert!(is_backup_excluded("identity.idkey"));
    assert!(is_backup_excluded("vault.recoverycodes"));
    assert!(is_backup_excluded("grant.delegation"));
    assert!(!is_backup_excluded("/data/user/0/app/files/journal.sqlite"));
    assert!(!is_backup_excluded("notes.md"));
}

#[test]
fn secret_buffer_exposes_and_zeroizes_plaintext_bytes() {
    let mut empty = SecretBuffer::new(&[]);
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(empty.is_zeroed());
    empty.zeroize();
    assert!(empty.is_zeroed());

    let mut secret = SecretBuffer::new(b"ephemeral-signing-seed");
    assert!(!secret.is_empty());
    assert_eq!(secret.len(), 22);
    assert_eq!(secret.expose(), b"ephemeral-signing-seed");
    assert!(!secret.is_zeroed());

    secret.zeroize();
    assert_eq!(secret.len(), 22);
    assert!(secret.is_zeroed());
    assert!(secret.expose().iter().all(|byte| *byte == 0));
}

#[test]
fn journal_mode_default_and_paused_predicates() {
    let default_mode = JournalMode::default();
    assert!(!default_mode.is_paused());
    assert!(default_mode.uses_primary());
    assert!(default_mode.fallback_peer().is_none());
    assert!(default_mode.peer_only().is_none());

    let paused = JournalMode::Paused;
    assert!(paused.is_paused());
    assert!(!paused.uses_primary());
    assert!(paused.fallback_peer().is_none());
    assert!(paused.peer_only().is_none());
}
