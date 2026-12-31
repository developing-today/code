#![forbid(unsafe_code)]
//! Integration contract tests for `id_core::deprecation_notice` (RFC 9745 / RFC 8594).
//!
//! Refs #10181

use id_core::deprecation_notice::{
    NoticeError, NoticeHeaders, NoticeIndex, NoticeIndexTooLarge, NoticePhase, NoticeReview,
    NoticeReviewError, VersionNotice, review_exact,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const JAN_1_2025: i64 = 1_735_689_600;
const JAN_1_2026: i64 = 1_767_225_600;

#[test]
fn project_http_formats_deprecation_and_optional_sunset() -> TestResult {
    let without_sunset = VersionNotice {
        subject: "v1/items",
        deprecates_at: JAN_1_2025,
        sunsets_at: None,
    };
    let headers_no_sunset = without_sunset.project_http("v1/items")?;
    assert_eq!(
        headers_no_sunset,
        Some(NoticeHeaders {
            deprecation: "@1735689600".to_owned(),
            sunset: None,
        })
    );
    assert_eq!(without_sunset.project_http("v2/items")?, None);

    let with_sunset = VersionNotice {
        subject: "v1/items",
        deprecates_at: JAN_1_2025,
        sunsets_at: Some(JAN_1_2026),
    };
    let headers_with_sunset = with_sunset.project_http("v1/items")?;
    assert_eq!(
        headers_with_sunset,
        Some(NoticeHeaders {
            deprecation: "@1735689600".to_owned(),
            sunset: Some("Thu, 01 Jan 2026 00:00:00 GMT".to_owned()),
        })
    );

    let same_instant = VersionNotice {
        subject: "v1/same",
        deprecates_at: JAN_1_2025,
        sunsets_at: Some(JAN_1_2025),
    };
    let headers_same = same_instant.project_http("v1/same")?;
    assert_eq!(
        headers_same,
        Some(NoticeHeaders {
            deprecation: "@1735689600".to_owned(),
            sunset: Some("Wed, 01 Jan 2025 00:00:00 GMT".to_owned()),
        })
    );
    Ok(())
}

#[test]
fn project_http_rejects_inverted_and_out_of_range_schedules() {
    let inverted = VersionNotice {
        subject: "v1/inverted",
        deprecates_at: JAN_1_2025,
        sunsets_at: Some(JAN_1_2025 - 1),
    };
    assert_eq!(
        inverted.project_http("v1/inverted"),
        Err(NoticeError::SunsetBeforeDeprecation)
    );
    assert_eq!(inverted.project_http("v1/other"), Ok(None));

    let out_of_range = VersionNotice {
        subject: "v1/overflow",
        deprecates_at: JAN_1_2025,
        sunsets_at: Some(i64::MAX),
    };
    assert_eq!(
        out_of_range.project_http("v1/overflow"),
        Err(NoticeError::DateOutOfRange)
    );
}

#[test]
fn phase_at_transitions_and_display_labels() -> TestResult {
    let notice = VersionNotice {
        subject: "v1/events",
        deprecates_at: JAN_1_2025,
        sunsets_at: Some(JAN_1_2026),
    };

    assert_eq!(notice.phase_at("v2/events", JAN_1_2025)?, None);

    let scheduled = notice.phase_at("v1/events", JAN_1_2025 - 1)?;
    assert_eq!(scheduled, Some(NoticePhase::Scheduled));
    assert_eq!(NoticePhase::Scheduled.as_str(), "scheduled");
    assert_eq!(NoticePhase::Scheduled.to_string(), "scheduled");

    let at_deprecation = notice.phase_at("v1/events", JAN_1_2025)?;
    assert_eq!(at_deprecation, Some(NoticePhase::Deprecated));
    assert_eq!(NoticePhase::Deprecated.as_str(), "deprecated");
    assert_eq!(NoticePhase::Deprecated.to_string(), "deprecated");

    let mid_window = notice.phase_at("v1/events", JAN_1_2026 - 1)?;
    assert_eq!(mid_window, Some(NoticePhase::Deprecated));

    let at_sunset = notice.phase_at("v1/events", JAN_1_2026)?;
    assert_eq!(at_sunset, Some(NoticePhase::AnnouncedSunsetReached));
    assert_eq!(
        NoticePhase::AnnouncedSunsetReached.as_str(),
        "announced_sunset_reached"
    );
    assert_eq!(
        NoticePhase::AnnouncedSunsetReached.to_string(),
        "announced_sunset_reached"
    );

    let no_sunset = VersionNotice {
        subject: "v1/open",
        deprecates_at: JAN_1_2025,
        sunsets_at: None,
    };
    assert_eq!(
        no_sunset.phase_at("v1/open", JAN_1_2026 + 86_400)?,
        Some(NoticePhase::Deprecated)
    );
    Ok(())
}

#[test]
fn review_exact_handles_unique_missing_ambiguous_and_invalid_entries() -> TestResult {
    let notices = [
        VersionNotice {
            subject: "v1/alpha",
            deprecates_at: JAN_1_2025,
            sunsets_at: Some(JAN_1_2026),
        },
        VersionNotice {
            subject: "v1/dup",
            deprecates_at: JAN_1_2025,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "v1/dup",
            deprecates_at: JAN_1_2026,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "v1/broken",
            deprecates_at: JAN_1_2026,
            sunsets_at: Some(JAN_1_2025),
        },
    ];

    let review = review_exact(&notices, "v1/alpha", JAN_1_2025)?;
    assert_eq!(
        review,
        Some(NoticeReview {
            phase: NoticePhase::Deprecated,
            headers: NoticeHeaders {
                deprecation: "@1735689600".to_owned(),
                sunset: Some("Thu, 01 Jan 2026 00:00:00 GMT".to_owned()),
            },
        })
    );
    assert_eq!(review_exact(&notices, "v1/missing", JAN_1_2025)?, None);
    assert_eq!(
        review_exact(&notices, "v1/dup", JAN_1_2025),
        Err(NoticeReviewError::AmbiguousSubject)
    );
    assert_eq!(
        review_exact(&notices, "v1/broken", JAN_1_2025),
        Err(NoticeReviewError::InvalidSchedule(
            NoticeError::SunsetBeforeDeprecation
        ))
    );
    Ok(())
}

#[test]
fn notice_index_enforces_capacity_and_tracks_ambiguous_subjects() -> TestResult {
    let empty = NoticeIndex::new(&[], 4)?;
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.ambiguous_count(), 0);
    assert_eq!(empty.review("anything", JAN_1_2025)?, None);

    let notices = [
        VersionNotice {
            subject: "v1/zeta",
            deprecates_at: JAN_1_2025,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "v1/alpha",
            deprecates_at: JAN_1_2025,
            sunsets_at: Some(JAN_1_2026),
        },
        VersionNotice {
            subject: "v1/dup",
            deprecates_at: JAN_1_2025,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "v1/dup",
            deprecates_at: JAN_1_2026,
            sunsets_at: None,
        },
    ];

    assert_eq!(NoticeIndex::new(&notices, 2), Err(NoticeIndexTooLarge));

    let index = NoticeIndex::new(&notices, 4)?;
    assert!(!index.is_empty());
    assert_eq!(index.len(), 3);
    assert_eq!(index.ambiguous_count(), 1);
    assert!(index.contains_subject("v1/alpha"));
    assert!(index.contains_subject("v1/dup"));
    assert!(!index.contains_subject("v1/unknown"));

    let subjects: Vec<&str> = index.subjects().collect();
    assert_eq!(subjects, vec!["v1/alpha", "v1/dup", "v1/zeta"]);

    let alpha = index.review("v1/alpha", JAN_1_2026)?;
    assert_eq!(
        alpha.map(|item| item.phase),
        Some(NoticePhase::AnnouncedSunsetReached)
    );
    assert_eq!(
        index.review("v1/dup", JAN_1_2025),
        Err(NoticeReviewError::AmbiguousSubject)
    );
    assert_eq!(index.review("v1/unknown", JAN_1_2025)?, None);
    Ok(())
}
