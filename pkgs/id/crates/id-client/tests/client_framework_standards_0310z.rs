//! Core `id-client` framework standards tests covering enrollment hardware
//! wrap posture, backup-exclusion rules, `SecretBuffer` zeroization, and
//! `ClientJournal` offline persistence (Refs #7938, #13403).

use std::error::Error;

use id_client::enrollment::{
    BACKUP_EXCLUDED_SUFFIXES, DOC_DERIVED_DIRECT_ED25519_API, SecretBuffer, StoragePosture,
    WrappingKeyLevel, direct_keystore_ed25519_supported, is_backup_excluded, recommended_posture,
};
use id_client::{ClientJournal, SyncReport, SyncState};
use p2panda_core::SigningKey;

type TestResult = Result<(), Box<dyn Error>>;

#[test]
fn enrollment_hardware_posture_backup_exclusions_and_secret_zeroization() {
    assert_eq!(DOC_DERIVED_DIRECT_ED25519_API, 33);
    for api in [26_u32, 29, 31, 32] {
        assert!(!direct_keystore_ed25519_supported(api));
    }
    for api in [33_u32, 34, 35] {
        assert!(direct_keystore_ed25519_supported(api));
    }

    assert_eq!(
        recommended_posture(35, true),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
    );
    assert_eq!(
        recommended_posture(35, false),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
    );

    assert!(!BACKUP_EXCLUDED_SUFFIXES.is_empty());
    for suffix in BACKUP_EXCLUDED_SUFFIXES {
        let sample = format!("/data/user/0/org.example.id/files/key{suffix}");
        assert!(is_backup_excluded(&sample));
    }
    assert!(!is_backup_excluded(
        "/data/user/0/org.example.id/files/cache.json"
    ));

    let mut secret = SecretBuffer::new(b"device-enrollment-seed-0310z");
    assert_eq!(secret.expose(), b"device-enrollment-seed-0310z");
    assert!(!secret.is_zeroed());
    secret.zeroize();
    assert!(secret.is_zeroed());
}

#[tokio::test]
async fn client_journal_persists_multiple_offline_entries_in_unsynchronized_queue() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = SigningKey::from_bytes(&[0x3Au8; 32]);
    let journal = ClientJournal::open(dir.path(), key)?;

    let first = journal.save("text/plain", b"first offline entry").await?;
    let second = journal
        .save("application/json", br#"{"event":"local-edit"}"#)
        .await?;
    assert_ne!(first, second);

    assert!(journal.holds(first).await);
    assert!(journal.holds(second).await);
    assert_eq!(journal.state(first).await, SyncState::SavedLocally);
    assert_eq!(journal.state(second).await, SyncState::SavedLocally);

    let pending = journal.unsynchronized().await?;
    assert!(pending.contains(&first));
    assert!(pending.contains(&second));
    assert!(pending.len() >= 2);

    let report = SyncReport::default();
    assert_eq!(report.sessions, 0);
    assert!(!report.clean);
    Ok(())
}
