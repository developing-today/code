#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::encryption::roster` (Refs #10192).

use id_groups::encryption::roster::{Roster, RosterState};

#[test]
fn roster_initial_state_serializes_and_deserializes() {
    let state = Roster::initial_state();
    let json = serde_json::to_string(&state).expect("RosterState serializes");
    let restored: RosterState = serde_json::from_str(&json).expect("RosterState deserializes");
    let json2 = serde_json::to_string(&restored).expect("re-serializes");
    assert_eq!(json, json2);
}

#[test]
fn roster_marker_type_is_copy_and_debug() {
    let r = Roster;
    let r_copy = r;
    assert_eq!(format!("{r:?}"), format!("{r_copy:?}"));
}

#[test]
fn roster_initial_state_clone_matches_debug() {
    let state = Roster::initial_state();
    let cloned = state.clone();
    assert_eq!(format!("{state:?}"), format!("{cloned:?}"));
}
