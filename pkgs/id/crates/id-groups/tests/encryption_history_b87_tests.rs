#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::str::FromStr;

use id_groups::encryption::history::{HISTORY_WAIT, RECENT_LARGE, RECENT_SMALL};
use id_groups::encryption::{HistoryMode, HistoryModeError};
use id_groups::groups::History;

#[test]
fn history_mode_constants_and_recent_validation() {
    assert_eq!(HISTORY_WAIT.as_secs(), 30);
    assert_eq!(RECENT_SMALL, 32);
    assert_eq!(RECENT_LARGE, 128);

    assert_eq!(HistoryMode::recent(0), Err(HistoryModeError::EmptyWindow));
    assert_eq!(HistoryMode::recent(16), Ok(HistoryMode::Recent(16)));
}

#[test]
fn history_mode_from_str_and_display_roundtrip() {
    assert_eq!(HistoryMode::from_str("full"), Ok(HistoryMode::Full));
    assert_eq!(HistoryMode::Full.to_string(), "full");

    assert_eq!(
        HistoryMode::from_str("recent:32"),
        Ok(HistoryMode::Recent(32))
    );
    assert_eq!(HistoryMode::Recent(32).to_string(), "recent:32");

    assert_eq!(
        HistoryMode::from_str("recent:0"),
        Err(HistoryModeError::EmptyWindow)
    );
    assert!(matches!(
        HistoryMode::from_str("bogus"),
        Err(HistoryModeError::Unknown(_))
    ));
}

#[test]
fn history_mode_from_policy_maps_all_variants() {
    assert_eq!(
        HistoryMode::from_policy(History::Full),
        Some(HistoryMode::Full)
    );
    assert_eq!(
        HistoryMode::from_policy(History::Recent(RECENT_SMALL)),
        Some(HistoryMode::Recent(RECENT_SMALL))
    );
    assert_eq!(HistoryMode::from_policy(History::Recent(0)), None);
    assert_eq!(HistoryMode::from_policy(History::FromJoin), None);
    assert_eq!(HistoryMode::from_policy(History::Causal), None);
}
