#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_client::{ClientJournal, SyncReport, SyncState};

#[tokio::test]
async fn client_journal_saves_locally_and_tracks_unsynchronized() {
    let dir = tempfile::tempdir().unwrap();
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let journal = ClientJournal::open(dir.path(), key).unwrap();

    let id = journal.save("text/plain", b"offline note").await.unwrap();
    assert!(journal.holds(id).await);
    assert_eq!(journal.state(id).await, SyncState::SavedLocally);

    let pending = journal.unsynchronized().await.unwrap();
    assert!(pending.contains(&id));

    let report = SyncReport::default();
    assert_eq!(report.sessions, 0);
    assert!(!report.clean);
}
