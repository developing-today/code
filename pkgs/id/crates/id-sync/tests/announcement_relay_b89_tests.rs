#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};

#[test]
fn relay_sinks_accepts_default_and_multiple_https_bases() {
    let sinks = RelaySinks::new([
        DEVELOPING_TODAY_RELAY,
        "https://relay-two.example.com/pkarr/",
    ])
    .unwrap();
    assert_eq!(sinks.bases().len(), 2);
    assert!(sinks.bases()[0].starts_with("https://"));
    assert!(!sinks.bases()[1].ends_with('/'));
}

#[test]
fn relay_sinks_rejects_empty_or_invalid_bases() {
    // Production contract (announcement_relay.rs RelaySinks::new docs):
    // "An empty list is valid and publishes nowhere."
    let empty: [&str; 0] = [];
    assert_eq!(RelaySinks::new(empty).unwrap().bases().len(), 0);
    assert!(RelaySinks::new([""]).is_err());
    assert!(RelaySinks::new(["ftp://invalid.example.com"]).is_err());
}

#[test]
fn publish_report_tracks_succeeded_and_contested_outcomes() {
    let ok_report = PublishReport {
        outcomes: vec![
            ("https://r1.example.com".to_owned(), SinkOutcome::Accepted),
            (
                "https://r2.example.com".to_owned(),
                SinkOutcome::Unreachable {
                    error: "timeout".to_owned(),
                },
            ),
        ],
    };
    assert!(ok_report.succeeded());
    assert!(!ok_report.contested());

    let contested_report = PublishReport {
        outcomes: vec![
            ("https://r1.example.com".to_owned(), SinkOutcome::Stale),
            (
                "https://r2.example.com".to_owned(),
                SinkOutcome::Refused {
                    status: 403,
                    message: "forbidden".to_owned(),
                },
            ),
        ],
    };
    assert!(!contested_report.succeeded());
    assert!(contested_report.contested());
}

#[test]
fn publish_report_empty_is_neither_succeeded_nor_contested() {
    let empty = PublishReport { outcomes: vec![] };
    assert!(!empty.succeeded());
    assert!(!empty.contested());
}
