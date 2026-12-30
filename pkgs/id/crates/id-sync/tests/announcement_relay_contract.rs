#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome};

#[test]
fn relay_sinks_normalizes_and_rejects_invalid_urls() {
    assert!(DEVELOPING_TODAY_RELAY.starts_with("https://"));

    let sinks = RelaySinks::new([
        "https://relay1.example.com/pkarr/",
        "http://relay2.example.com/pkarr",
    ])
    .unwrap();
    assert_eq!(
        sinks.bases(),
        &[
            "https://relay1.example.com/pkarr".to_owned(),
            "http://relay2.example.com/pkarr".to_owned(),
        ]
    );

    assert!(RelaySinks::new(["ftp://bad.example.com"]).is_err());
    assert!(RelaySinks::new(["https://"]).is_err());
    assert!(RelaySinks::new(["https://relay.example.com?q=1"]).is_err());
    assert!(RelaySinks::new(["https://a.example.com", "https://a.example.com/"]).is_err());
}

#[test]
fn publish_report_tracks_succeeded_and_contested() {
    let ok_report = PublishReport {
        outcomes: vec![
            ("r1".to_owned(), SinkOutcome::Accepted),
            (
                "r2".to_owned(),
                SinkOutcome::Unreachable {
                    error: "timeout".to_owned(),
                },
            ),
        ],
    };
    assert!(ok_report.succeeded());
    assert!(!ok_report.contested());

    let stale_report = PublishReport {
        outcomes: vec![("r1".to_owned(), SinkOutcome::Stale)],
    };
    assert!(!stale_report.succeeded());
    assert!(stale_report.contested());
}
