#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_bevy_presenter::world_host::{
    DEFAULT_CAPACITY, EmbeddedHost, HostSettings, WORLD_CLOSED, WorldRules,
};

#[test]
fn embedded_host_arena_initializes_and_closes_cleanly() {
    assert_eq!(DEFAULT_CAPACITY, 8);
    assert_eq!(WORLD_CLOSED, "the world is closed");

    let rules = WorldRules::arena();
    assert!(rules.half_extent.is_some());

    let settings = HostSettings::arena(vec!["Screen".to_owned()]);
    assert_eq!(settings.capacity, DEFAULT_CAPACITY);

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("id-bevy-presenter-host-{stamp}.jsonl"));

    let host = EmbeddedHost::arena(&path, vec!["Screen".to_owned()]).unwrap();
    assert!(!host.is_closed());
    assert_eq!(host.present(), 0);
    assert!(!host.journal().is_empty());
    assert!(host.head().is_some());

    host.close().unwrap();
    assert!(host.is_closed());

    let _ = std::fs::remove_file(&path);
}
