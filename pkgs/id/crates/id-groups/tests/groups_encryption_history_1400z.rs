//! Integration tests for `id_groups::encryption::history` and `notice` (#4407).

use std::str::FromStr;

use id_groups::encryption::history::{
    HISTORY_WAIT, HistoryError, HistoryMode, HistoryModeError, RECENT_LARGE, RECENT_SMALL,
};
use id_groups::encryption::notice::{NO_SCHEME, SCHEME_KEY, metadata, scheme_value, status};
use id_groups::groups::{Policy, Scheme};
use id_store::policy::History;

#[test]
fn history_mode_parses_formats_and_maps_policy_variants() -> Result<(), String> {
    assert_eq!(HistoryMode::from_str("full"), Ok(HistoryMode::Full));
    assert!(HistoryMode::Full.is_full());
    assert_eq!(HistoryMode::Full.recent_epochs(), None);
    assert_eq!(HistoryMode::Full.to_string(), "full");

    let small = HistoryMode::recent(RECENT_SMALL).map_err(|err| err.to_string())?;
    assert!(!small.is_full());
    assert_eq!(small.recent_epochs(), Some(32));
    assert_eq!(small.to_string(), "recent:32");
    assert_eq!(HistoryMode::from_str("recent:32"), Ok(small));

    let large = HistoryMode::recent(RECENT_LARGE).map_err(|err| err.to_string())?;
    assert_eq!(large.recent_epochs(), Some(128));
    assert_eq!(large.to_string(), "recent:128");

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
    Ok(())
}

#[test]
fn history_mode_rejects_zero_window_and_malformed_strings() {
    assert_eq!(HistoryMode::recent(0), Err(HistoryModeError::EmptyWindow));
    assert_eq!(HistoryModeError::EmptyWindow.code(), "empty_window");
    assert_eq!(
        HistoryMode::from_str("recent:0"),
        Err(HistoryModeError::EmptyWindow)
    );

    for bad in [
        "",
        "FULL",
        "recent:",
        "recent:-1",
        "recent:abc",
        "causal",
        "from_join",
    ] {
        let err = HistoryMode::from_str(bad).err();
        assert_eq!(
            err.as_ref().map(HistoryModeError::code),
            Some("unknown_history_mode"),
            "expected unknown_history_mode for {bad:?}"
        );
    }
}

#[test]
fn history_error_codes_and_predicates_match_variants() {
    let timeout = HistoryError::Timeout(HISTORY_WAIT);
    assert_eq!(timeout.code(), "timeout");
    assert!(timeout.is_timeout());
    assert!(!timeout.is_refused());

    let refused = HistoryError::Refused;
    assert_eq!(refused.code(), "refused");
    assert!(!refused.is_timeout());
    assert!(refused.is_refused());
}

#[test]
fn notice_reports_none_by_default_and_formats_named_scheme_without_gating() {
    let default_policy = Policy::default();
    assert!(default_policy.is_valid());
    assert_eq!(scheme_value(&default_policy), NO_SCHEME);
    assert_eq!(
        metadata(&default_policy),
        vec![(SCHEME_KEY, "none".to_owned())]
    );
    assert_eq!(status(&default_policy), "scheme: none");

    let encrypted_policy = Policy {
        scheme: Some(Scheme {
            name: "data-scheme".to_owned(),
            version: 1,
        }),
        ..Policy::default()
    };
    assert_eq!(scheme_value(&encrypted_policy), "data-scheme v1");
    assert_eq!(
        metadata(&encrypted_policy),
        vec![(SCHEME_KEY, "data-scheme v1".to_owned())]
    );
    assert_eq!(status(&encrypted_policy), "scheme: data-scheme v1");
}
