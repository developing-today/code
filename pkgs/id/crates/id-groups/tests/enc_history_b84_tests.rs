#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::encryption::history` (Refs #10192).

use std::str::FromStr;

use id_groups::encryption::history::{
    HISTORY_WAIT, HistoryMode, HistoryModeError, RECENT_LARGE, RECENT_SMALL,
};
use id_groups::groups::History;

#[test]
fn history_mode_parses_and_displays_full_and_recent() {
    assert_eq!(
        HistoryMode::from_str("full").expect("full"),
        HistoryMode::Full
    );
    assert_eq!(HistoryMode::Full.to_string(), "full");

    let recent = HistoryMode::from_str("recent:32").expect("recent:32");
    assert_eq!(recent, HistoryMode::Recent(RECENT_SMALL));
    assert_eq!(recent.to_string(), "recent:32");
    assert!(RECENT_LARGE > RECENT_SMALL);
    assert!(HISTORY_WAIT.as_secs() > 0);
}

#[test]
fn history_mode_rejects_zero_window_and_unknown_text() {
    assert!(matches!(
        HistoryMode::recent(0),
        Err(HistoryModeError::EmptyWindow)
    ));
    assert!(matches!(
        HistoryMode::from_str("recent:0"),
        Err(HistoryModeError::EmptyWindow)
    ));
    assert!(matches!(
        HistoryMode::from_str("all-time"),
        Err(HistoryModeError::Unknown(_))
    ));
}

#[test]
fn history_mode_from_policy_maps_none_and_full() {
    assert_eq!(HistoryMode::from_policy(History::FromJoin), None);
    assert_eq!(
        HistoryMode::from_policy(History::Full),
        Some(HistoryMode::Full)
    );
}
