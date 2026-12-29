//! Contract tests for `id_native_shell::directory` constants, section tags,
//! and `DirectoryMarks` JSON round-trips (`Refs #20792`, `Refs #20785`).
//!
//! ABI drift audit note: this suite exercises client-side directory state in
//! `pkgs/id/crates/id-native-shell/src/directory.rs`
//! (`DIRECTORY_REFRESH_INTERVAL`, `DirectoryMarks`, `MAX_RECENT_WORLDS`,
//! `WorldSection`). It runs strictly on the Rust native-shell layer above the
//! Wasm32 guest ABI defined in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::directory::{
    DIRECTORY_REFRESH_INTERVAL, DirectoryMarks, MAX_RECENT_WORLDS, WorldSection,
};

#[test]
fn directory_constants_and_section_tags_are_stable() {
    assert_eq!(MAX_RECENT_WORLDS, 10);
    assert!(DIRECTORY_REFRESH_INTERVAL.as_secs() > 0);
    assert!(!WorldSection::Pinned.tag().is_empty());
    assert!(!WorldSection::Recent.tag().is_empty());
    assert!(!WorldSection::Discovered.tag().is_empty());
}

#[test]
fn directory_marks_pins_recents_and_roundtrips_json() {
    let mut marks = DirectoryMarks::default();
    marks.toggle_pin("world-a");
    assert!(marks.pinned.contains(&"world-a".to_owned()));
    marks.touch_recent("world-b");
    assert_eq!(marks.recent.first().map(String::as_str), Some("world-b"));

    let encoded = marks.to_json();
    let decoded = DirectoryMarks::from_json(&encoded);
    assert_eq!(decoded, marks);

    marks.toggle_pin("world-a");
    assert!(!marks.pinned.contains(&"world-a".to_owned()));
}
