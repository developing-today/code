//! Integration tests for `id-client` foreground supervisor routing modes,
//! saturating sync report accounting, and update boundary predicates
//! (`Refs #7938`, `Refs #13403`).

use std::iter;
use std::time::Duration;

use id_client::{JournalMode, JournalUpdate, RoutedSyncReport, SyncReport};
use iroh::{EndpointAddr, SecretKey};

#[test]
fn journal_mode_routing_accessors_cover_all_variants() {
    let fallback_id = SecretKey::from_bytes(&[0x19_u8; 32]).public();
    let fallback_addr = EndpointAddr::from_parts(fallback_id, iter::empty());

    let primary_default = JournalMode::default();
    assert!(!primary_default.is_paused());
    assert!(primary_default.uses_primary());
    assert!(primary_default.fallback_peer().is_none());
    assert!(primary_default.peer_only().is_none());

    let paused = JournalMode::Paused;
    assert!(paused.is_paused());
    assert!(!paused.uses_primary());
    assert!(paused.fallback_peer().is_none());
    assert!(paused.peer_only().is_none());

    let auto = JournalMode::Automatic(fallback_addr.clone());
    assert!(!auto.is_paused());
    assert!(auto.uses_primary());
    assert_eq!(auto.fallback_peer().map(|addr| addr.id), Some(fallback_id));
    assert!(auto.peer_only().is_none());

    let peer_only = JournalMode::PeerOnly(fallback_addr);
    assert!(!peer_only.is_paused());
    assert!(!peer_only.uses_primary());
    assert!(peer_only.fallback_peer().is_none());
    assert_eq!(peer_only.peer_only().map(|addr| addr.id), Some(fallback_id));
}

#[test]
fn sync_report_accounting_and_journal_update_boundaries() {
    let primary_id = SecretKey::from_bytes(&[0x41_u8; 32]).public();
    let replica_id = SecretKey::from_bytes(&[0x42_u8; 32]).public();

    let idle = SyncReport {
        sessions: 1,
        sent: 0,
        received: 0,
        clean: true,
    };
    assert!(idle.is_idle());
    assert_eq!(idle.total_events(), 0);

    let saturated = SyncReport {
        sessions: 3,
        sent: usize::MAX,
        received: 17,
        clean: false,
    };
    assert!(!saturated.is_idle());
    assert_eq!(saturated.total_events(), usize::MAX);

    let fallback_report = RoutedSyncReport {
        destination: replica_id,
        fell_back: true,
        sync: SyncReport {
            sessions: 2,
            sent: 4,
            received: 6,
            clean: true,
        },
    };
    assert!(fallback_report.is_confirmed());
    assert_eq!(fallback_report.sync.total_events(), 10);

    // Clean session on fallback replica is NOT primary-clean.
    let fallback_update = JournalUpdate {
        revision: 10,
        primary: primary_id,
        delivery: Some(fallback_report),
        elapsed: Duration::from_millis(85),
        timer_wakes: 2,
        next: Some(Duration::from_secs(5)),
    };
    assert!(!fallback_update.is_paused());
    assert!(!fallback_update.is_primary_clean());
    assert!(fallback_update.fell_back());

    // Dirty session on primary is neither primary-clean nor fell_back.
    let dirty_primary = JournalUpdate {
        revision: 11,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: saturated,
        }),
        elapsed: Duration::from_millis(120),
        timer_wakes: 3,
        next: Some(Duration::from_secs(10)),
    };
    assert!(!dirty_primary.is_paused());
    assert!(!dirty_primary.is_primary_clean());
    assert!(!dirty_primary.fell_back());

    // Clean session on primary with next probe scheduled.
    let clean_primary = JournalUpdate {
        revision: 12,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: idle,
        }),
        elapsed: Duration::from_millis(18),
        timer_wakes: 4,
        next: Some(Duration::from_secs(2)),
    };
    assert!(!clean_primary.is_paused());
    assert!(clean_primary.is_primary_clean());
    assert!(!clean_primary.fell_back());
}
