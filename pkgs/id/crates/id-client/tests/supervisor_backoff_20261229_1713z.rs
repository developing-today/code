//! Foreground supervisor mode, session-boundary update predicate, and
//! sync-report accounting tests for [`id_client`].

use std::time::Duration;

use id_client::{JournalMode, JournalUpdate, RoutedSyncReport, SyncReport, SyncState};
use iroh::{EndpointAddr, SecretKey};

#[test]
fn journal_mode_predicates_cover_paused_primary_automatic_and_peer_only() {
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

    let peer_id = SecretKey::from_bytes(&[7u8; 32]).public();
    let peer_addr = EndpointAddr::from_parts(peer_id, std::iter::empty());

    let automatic = JournalMode::Automatic(peer_addr.clone());
    assert!(!automatic.is_paused());
    assert!(automatic.uses_primary());
    assert_eq!(automatic.fallback_peer().map(|a| a.id), Some(peer_id));
    assert!(automatic.peer_only().is_none());

    let peer_only = JournalMode::PeerOnly(peer_addr);
    assert!(!peer_only.is_paused());
    assert!(!peer_only.uses_primary());
    assert!(peer_only.fallback_peer().is_none());
    assert_eq!(peer_only.peer_only().map(|a| a.id), Some(peer_id));
}

#[test]
fn journal_update_distinguishes_clean_primary_dirty_primary_fallback_and_timeout() {
    let primary_id = SecretKey::from_bytes(&[1u8; 32]).public();
    let replica_id = SecretKey::from_bytes(&[2u8; 32]).public();

    let clean_primary = JournalUpdate {
        revision: 1,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 2,
                sent: 3,
                received: 1,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(45),
        timer_wakes: 0,
        next: Some(Duration::from_secs(5)),
    };
    assert!(!clean_primary.is_paused());
    assert!(clean_primary.is_primary_clean());
    assert!(!clean_primary.fell_back());

    // Dirty session to primary must NOT count as primary_clean.
    let dirty_primary = JournalUpdate {
        revision: 2,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 1,
                sent: 2,
                received: 0,
                clean: false,
            },
        }),
        elapsed: Duration::from_millis(90),
        timer_wakes: 1,
        next: Some(Duration::from_secs(10)),
    };
    assert!(!dirty_primary.is_primary_clean());
    assert!(!dirty_primary.fell_back());

    // Clean session to fallback replica reports fell_back=true and is_primary_clean=false.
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
        elapsed: Duration::from_millis(120),
        timer_wakes: 2,
        next: Some(Duration::from_secs(20)),
    };
    assert!(!fallback_clean.is_primary_clean());
    assert!(fallback_clean.fell_back());

    // Dial timeout with no fallback peer schedules a retry (not paused) with no delivery.
    let timeout_update = JournalUpdate {
        revision: 4,
        primary: primary_id,
        delivery: None,
        elapsed: Duration::from_secs(2),
        timer_wakes: 3,
        next: Some(Duration::from_secs(30)),
    };
    assert!(!timeout_update.is_paused());
    assert!(!timeout_update.is_primary_clean());
    assert!(!timeout_update.fell_back());
}

#[test]
fn sync_state_and_sync_report_accounting_saturate_safely() {
    assert!(SyncState::SavedLocally.is_pending());
    assert!(!SyncState::SavedLocally.is_synchronized());
    assert!(SyncState::Synchronized.is_synchronized());
    assert!(!SyncState::Synchronized.is_pending());

    let idle = SyncReport::default();
    assert!(idle.is_idle());
    assert!(!idle.is_confirmed());
    assert_eq!(idle.total_events(), 0);

    let saturated = SyncReport {
        sessions: 4,
        sent: usize::MAX,
        received: 10,
        clean: true,
    };
    assert!(!saturated.is_idle());
    assert!(saturated.is_confirmed());
    assert_eq!(saturated.total_events(), usize::MAX);
}
