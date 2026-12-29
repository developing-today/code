//! Client supervisor routing mode, primary vs fallback delivery reporting,
//! and reconnect telemetry predicate tests for `id-client`
//! (Refs #7938, Refs #13403).

use std::time::Duration;

use id_client::{JournalMode, JournalUpdate, RoutedSyncReport, SyncReport};
use iroh::{EndpointAddr, SecretKey};

fn endpoint_addr(seed: u8) -> EndpointAddr {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    EndpointAddr::new(secret.public())
}

#[test]
fn journal_mode_routing_matrix_distinguishes_primary_automatic_peer_only_and_paused() {
    let replica = endpoint_addr(41);

    let default_mode = JournalMode::default();
    assert!(default_mode.uses_primary());
    assert!(!default_mode.is_paused());
    assert!(default_mode.fallback_peer().is_none());
    assert!(default_mode.peer_only().is_none());

    let automatic = JournalMode::Automatic(replica.clone());
    assert!(automatic.uses_primary());
    assert!(!automatic.is_paused());
    assert_eq!(automatic.fallback_peer().map(|a| a.id), Some(replica.id));
    assert!(automatic.peer_only().is_none());

    let peer_only = JournalMode::PeerOnly(replica.clone());
    assert!(!peer_only.uses_primary());
    assert!(!peer_only.is_paused());
    assert!(peer_only.fallback_peer().is_none());
    assert_eq!(peer_only.peer_only().map(|a| a.id), Some(replica.id));

    let paused = JournalMode::Paused;
    assert!(!paused.uses_primary());
    assert!(paused.is_paused());
    assert!(paused.fallback_peer().is_none());
    assert!(paused.peer_only().is_none());
}

#[test]
fn journal_update_tracks_fallback_dirty_primary_and_clean_primary_outcomes() {
    let primary_id = endpoint_addr(51).id;
    let fallback_id = endpoint_addr(52).id;

    let fallback_update = JournalUpdate {
        revision: 10,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: fallback_id,
            fell_back: true,
            sync: SyncReport {
                sessions: 1,
                sent: 4,
                received: 2,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(85),
        timer_wakes: 2,
        next: Some(Duration::from_secs(10)),
    };
    assert!(!fallback_update.is_paused());
    assert!(fallback_update.fell_back());
    assert!(!fallback_update.is_primary_clean());

    let dirty_primary = JournalUpdate {
        revision: 11,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 1,
                sent: 3,
                received: 0,
                clean: false,
            },
        }),
        elapsed: Duration::from_millis(40),
        timer_wakes: 1,
        next: Some(Duration::from_secs(2)),
    };
    assert!(!dirty_primary.is_paused());
    assert!(!dirty_primary.fell_back());
    assert!(!dirty_primary.is_primary_clean());
}
