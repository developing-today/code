#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::policy::History;
use id_groups::encryption::history::{HistoryMode, HistoryModeError, RECENT_LARGE, RECENT_SMALL};

#[test]
fn history_mode_parses_and_displays_canonical_forms() {
    assert_eq!("full".parse::<HistoryMode>(), Ok(HistoryMode::Full));
    assert_eq!(HistoryMode::Full.to_string(), "full");

    let small = format!("recent:{RECENT_SMALL}");
    assert_eq!(
        small.parse::<HistoryMode>(),
        Ok(HistoryMode::Recent(RECENT_SMALL))
    );
    assert_eq!(
        HistoryMode::Recent(RECENT_LARGE).to_string(),
        format!("recent:{RECENT_LARGE}")
    );
}

#[test]
fn history_mode_rejects_zero_window_and_unknown_strings() {
    assert_eq!(HistoryMode::recent(0), Err(HistoryModeError::EmptyWindow));
    assert_eq!(
        "recent:0".parse::<HistoryMode>(),
        Err(HistoryModeError::EmptyWindow)
    );
    assert_eq!(
        "recent:abc".parse::<HistoryMode>(),
        Err(HistoryModeError::Unknown("recent:abc".to_owned()))
    );
    assert_eq!(
        "none".parse::<HistoryMode>(),
        Err(HistoryModeError::Unknown("none".to_owned()))
    );
}

#[test]
fn history_mode_maps_group_policy_variants() {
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
