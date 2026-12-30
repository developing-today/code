//! Integration tests for the atomic_write helper (#25399).
use idp_provider::atomic_write::{create_new_file, temp_path_for, write_atomic, write_new};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static N: AtomicU64 = AtomicU64::new(0);

fn unique_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "atomic-write-it-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn write_new_round_trips_and_syncs() {
    let dir = unique_dir("new");
    let p = dir.join("a.bin");
    write_new(&p, b"hello durable world").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"hello durable world");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn second_write_new_is_already_exists_and_preserves_first() {
    let dir = unique_dir("exists");
    let p = dir.join("a.bin");
    write_new(&p, b"first").unwrap();
    let err = write_new(&p, b"second").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    let err = create_new_file(&p).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&p).unwrap(), b"first");
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn write_atomic_replaces_atomically_and_leaves_no_temp() {
    let dir = unique_dir("replace");
    let p = dir.join("state.bin");
    write_atomic(&p, b"v1").unwrap();
    write_atomic(&p, b"v2").unwrap();
    write_atomic(&p, b"").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"");
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["state.bin".to_string()]);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn temp_path_is_in_same_dir_and_unique() {
    let target = PathBuf::from("/some/dir/state.bin");
    let a = temp_path_for(&target);
    let b = temp_path_for(&target);
    assert_ne!(a, b);
    assert_eq!(a.parent(), target.parent());
    assert!(
        a.file_name()
            .unwrap()
            .to_string_lossy()
            .contains("state.bin")
    );
}

#[test]
fn write_atomic_missing_parent_errors_and_creates_nothing() {
    let dir = unique_dir("missing");
    let p = dir.join("gone").join("state.bin");
    assert!(write_atomic(&p, b"x").is_err());
    assert!(!dir.join("gone").exists());
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn empty_and_large_payloads_round_trip() {
    let dir = unique_dir("sizes");
    let p = dir.join("big.bin");
    let big = vec![0xABu8; 1 << 20];
    write_atomic(&p, &big).unwrap();
    assert_eq!(fs::read(&p).unwrap(), big);
    fs::remove_dir_all(&dir).ok();
}
