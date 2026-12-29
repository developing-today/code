//! Spec-derived test table: `deprecation_notice` projection and indexing (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/deprecation_notice.rs`:
//! - `VersionNotice` projects RFC 9745 `Deprecation` (`@<unix-sec>`) and optional
//!   RFC 8594 `Sunset` (IMF-fixdate in GMT) headers strictly onto its exact `subject`.
//! - Valid UTC timestamps span years 1970..=9999 (`0..=253_402_300_799`); values
//!   outside this range fail with `NoticeError::DateOutOfRange`.
//! - A live-service `sunsets_at` earlier than `deprecates_at` fails with
//!   `NoticeError::SunsetBeforeDeprecation`; equal timestamps are valid.
//! - `NoticePhase` transitions at exact second boundaries:
//!   `now < deprecates_at` -> `Scheduled` (`"scheduled"`),
//!   `deprecates_at <= now < sunsets_at` (or no sunset) -> `Deprecated` (`"deprecated"`),
//!   `now >= sunsets_at` -> `AnnouncedSunsetReached` (`"announced_sunset_reached"`).
//! - `review_exact` and `NoticeIndex` never pick a winner among duplicate subjects
//!   (`NoticeReviewError::AmbiguousSubject`) and never validate unrelated schedules.
//! - `NoticeIndex::new` caps input length at `max_records.min(4096)` and rejects
//!   oversized inputs with `NoticeIndexTooLarge`.
//!
//! Coverage statement: covers exact-subject matching, wire header formatting,
//! timestamp range and ordering bounds, phase boundary transitions, duplicate-subject
//! ambiguity, unrelated-record isolation, and `NoticeIndex` budget/query invariants.

use id_core::deprecation_notice::{
    NoticeError, NoticeHeaders, NoticeIndex, NoticeIndexTooLarge, NoticePhase, NoticeReview,
    NoticeReviewError, VersionNotice, review_exact,
};

const MAX_VALID_UTC: i64 = 253_402_300_799;

#[test]
fn spec_table_phase_display_and_as_str() {
    let cases: [(NoticePhase, &str); 3] = [
        (NoticePhase::Scheduled, "scheduled"),
        (NoticePhase::Deprecated, "deprecated"),
        (
            NoticePhase::AnnouncedSunsetReached,
            "announced_sunset_reached",
        ),
    ];

    for (phase, expected) in cases {
        assert_eq!(phase.as_str(), expected);
        assert_eq!(phase.to_string(), expected);
    }
}

#[test]
fn spec_table_project_http_exact_subject_and_wire_formats() {
    let cases: [(
        &str,
        VersionNotice<'_>,
        &str,
        Result<Option<NoticeHeaders>, NoticeError>,
    ); 9] = [
        (
            "exact_match_with_sunset",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: 1_798_761_600,
                sunsets_at: Some(1_803_859_200),
            },
            "world-api:v1",
            Ok(Some(NoticeHeaders {
                deprecation: "@1798761600".to_owned(),
                sunset: Some("Mon, 01 Mar 2027 00:00:00 GMT".to_owned()),
            })),
        ),
        (
            "exact_match_without_sunset",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: 0,
                sunsets_at: None,
            },
            "world-api:v1",
            Ok(Some(NoticeHeaders {
                deprecation: "@0".to_owned(),
                sunset: None,
            })),
        ),
        (
            "epoch_zero_equal_deprecation_and_sunset",
            VersionNotice {
                subject: "epoch-api:v0",
                deprecates_at: 0,
                sunsets_at: Some(0),
            },
            "epoch-api:v0",
            Ok(Some(NoticeHeaders {
                deprecation: "@0".to_owned(),
                sunset: Some("Thu, 01 Jan 1970 00:00:00 GMT".to_owned()),
            })),
        ),
        (
            "max_supported_year_9999",
            VersionNotice {
                subject: "far-future:v1",
                deprecates_at: MAX_VALID_UTC,
                sunsets_at: Some(MAX_VALID_UTC),
            },
            "far-future:v1",
            Ok(Some(NoticeHeaders {
                deprecation: format!("@{MAX_VALID_UTC}"),
                sunset: Some("Fri, 31 Dec 9999 23:59:59 GMT".to_owned()),
            })),
        ),
        (
            "prefix_mismatch_ignored_even_if_schedule_invalid",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: -5,
                sunsets_at: Some(-10),
            },
            "world-api:v1/extra",
            Ok(None),
        ),
        (
            "negative_deprecation_rejected",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: -1,
                sunsets_at: None,
            },
            "world-api:v1",
            Err(NoticeError::DateOutOfRange),
        ),
        (
            "deprecation_past_9999_rejected",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: MAX_VALID_UTC + 1,
                sunsets_at: None,
            },
            "world-api:v1",
            Err(NoticeError::DateOutOfRange),
        ),
        (
            "sunset_past_9999_rejected",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: 100,
                sunsets_at: Some(MAX_VALID_UTC + 1),
            },
            "world-api:v1",
            Err(NoticeError::DateOutOfRange),
        ),
        (
            "sunset_before_deprecation_rejected",
            VersionNotice {
                subject: "world-api:v1",
                deprecates_at: 1_000,
                sunsets_at: Some(999),
            },
            "world-api:v1",
            Err(NoticeError::SunsetBeforeDeprecation),
        ),
    ];

    for (name, notice, resource, expected) in cases {
        assert_eq!(notice.project_http(resource), expected, "case {name}");
    }
}

#[test]
fn spec_table_phase_at_exact_boundaries() {
    let with_sunset = VersionNotice {
        subject: "svc:v1",
        deprecates_at: 1_000,
        sunsets_at: Some(2_000),
    };
    let same_instant = VersionNotice {
        subject: "svc:instant",
        deprecates_at: 1_000,
        sunsets_at: Some(1_000),
    };
    let no_sunset = VersionNotice {
        subject: "svc:open",
        deprecates_at: 1_000,
        sunsets_at: None,
    };

    let cases: [(
        &str,
        VersionNotice<'_>,
        &str,
        i64,
        Result<Option<NoticePhase>, NoticeError>,
    ); 12] = [
        (
            "before_deprecation",
            with_sunset,
            "svc:v1",
            999,
            Ok(Some(NoticePhase::Scheduled)),
        ),
        (
            "at_deprecation",
            with_sunset,
            "svc:v1",
            1_000,
            Ok(Some(NoticePhase::Deprecated)),
        ),
        (
            "before_sunset",
            with_sunset,
            "svc:v1",
            1_999,
            Ok(Some(NoticePhase::Deprecated)),
        ),
        (
            "at_sunset",
            with_sunset,
            "svc:v1",
            2_000,
            Ok(Some(NoticePhase::AnnouncedSunsetReached)),
        ),
        (
            "after_sunset",
            with_sunset,
            "svc:v1",
            2_001,
            Ok(Some(NoticePhase::AnnouncedSunsetReached)),
        ),
        (
            "same_instant_before",
            same_instant,
            "svc:instant",
            999,
            Ok(Some(NoticePhase::Scheduled)),
        ),
        (
            "same_instant_at_boundary",
            same_instant,
            "svc:instant",
            1_000,
            Ok(Some(NoticePhase::AnnouncedSunsetReached)),
        ),
        (
            "no_sunset_before",
            no_sunset,
            "svc:open",
            0,
            Ok(Some(NoticePhase::Scheduled)),
        ),
        (
            "no_sunset_max_time",
            no_sunset,
            "svc:open",
            MAX_VALID_UTC,
            Ok(Some(NoticePhase::Deprecated)),
        ),
        (
            "non_matching_subject_skips_now_check",
            with_sunset,
            "svc:other",
            -1,
            Ok(None),
        ),
        (
            "matching_subject_negative_now",
            with_sunset,
            "svc:v1",
            -1,
            Err(NoticeError::DateOutOfRange),
        ),
        (
            "matching_subject_overflow_now",
            with_sunset,
            "svc:v1",
            MAX_VALID_UTC + 1,
            Err(NoticeError::DateOutOfRange),
        ),
    ];

    for (name, notice, resource, now, expected) in cases {
        assert_eq!(notice.phase_at(resource, now), expected, "case {name}");
    }
}

#[test]
fn spec_table_review_exact_and_notice_index_parity() -> Result<(), NoticeIndexTooLarge> {
    let records = [
        VersionNotice {
            subject: "dup:v1",
            deprecates_at: 100,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "dup:v1",
            deprecates_at: 100,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "bad:v1",
            deprecates_at: 500,
            sunsets_at: Some(400),
        },
        VersionNotice {
            subject: "good:v1",
            deprecates_at: 0,
            sunsets_at: Some(0),
        },
    ];

    let index = NoticeIndex::new(&records, 16)?;
    assert!(!index.is_empty());
    assert_eq!(index.len(), 3);
    assert_eq!(index.ambiguous_count(), 1);
    assert!(index.contains_subject("dup:v1"));
    assert!(!index.contains_subject("absent:v1"));
    let ordered: Vec<&str> = index.subjects().collect();
    assert_eq!(ordered, vec!["bad:v1", "dup:v1", "good:v1"]);

    let queries: [(
        &str,
        &str,
        i64,
        Result<Option<NoticeReview>, NoticeReviewError>,
    ); 5] = [
        ("missing_subject", "absent:v1", 10, Ok(None)),
        (
            "duplicate_subject_ambiguous",
            "dup:v1",
            10,
            Err(NoticeReviewError::AmbiguousSubject),
        ),
        (
            "invalid_matching_schedule",
            "bad:v1",
            10,
            Err(NoticeReviewError::InvalidSchedule(
                NoticeError::SunsetBeforeDeprecation,
            )),
        ),
        (
            "valid_subject_ignores_bad_peers",
            "good:v1",
            0,
            Ok(Some(NoticeReview {
                phase: NoticePhase::AnnouncedSunsetReached,
                headers: NoticeHeaders {
                    deprecation: "@0".to_owned(),
                    sunset: Some("Thu, 01 Jan 1970 00:00:00 GMT".to_owned()),
                },
            })),
        ),
        (
            "valid_subject_invalid_now",
            "good:v1",
            -1,
            Err(NoticeReviewError::InvalidSchedule(
                NoticeError::DateOutOfRange,
            )),
        ),
    ];

    for (name, resource, now, expected) in queries {
        assert_eq!(
            review_exact(&records, resource, now),
            expected,
            "review_exact {name}"
        );
        assert_eq!(index.review(resource, now), expected, "index.review {name}");
    }

    assert_eq!(
        NoticeIndex::new(&records, 3).err(),
        Some(NoticeIndexTooLarge)
    );
    let empty = NoticeIndex::new(&[], 0)?;
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.ambiguous_count(), 0);
    Ok(())
}
