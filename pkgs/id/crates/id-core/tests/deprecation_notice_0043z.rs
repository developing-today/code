//! Regression tests for `id_core::deprecation_notice` covering RFC 9745 /
//! RFC 8594 header projection, `NoticePhase` transitions, exact-subject
//! ambiguity refusal, and `NoticeIndex` budget and observability helpers
//! (Refs #3447).

use id_core::deprecation_notice::{
    NoticeError, NoticeIndex, NoticeIndexTooLarge, NoticePhase, NoticeReviewError, VersionNotice,
    review_exact,
};

#[test]
fn review_exact_tracks_phases_and_projects_rfc9745_and_rfc8594_headers()
-> Result<(), Box<dyn std::error::Error>> {
    let notice = VersionNotice {
        subject: "id.api/v1/checklist",
        deprecates_at: 1_800_000_000,
        sunsets_at: Some(1_800_086_400),
    };
    let notices = [notice];

    // Before deprecation -> Scheduled.
    let scheduled = review_exact(&notices, "id.api/v1/checklist", 1_799_999_999)?
        .ok_or("expected scheduled review")?;
    assert_eq!(scheduled.phase, NoticePhase::Scheduled);
    assert_eq!(scheduled.phase.as_str(), "scheduled");
    assert_eq!(scheduled.phase.to_string(), "scheduled");
    assert_eq!(scheduled.headers.deprecation, "@1800000000");
    let sunset = scheduled
        .headers
        .sunset
        .as_deref()
        .ok_or("expected sunset header")?;
    assert!(sunset.ends_with(" GMT"));

    // At exact deprecation second -> Deprecated.
    let deprecated = review_exact(&notices, "id.api/v1/checklist", 1_800_000_000)?
        .ok_or("expected deprecated review")?;
    assert_eq!(deprecated.phase, NoticePhase::Deprecated);
    assert_eq!(deprecated.phase.as_str(), "deprecated");

    // At exact sunset second -> AnnouncedSunsetReached.
    let reached = review_exact(&notices, "id.api/v1/checklist", 1_800_086_400)?
        .ok_or("expected sunset-reached review")?;
    assert_eq!(reached.phase, NoticePhase::AnnouncedSunsetReached);
    assert_eq!(reached.phase.as_str(), "announced_sunset_reached");

    // Non-matching subject returns None without interpreting unrelated notices.
    assert_eq!(
        review_exact(&notices, "id.api/v2/checklist", 1_800_000_000)?,
        None
    );
    assert_eq!(notice.project_http("id.api/v2/checklist")?, None);
    let projected = notice
        .project_http("id.api/v1/checklist")?
        .ok_or("expected projected headers")?;
    assert_eq!(projected, scheduled.headers);
    Ok(())
}

#[test]
fn review_exact_refuses_ambiguous_subjects_and_invalid_schedules() {
    let dup = [
        VersionNotice {
            subject: "id.api/v1/dup",
            deprecates_at: 1_800_000_000,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "id.api/v1/dup",
            deprecates_at: 1_800_000_000,
            sunsets_at: None,
        },
    ];
    assert_eq!(
        review_exact(&dup, "id.api/v1/dup", 1_800_000_000),
        Err(NoticeReviewError::AmbiguousSubject)
    );

    let bad_order = [VersionNotice {
        subject: "id.api/v1/bad",
        deprecates_at: 1_800_000_100,
        sunsets_at: Some(1_800_000_099),
    }];
    assert_eq!(
        review_exact(&bad_order, "id.api/v1/bad", 1_800_000_000),
        Err(NoticeReviewError::InvalidSchedule(
            NoticeError::SunsetBeforeDeprecation
        ))
    );

    // Negative Unix seconds (pre-1970) are outside supported years 1970-9999.
    let out_of_range = [VersionNotice {
        subject: "id.api/v1/early",
        deprecates_at: -1,
        sunsets_at: None,
    }];
    assert_eq!(
        review_exact(&out_of_range, "id.api/v1/early", 1_800_000_000),
        Err(NoticeReviewError::InvalidSchedule(
            NoticeError::DateOutOfRange
        ))
    );
    assert_eq!(
        review_exact(
            &[VersionNotice {
                subject: "id.api/v1/ok",
                deprecates_at: 1_800_000_000,
                sunsets_at: None,
            }],
            "id.api/v1/ok",
            -1
        ),
        Err(NoticeReviewError::InvalidSchedule(
            NoticeError::DateOutOfRange
        ))
    );
}

#[test]
fn notice_index_enforces_record_budget_tracks_ambiguity_and_sorts_subjects()
-> Result<(), Box<dyn std::error::Error>> {
    let records = [
        VersionNotice {
            subject: "z.service/v1",
            deprecates_at: 1_800_000_000,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "a.service/v1",
            deprecates_at: 1_800_000_000,
            sunsets_at: None,
        },
        VersionNotice {
            subject: "a.service/v1",
            deprecates_at: 1_800_000_500,
            sunsets_at: None,
        },
    ];

    assert_eq!(
        NoticeIndex::new(&records, 2).err(),
        Some(NoticeIndexTooLarge)
    );

    let index = NoticeIndex::new(&records, 3)?;
    assert!(!index.is_empty());
    assert_eq!(index.len(), 2);
    assert_eq!(index.ambiguous_count(), 1);
    assert!(index.contains_subject("a.service/v1"));
    assert!(index.contains_subject("z.service/v1"));
    assert!(!index.contains_subject("m.service/v1"));

    let ordered: Vec<&str> = index.subjects().collect();
    assert_eq!(ordered, vec!["a.service/v1", "z.service/v1"]);

    assert_eq!(
        index.review("a.service/v1", 1_800_000_000),
        Err(NoticeReviewError::AmbiguousSubject)
    );
    let ok = index
        .review("z.service/v1", 1_800_000_000)?
        .ok_or("expected z.service/v1 review")?;
    assert_eq!(ok.phase, NoticePhase::Deprecated);
    assert_eq!(ok.headers.sunset, None);
    assert_eq!(index.review("missing/v1", 1_800_000_000)?, None);
    Ok(())
}
