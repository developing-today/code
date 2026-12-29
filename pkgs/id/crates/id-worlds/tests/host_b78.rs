//! Integration contract tests for `id_worlds::host` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::str::FromStr;

use id_worlds::host::{
    HOST_FILE_NAME, HOST_FILE_VERSION, HostLifecycle, LifecycleState, WakeMode, WorldRecord,
};
use tempfile::tempdir;

#[test]
fn lifecycle_state_and_wake_mode_codecs() {
    assert_eq!(HOST_FILE_VERSION, 1);
    assert_eq!(HOST_FILE_NAME, "host.json");
    assert_eq!(LifecycleState::ALL.len(), 3);
    assert_eq!(LifecycleState::default(), LifecycleState::Asleep);
    assert_eq!(LifecycleState::Live.to_string(), "live");
    assert_eq!(LifecycleState::Asleep.to_string(), "asleep");
    assert_eq!(LifecycleState::Archived.to_string(), "archived");

    assert_eq!(WakeMode::default(), WakeMode::Connect);
    assert_eq!(WakeMode::Connect.to_string(), "connect");
    assert_eq!(WakeMode::Operator.to_string(), "operator");
    assert_eq!(WakeMode::from_str("connect").unwrap(), WakeMode::Connect);
    assert_eq!(WakeMode::from_str("operator").unwrap(), WakeMode::Operator);
    assert!(WakeMode::from_str("invalid").is_err());

    let rec = WorldRecord::default();
    assert_eq!(rec.state, LifecycleState::Asleep);
    assert!(!rec.pinned);
    assert_eq!(rec.wake, WakeMode::Connect);
    assert!(rec.jurisdiction().is_none());
}

#[test]
fn host_lifecycle_open_creates_and_reloads_host_file() {
    let dir = tempdir().unwrap();
    let _host = HostLifecycle::open(dir.path()).unwrap();
    assert!(dir.path().join(HOST_FILE_NAME).is_file());

    let _reopened = HostLifecycle::open(dir.path()).unwrap();
}
