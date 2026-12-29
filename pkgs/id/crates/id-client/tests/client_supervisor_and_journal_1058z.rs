//! Supervisor mode/update and local journal truth-rule contract tests.
#![allow(missing_docs)]

use std::time::Duration;

use id_client::{
    ClientJournal, JournalMode, JournalUpdate, RoutedSyncReport, SyncReport, SyncState,
};
use iroh::{EndpointAddr, SecretKey};
use p2panda_core::SigningKey;

fn sample_endpoint_addr(seed: u8) -> EndpointAddr {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    EndpointAddr::new(secret.public())
}

#[test]
fn journal_mode_predicates_match_routing_policy() {
    let peer = sample_endpoint_addr(7);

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

    let automatic = JournalMode::Automatic(peer.clone());
    assert!(!automatic.is_paused());
    assert!(automatic.uses_primary());
    assert_eq!(automatic.fallback_peer().map(|a| a.id), Some(peer.id));
    assert!(automatic.peer_only().is_none());

    let peer_only = JournalMode::PeerOnly(peer.clone());
    assert!(!peer_only.is_paused());
    assert!(!peer_only.uses_primary());
    assert!(peer_only.fallback_peer().is_none());
    assert_eq!(peer_only.peer_only().map(|a| a.id), Some(peer.id));
}

#[test]
fn journal_update_distinguishes_paused_primary_clean_and_fallback() {
    let primary_id = sample_endpoint_addr(11).id;
    let replica_id = sample_endpoint_addr(12).id;

    let paused = JournalUpdate {
        revision: 1,
        primary: primary_id,
        delivery: None,
        elapsed: Duration::from_millis(2),
        timer_wakes: 0,
        next: None,
    };
    assert!(paused.is_paused());
    assert!(!paused.is_primary_clean());
    assert!(!paused.fell_back());

    let primary_clean = JournalUpdate {
        revision: 2,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 1,
                sent: 0,
                received: 0,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(15),
        timer_wakes: 1,
        next: Some(Duration::from_secs(5)),
    };
    assert!(!primary_clean.is_paused());
    assert!(primary_clean.is_primary_clean());
    assert!(!primary_clean.fell_back());

    let fallback_clean = JournalUpdate {
        revision: 3,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: replica_id,
            fell_back: true,
            sync: SyncReport {
                sessions: 1,
                sent: 0,
                received: 0,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(40),
        timer_wakes: 2,
        next: Some(Duration::from_secs(10)),
    };
    assert!(!fallback_clean.is_paused());
    assert!(!fallback_clean.is_primary_clean());
    assert!(fallback_clean.fell_back());
}

#[tokio::test]
async fn client_journal_saves_locally_and_reports_unsynchronized_across_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let key_bytes = [42u8; 32];

    let saved_id = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key_bytes))?;
        let id = journal.save("text/plain", b"offline note").await?;
        assert!(journal.holds(id).await);
        assert_eq!(journal.state(id).await, SyncState::SavedLocally);
        assert!(journal.state(id).await.is_pending());
        assert!(!journal.state(id).await.is_synchronized());
        let pending = journal.unsynchronized().await?;
        assert!(pending.contains(&id));
        id
    };

    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key_bytes))?;
    assert!(reopened.holds(saved_id).await);
    assert_eq!(reopened.state(saved_id).await, SyncState::SavedLocally);
    let pending_after_reopen = reopened.unsynchronized().await?;
    assert!(pending_after_reopen.contains(&saved_id));
    Ok(())
}
