#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_web::default_home::{DefaultHomeState, VALID_DEFAULT_VIEWS};
use std::path::PathBuf;

#[test]
fn default_home_valid_views_contains_expected_entries() {
    assert_eq!(VALID_DEFAULT_VIEWS.len(), 5);
    assert!(VALID_DEFAULT_VIEWS.contains(&"explore_graph"));
    assert!(VALID_DEFAULT_VIEWS.contains(&"stream"));
    assert!(VALID_DEFAULT_VIEWS.contains(&"discover"));
    assert!(VALID_DEFAULT_VIEWS.contains(&"apps"));
    assert!(VALID_DEFAULT_VIEWS.contains(&"qotd"));
}

#[test]
fn default_home_in_memory_state_and_scoped_root_configuration() {
    let state = DefaultHomeState::in_memory(None)
        .expect("create in-memory default home state")
        .with_scoped_fs_root(PathBuf::from("/tmp/id-default-home-contract-nonexistent"));

    assert!(state.store().is_some());
    assert!(state.resolve_scoped_hash("scope-a", "deadbeef").is_none());

    state.pin_tofu("example.internal", 22, "SHA256:abc123".to_owned());
    state.seed_tofu_pin_if_absent("example.internal", 22, "SHA256:ignored");
    state.set_default_ssh_expected_fp("SHA256:defaultfp");
}
