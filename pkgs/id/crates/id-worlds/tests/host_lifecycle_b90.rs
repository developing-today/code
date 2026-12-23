#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::host::{
    HOST_FILE_NAME, HOST_FILE_VERSION, HostFile, LifecycleState, WakeMode,
};

#[test]
fn host_constants_and_lifecycle_states_match_contract() {
    assert_eq!(HOST_FILE_VERSION, 1);
    assert_eq!(HOST_FILE_NAME, "host.json");
    assert_eq!(
        LifecycleState::ALL,
        [
            LifecycleState::Live,
            LifecycleState::Asleep,
            LifecycleState::Archived,
        ]
    );
    assert_ne!(WakeMode::Connect, WakeMode::Operator);
}

#[test]
fn host_file_empty_save_and_load_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let expected_path = HostFile::path_for(dir.path());
    assert!(expected_path.ends_with(HOST_FILE_NAME));

    let empty = HostFile::empty(dir.path());
    assert_eq!(empty.version, HOST_FILE_VERSION);
    assert!(empty.worlds.is_empty());

    empty.save(dir.path()).unwrap();
    assert!(expected_path.exists());

    let loaded = HostFile::load(dir.path()).unwrap();
    assert_eq!(loaded.version, HOST_FILE_VERSION);
    assert!(loaded.worlds.is_empty());
}

#[test]
fn read_or_rebuild_creates_host_file_for_empty_root() {
    let dir = tempfile::tempdir().unwrap();
    let rebuilt = HostFile::read_or_rebuild(dir.path()).unwrap();
    assert_eq!(rebuilt.version, HOST_FILE_VERSION);
    assert!(rebuilt.worlds.is_empty());

    let snap_root = rebuilt.snapshot_root(dir.path());
    assert!(snap_root.starts_with(dir.path()));
}
