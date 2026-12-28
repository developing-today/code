//! Android client enrollment posture, backup-exclusion rules, secret-buffer
//! zeroization, signed challenge session verification, and offline local
//! journal tracking tests for `id-client` (Refs #7938, Refs #13403).

use std::error::Error;

use id_client::enrollment::{
    BACKUP_EXCLUDED_SUFFIXES, DOC_DERIVED_DIRECT_ED25519_API, SecretBuffer, StoragePosture,
    WrappingKeyLevel, direct_keystore_ed25519_supported, is_backup_excluded, recommended_posture,
};
use id_client::{ClientIdentity, ClientJournal, SessionError, SyncReport, SyncState, TestWorld};
use p2panda_core::SigningKey;

#[test]
fn android_keystore_posture_backup_exclusion_and_secret_zeroization() {
    assert_eq!(DOC_DERIVED_DIRECT_ED25519_API, 33);
    assert!(!direct_keystore_ed25519_supported(31));
    assert!(!direct_keystore_ed25519_supported(32));
    assert!(direct_keystore_ed25519_supported(33));
    assert!(direct_keystore_ed25519_supported(35));

    assert_eq!(
        recommended_posture(34, true),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)
    );
    assert_eq!(
        recommended_posture(34, false),
        StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)
    );

    assert!(!BACKUP_EXCLUDED_SUFFIXES.is_empty());
    assert!(is_backup_excluded(
        "/data/user/0/app/files/device.keyenvelope"
    ));
    assert!(is_backup_excluded("/data/user/0/app/files/identity.idkey"));
    assert!(!is_backup_excluded("/data/user/0/app/files/notes.sqlite"));

    let mut secret = SecretBuffer::new(b"android-seed-material");
    assert_eq!(secret.expose(), b"android-seed-material");
    assert!(!secret.is_zeroed());
    secret.zeroize();
    assert!(secret.is_zeroed());
}

#[test]
fn client_session_challenge_verification_rejects_mismatched_keys_and_short_challenges()
-> Result<(), Box<dyn Error>> {
    let world = TestWorld::new();
    let alice = ClientIdentity::generate();
    let bob = ClientIdentity::generate();

    let sig = alice.sign_challenge(world.challenge())?;
    assert!(world.verify_session(&alice.verifying_key(), &sig).is_ok());
    assert!(matches!(
        world.verify_session(&bob.verifying_key(), &sig),
        Err(SessionError::BadSignature)
    ));
    assert!(matches!(
        alice.sign_challenge(b"short"),
        Err(SessionError::BadChallenge)
    ));
    Ok(())
}

#[tokio::test]
async fn offline_client_journal_persists_multiple_notes_as_unsynchronized()
-> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let key = SigningKey::from_bytes(&[0x24_u8; 32]);
    let journal = ClientJournal::open(dir.path(), key)?;

    let id_a = journal
        .save("text/plain", b"android offline note A")
        .await?;
    let id_b = journal.save("text/markdown", b"# Offline Note B").await?;
    assert_ne!(id_a, id_b);
    assert!(journal.holds(id_a).await);
    assert!(journal.holds(id_b).await);
    assert_eq!(journal.state(id_a).await, SyncState::SavedLocally);
    assert_eq!(journal.state(id_b).await, SyncState::SavedLocally);

    let pending = journal.unsynchronized().await?;
    assert!(pending.contains(&id_a));
    assert!(pending.contains(&id_b));

    let report = SyncReport::default();
    assert_eq!(report.sessions, 0);
    assert!(!report.clean);
    Ok(())
}
