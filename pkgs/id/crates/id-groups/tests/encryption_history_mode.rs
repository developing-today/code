#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;
use std::time::Duration;

use id_groups::encryption::history::{
    HISTORY_WAIT, HistoryMode, HistoryModeError, RECENT_LARGE, RECENT_SMALL,
};
use id_store::policy::History;

#[test]
fn constants_and_recent_constructor_match_contract() {
    assert_eq!(HISTORY_WAIT, Duration::from_secs(30));
    assert_eq!(RECENT_SMALL, 32);
    assert_eq!(RECENT_LARGE, 128);
    assert_eq!(HistoryMode::recent(0), Err(HistoryModeError::EmptyWindow));
    assert_eq!(HistoryMode::recent(1), Ok(HistoryMode::Recent(1)));
}

#[test]
fn from_str_and_display_round_trip_and_reject_bad_inputs() {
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
    assert_eq!(
        HistoryMode::from_str("latest:5"),
        Err(HistoryModeError::Unknown("latest:5".to_owned()))
    );
    assert_eq!(
        HistoryMode::from_str("recent:abc"),
        Err(HistoryModeError::Unknown("recent:abc".to_owned()))
    );
}

#[test]
fn from_policy_maps_welcome_modes_and_returns_none_for_non_welcome_modes() {
    assert_eq!(
        HistoryMode::from_policy(History::Full),
        Some(HistoryMode::Full)
    );
    assert_eq!(
        HistoryMode::from_policy(History::Recent(16)),
        Some(HistoryMode::Recent(16))
    );
    assert_eq!(HistoryMode::from_policy(History::Recent(0)), None);
    assert_eq!(HistoryMode::from_policy(History::FromJoin), None);
    assert_eq!(HistoryMode::from_policy(History::Causal), None);
}
