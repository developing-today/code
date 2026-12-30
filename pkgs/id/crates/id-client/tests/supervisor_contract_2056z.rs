//! Contract tests for `id-client` foreground journal supervisor modes,
//! update predicates, and routed sync report accounting (Refs #13403).
//!
//! # ABI Boundary Note
//!
//! Host-side Rust contract tests exercising `JournalMode`, `JournalUpdate`,
//! `RoutedSyncReport`, and `SyncReport` strictly above the Roc host ABI
//! defined in `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`. No C/Wasm FFI symbols or Roc
//! platform bindings are declared or crossed here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_client::{JournalMode, JournalUpdate, RoutedSyncReport, SyncReport};
use iroh::{EndpointAddr, SecretKey};

#[test]
fn journal_mode_default_and_policy_accessors_match_contract() {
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

    let peer_id = SecretKey::from_bytes(&[11u8; 32]).public();
    let peer_addr = EndpointAddr::from_parts(peer_id, std::iter::empty());

    let auto = JournalMode::Automatic(peer_addr.clone());
    assert!(!auto.is_paused());
    assert!(auto.uses_primary());
    assert_eq!(auto.fallback_peer().map(|a| a.id), Some(peer_id));
    assert!(auto.peer_only().is_none());

    let peer_only = JournalMode::PeerOnly(peer_addr);
    assert!(!peer_only.is_paused());
    assert!(!peer_only.uses_primary());
    assert!(peer_only.fallback_peer().is_none());
    assert_eq!(peer_only.peer_only().map(|a| a.id), Some(peer_id));
}

#[test]
fn journal_update_distinguishes_paused_primary_clean_unclean_and_fallback() {
    let primary_id = SecretKey::from_bytes(&[1u8; 32]).public();
    let peer_id = SecretKey::from_bytes(&[2u8; 32]).public();

    let paused_update = JournalUpdate {
        revision: 1,
        primary: primary_id,
        delivery: None,
        elapsed: Duration::from_millis(0),
        timer_wakes: 0,
        next: None,
    };
    assert!(paused_update.is_paused());
    assert!(!paused_update.is_primary_clean());
    assert!(!paused_update.fell_back());

    let primary_clean = JournalUpdate {
        revision: 2,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 1,
                sent: 3,
                received: 2,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(45),
        timer_wakes: 1,
        next: Some(Duration::from_secs(30)),
    };
    assert!(!primary_clean.is_paused());
    assert!(primary_clean.is_primary_clean());
    assert!(!primary_clean.fell_back());

    let fallback_clean = JournalUpdate {
        revision: 3,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: peer_id,
            fell_back: true,
            sync: SyncReport {
                sessions: 1,
                sent: 1,
                received: 0,
                clean: true,
            },
        }),
        elapsed: Duration::from_millis(250),
        timer_wakes: 2,
        next: Some(Duration::from_secs(60)),
    };
    assert!(!fallback_clean.is_paused());
    assert!(!fallback_clean.is_primary_clean());
    assert!(fallback_clean.fell_back());
    assert!(fallback_clean.delivery.as_ref().unwrap().is_confirmed());

    let primary_unclean = JournalUpdate {
        revision: 4,
        primary: primary_id,
        delivery: Some(RoutedSyncReport {
            destination: primary_id,
            fell_back: false,
            sync: SyncReport {
                sessions: 2,
                sent: usize::MAX,
                received: 5,
                clean: false,
            },
        }),
        elapsed: Duration::from_millis(120),
        timer_wakes: 3,
        next: Some(Duration::from_secs(15)),
    };
    assert!(!primary_unclean.is_primary_clean());
    let report = primary_unclean.delivery.as_ref().unwrap();
    assert!(!report.is_confirmed());
    assert_eq!(report.sync.total_events(), usize::MAX);
}
