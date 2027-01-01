//! Offline-replay verification tests for [`id_core::deprecation_notice`]
//! (Refs #3447).
//!
//! These tests exercise deterministic timestamp-boundary transitions,
//! RFC 9745 / RFC 8594 header formatting, exact-subject matching,
//! duplicate-subject ambiguity refusal, `NoticeIndex` budget & deferred
//! validation behavior, and permutation invariance without network or disk I/O.

use id_core::deprecation_notice::{
    NoticeError, NoticeIndex, NoticeIndexTooLarge, NoticePhase, NoticeReviewError, VersionNotice,
    review_exact,
};

const MAX_UNIX_SEC: i64 = 253_402_300_799; // 9999-12-31T23:59:59Z
const DEP: i64 = 1_800_000_000;
const SUN: i64 = 1_800_086_400; // +24h

const SAMPLE: VersionNotice<'_> = VersionNotice {
    subject: "api:v1",
    deprecates_at: DEP,
    sunsets_at: Some(SUN),
};

#[test]
fn phase_transitions_are_exact_at_second_boundaries() {
    assert_eq!(
        SAMPLE.phase_at("api:v1", DEP - 1),
        Ok(Some(NoticePhase::Scheduled))
    );
    assert_eq!(
        SAMPLE.phase_at("api:v1", DEP),
        Ok(Some(NoticePhase::Deprecated))
    );
    assert_eq!(
        SAMPLE.phase_at("api:v1", SUN - 1),
        Ok(Some(NoticePhase::Deprecated))
    );
    assert_eq!(
        SAMPLE.phase_at("api:v1", SUN),
        Ok(Some(NoticePhase::AnnouncedSunsetReached))
    );

    assert_eq!(NoticePhase::Scheduled.as_str(), "scheduled");
    assert_eq!(NoticePhase::Deprecated.as_str(), "deprecated");
    assert_eq!(
        NoticePhase::AnnouncedSunsetReached.as_str(),
        "announced_sunset_reached"
    );
}

#[test]
fn equal_deprecation_and_sunset_transitions_directly_to_sunset_reached() {
    let notice = VersionNotice {
        subject: "api:instant",
        deprecates_at: DEP,
        sunsets_at: Some(DEP),
    };
    assert_eq!(
        notice.phase_at("api:instant", DEP - 1),
        Ok(Some(NoticePhase::Scheduled))
    );
    // Current contract: `sunsets_at == deprecates_at` is accepted, and `phase()`
    // checks `now >= sunset` first, skipping `NoticePhase::Deprecated`.
    assert_eq!(
        notice.phase_at("api:instant", DEP),
        Ok(Some(NoticePhase::AnnouncedSunsetReached))
    );
}

#[test]
fn timestamp_range_boundaries_and_sunset_before_deprecation_fail_closed() {
    let min_ok = VersionNotice {
        subject: "api:epoch",
        deprecates_at: 0,
        sunsets_at: Some(MAX_UNIX_SEC),
    };
    assert!(min_ok.project_http("api:epoch").is_ok());
    assert_eq!(
        min_ok.phase_at("api:epoch", 0),
        Ok(Some(NoticePhase::Deprecated))
    );
    assert_eq!(
        min_ok.phase_at("api:epoch", MAX_UNIX_SEC),
        Ok(Some(NoticePhase::AnnouncedSunsetReached))
    );
    assert_eq!(
        min_ok.phase_at("api:epoch", -1),
        Err(NoticeError::DateOutOfRange)
    );
    assert_eq!(
        min_ok.phase_at("api:epoch", MAX_UNIX_SEC + 1),
        Err(NoticeError::DateOutOfRange)
    );

    let inverted = VersionNotice {
        subject: "api:bad",
        deprecates_at: SUN,
        sunsets_at: Some(DEP),
    };
    assert_eq!(
        inverted.project_http("api:bad"),
        Err(NoticeError::SunsetBeforeDeprecation)
    );
    assert_eq!(
        inverted.phase_at("api:bad", DEP),
        Err(NoticeError::SunsetBeforeDeprecation)
    );
}

#[test]
fn exact_subject_matching_never_prefixes_or_normalizes() {
    let notices = [SAMPLE];
    assert_eq!(review_exact(&notices, "api:v1 ", DEP), Ok(None));
    assert_eq!(review_exact(&notices, "API:V1", DEP), Ok(None));
    assert_eq!(review_exact(&notices, "api:v1/extra", DEP), Ok(None));
    assert_eq!(review_exact(&notices, "api", DEP), Ok(None));
}

#[test]
fn review_exact_and_index_agree_across_record_permutations() {
    let other = VersionNotice {
        subject: "api:v2",
        deprecates_at: DEP + 100,
        sunsets_at: None,
    };
    let fwd = [SAMPLE, other];
    let rev = [other, SAMPLE];

    let r1 = review_exact(&fwd, "api:v1", DEP);
    let r2 = review_exact(&rev, "api:v1", DEP);
    assert_eq!(r1, r2);

    let idx1 = NoticeIndex::new(&fwd, 16);
    let idx2 = NoticeIndex::new(&rev, 16);
    assert!(idx1.is_ok() && idx2.is_ok());
    if let (Ok(i1), Ok(i2)) = (idx1, idx2) {
        assert_eq!(i1.len(), 2);
        assert_eq!(i1.ambiguous_count(), 0);
        assert!(!i1.is_empty());
        assert!(i1.contains_subject("api:v1"));
        assert_eq!(i1.review("api:v1", DEP), r1);
        assert_eq!(i2.review("api:v1", DEP), r2);
        let keys: Vec<&str> = i1.subjects().collect();
        assert_eq!(keys, vec!["api:v1", "api:v2"]);
    }
}

#[test]
fn duplicate_subjects_fail_closed_even_when_identical() {
    let dupes = [SAMPLE, SAMPLE];
    assert_eq!(
        review_exact(&dupes, "api:v1", DEP),
        Err(NoticeReviewError::AmbiguousSubject)
    );

    let idx = NoticeIndex::new(&dupes, 16);
    assert!(idx.is_ok());
    if let Ok(index) = idx {
        assert_eq!(index.len(), 1);
        assert_eq!(index.ambiguous_count(), 1);
        assert!(index.contains_subject("api:v1"));
        // Ambiguity takes precedence even when `now` is out of range.
        assert_eq!(
            index.review("api:v1", -1),
            Err(NoticeReviewError::AmbiguousSubject)
        );
    }
}

#[test]
fn index_budget_enforces_caller_cap_and_counts_duplicates() {
    let dupes = [SAMPLE, SAMPLE, SAMPLE];
    assert_eq!(NoticeIndex::new(&dupes, 2).err(), Some(NoticeIndexTooLarge));
    assert!(NoticeIndex::new(&dupes, 3).is_ok());
}

#[test]
fn unrelated_invalid_records_do_not_poison_valid_subject_review() {
    let invalid_other = VersionNotice {
        subject: "api:broken",
        deprecates_at: -5,
        sunsets_at: Some(-10),
    };
    let records = [invalid_other, SAMPLE];

    // Reviewing `api:v1` succeeds even though `api:broken` is invalid.
    let res = review_exact(&records, "api:v1", DEP);
    assert!(res.is_ok());
    if let Ok(Some(review)) = res {
        assert_eq!(review.phase, NoticePhase::Deprecated);
        assert_eq!(review.headers.deprecation, format!("@{DEP}"));
        assert!(review.headers.sunset.is_some());
    }

    // Reviewing `api:broken` directly still rejects with DateOutOfRange.
    assert_eq!(
        review_exact(&records, "api:broken", DEP),
        Err(NoticeReviewError::InvalidSchedule(
            NoticeError::DateOutOfRange
        ))
    );

    // Out-of-range `now` returns Ok(None) when the subject is absent.
    assert_eq!(review_exact(&records, "api:missing", -1), Ok(None));
}

#[test]
fn wire_headers_format_rfc9745_and_rfc8594_deterministically() {
    let without_sunset = VersionNotice {
        subject: "api:no-sunset",
        deprecates_at: 0,
        sunsets_at: None,
    };
    let headers = without_sunset.project_http("api:no-sunset");
    assert!(headers.is_ok());
    if let Ok(Some(h)) = headers {
        assert_eq!(h.deprecation, "@0");
        assert_eq!(h.sunset, None);
    }

    let with_sunset = VersionNotice {
        subject: "api:with-sunset",
        deprecates_at: 0,
        sunsets_at: Some(0),
    };
    let headers_2 = with_sunset.project_http("api:with-sunset");
    assert!(headers_2.is_ok());
    if let Ok(Some(h)) = headers_2 {
        assert_eq!(h.deprecation, "@0");
        assert_eq!(h.sunset.as_deref(), Some("Thu, 01 Jan 1970 00:00:00 GMT"));
    }
}
