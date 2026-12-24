//! Pure projection of versioned deprecation notices. This layer selects
//! neither the publisher nor which resource behavior is available.

use std::fmt;

use chrono::{DateTime, Utc};

/// A dated notice for one exact versioned resource, chosen by the caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionNotice<'a> {
    /// Exact, canonical subject identity supplied by the application.
    pub subject: &'a str,
    /// Effective deprecation time as a UTC Unix second.
    pub deprecates_at: i64,
    /// Optional live-service sunset as a UTC Unix second.
    pub sunsets_at: Option<i64>,
}

/// RFC 9745 Deprecation and RFC 8594 Sunset header values, not a routing policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoticeHeaders {
    /// Structured Field Date, including the leading `@`.
    pub deprecation: String,
    /// IMF-fixdate in GMT, absent unless a sunset was announced.
    pub sunset: Option<String>,
}

/// The ID v1 notice does not describe a valid project schedule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoticeError {
    /// An instant is outside this project's supported years 1970–9999.
    DateOutOfRange,
    /// A live-service sunset cannot precede deprecation.
    SunsetBeforeDeprecation,
}

impl fmt::Display for NoticeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DateOutOfRange => {
                f.write_str("deprecation notice timestamp is outside supported years 1970-9999")
            }
            Self::SunsetBeforeDeprecation => {
                f.write_str("deprecation notice sunset cannot precede deprecation")
            }
        }
    }
}

impl std::error::Error for NoticeError {}

/// Informational phase of an announcement, not a resource availability decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoticePhase {
    /// The deprecation effective time has not arrived.
    Scheduled,
    /// Deprecation is effective, without a reached announced sunset.
    Deprecated,
    /// The announced sunset time was reached. This does not mean the
    /// resource is unavailable or that retained artifacts cannot replay.
    AnnouncedSunsetReached,
}

impl NoticePhase {
    /// Stable lowercase identifier for structured logs and cross-platform wire diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Deprecated => "deprecated",
            Self::AnnouncedSunsetReached => "announced_sunset_reached",
        }
    }
}

impl fmt::Display for NoticePhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One exact informational notice, with its phase and wire projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoticeReview {
    /// Phase at the requested observation time.
    pub phase: NoticePhase,
    /// Wire values from the same validated schedule.
    pub headers: NoticeHeaders,
}

/// Refusal from reviewing a caller-supplied collection of notices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoticeReviewError {
    /// Two or more records describe the exact subject.
    AmbiguousSubject,
    /// The unique matching record or observation time is invalid.
    InvalidSchedule(NoticeError),
}

impl fmt::Display for NoticeReviewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AmbiguousSubject => {
                f.write_str("multiple deprecation notices matched the exact subject")
            }
            Self::InvalidSchedule(err) => write!(f, "invalid deprecation notice schedule: {err}"),
        }
    }
}

impl std::error::Error for NoticeReviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::AmbiguousSubject => None,
            Self::InvalidSchedule(err) => Some(err),
        }
    }
}

/// Review exactly one matching notice from the supplied records.
///
/// The caller selects the publisher, revisions and canonical subject IDs.
/// This function never picks a winner among duplicates and says nothing
/// about current resource availability or replay.
///
/// # Errors
/// Refuses ambiguous exact matches or an invalid matching schedule/time.
/// Unrelated records are not interpreted.
pub fn review_exact(
    notices: &[VersionNotice<'_>],
    resource: &str,
    now: i64,
) -> Result<Option<NoticeReview>, NoticeReviewError> {
    let mut matches = notices.iter().filter(|record| record.subject == resource);
    let Some(notice) = matches.next().copied() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(NoticeReviewError::AmbiguousSubject);
    }
    review_selected(notice, now).map(Some)
}

fn review_selected(notice: VersionNotice<'_>, now: i64) -> Result<NoticeReview, NoticeReviewError> {
    let sunset = notice
        .checked_sunset()
        .map_err(NoticeReviewError::InvalidSchedule)?;
    let now = utc_second(now).map_err(NoticeReviewError::InvalidSchedule)?;
    Ok(NoticeReview {
        phase: notice.phase(now, sunset.as_ref()),
        headers: notice.headers(sunset),
    })
}

const MAX_INDEXED_NOTICES: usize = 4096;

/// The notice input exceeds the local index budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoticeIndexTooLarge;

impl fmt::Display for NoticeIndexTooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("deprecation notice input exceeds local index record budget")
    }
}

impl std::error::Error for NoticeIndexTooLarge {}

/// Caller-selected notices indexed once for repeated exact-subject review.
/// An entry with no value is explicitly ambiguous, not a missing notice.
pub struct NoticeIndex<'a> {
    subjects: std::collections::BTreeMap<&'a str, Option<VersionNotice<'a>>>,
}

impl<'a> NoticeIndex<'a> {
    /// Index up to the lower of the caller budget and the 4,096-record limit.
    /// Schedules are validated only if their unique exact subject is reviewed.
    ///
    /// # Errors
    /// Refuses an oversized input, including identical duplicates.
    pub fn new(
        notices: &[VersionNotice<'a>],
        max_records: usize,
    ) -> Result<Self, NoticeIndexTooLarge> {
        if notices.len() > max_records.min(MAX_INDEXED_NOTICES) {
            return Err(NoticeIndexTooLarge);
        }
        let mut subjects = std::collections::BTreeMap::new();
        for &notice in notices {
            subjects
                .entry(notice.subject)
                .and_modify(|entry| *entry = None)
                .or_insert(Some(notice));
        }
        Ok(Self { subjects })
    }

    /// Review an exact canonical subject without scanning unrelated schedules.
    /// Does not select publishers, infer routing or decide availability.
    ///
    /// # Errors
    /// Refuses duplicate subjects and invalid matching schedules or times.
    pub fn review(
        &self,
        resource: &str,
        now: i64,
    ) -> Result<Option<NoticeReview>, NoticeReviewError> {
        match self.subjects.get(resource) {
            None => Ok(None),
            Some(None) => Err(NoticeReviewError::AmbiguousSubject),
            Some(Some(notice)) => review_selected(*notice, now).map(Some),
        }
    }

    /// Number of distinct subjects tracked by this index (including ambiguous subjects).
    #[must_use]
    pub fn len(&self) -> usize {
        self.subjects.len()
    }

    /// Whether the index tracks zero subjects.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.subjects.is_empty()
    }

    /// Whether `resource` appears in the index (uniquely or ambiguously).
    #[must_use]
    pub fn contains_subject(&self, resource: &str) -> bool {
        self.subjects.contains_key(resource)
    }

    /// Number of indexed subjects that were marked ambiguous due to duplicate records.
    #[must_use]
    pub fn ambiguous_count(&self) -> usize {
        self.subjects
            .values()
            .filter(|entry| entry.is_none())
            .count()
    }

    /// Iterate over all indexed subject identifiers in canonical sorted order.
    pub fn subjects(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.subjects.keys().copied()
    }
}

impl VersionNotice<'_> {
    /// Project the notice only onto its exact subject.
    ///
    /// The caller must verify who may issue a notice, select its current
    /// revision, and supply canonical subject identities. Neither a match
    /// nor a time in the past disables a resource, redirects, or grants access.
    ///
    /// # Errors
    /// A matching notice is rejected if either time is outside the supported
    /// range or the sunset precedes deprecation.
    pub fn project_http(self, resource: &str) -> Result<Option<NoticeHeaders>, NoticeError> {
        if self.subject != resource {
            return Ok(None);
        }
        Ok(Some(self.headers(self.checked_sunset()?)))
    }

    /// Report an exact subject's notice phase at a caller-supplied UTC second.
    /// Matching and phase do not confer authority or change routing/replay.
    ///
    /// # Errors
    /// Returns an error for an invalid matching schedule or observation time.
    pub fn phase_at(self, resource: &str, now: i64) -> Result<Option<NoticePhase>, NoticeError> {
        if self.subject != resource {
            return Ok(None);
        }
        let sunset = self.checked_sunset()?;
        let now = utc_second(now)?;
        Ok(Some(self.phase(now, sunset.as_ref())))
    }

    fn headers(self, sunset: Option<DateTime<Utc>>) -> NoticeHeaders {
        NoticeHeaders {
            deprecation: format!("@{}", self.deprecates_at),
            sunset: sunset.map(|instant| instant.format("%a, %d %b %Y %H:%M:%S GMT").to_string()),
        }
    }

    fn phase(self, now: DateTime<Utc>, sunset: Option<&DateTime<Utc>>) -> NoticePhase {
        if now.timestamp() < self.deprecates_at {
            NoticePhase::Scheduled
        } else if sunset.is_some_and(|second| &now >= second) {
            NoticePhase::AnnouncedSunsetReached
        } else {
            NoticePhase::Deprecated
        }
    }

    fn checked_sunset(self) -> Result<Option<DateTime<Utc>>, NoticeError> {
        utc_second(self.deprecates_at)?;
        self.sunsets_at
            .map(|second| {
                let instant = utc_second(second)?;
                if second < self.deprecates_at {
                    return Err(NoticeError::SunsetBeforeDeprecation);
                }
                Ok(instant)
            })
            .transpose()
    }
}

fn utc_second(second: i64) -> Result<DateTime<Utc>, NoticeError> {
    if !(0..=253_402_300_799).contains(&second) {
        return Err(NoticeError::DateOutOfRange);
    }
    DateTime::from_timestamp(second, 0).ok_or(NoticeError::DateOutOfRange)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: VersionNotice<'_> = VersionNotice {
        subject: "world-api:v1",
        deprecates_at: 1_798_761_600,
        sunsets_at: Some(1_803_859_200),
    };

    #[test]
    fn deprecation_and_sunset_use_distinct_exact_wire_formats() {
        assert_eq!(
            FIXTURE.project_http("world-api:v1"),
            Ok(Some(NoticeHeaders {
                deprecation: "@1798761600".to_owned(),
                sunset: Some("Mon, 01 Mar 2027 00:00:00 GMT".to_owned()),
            }))
        );
        assert_eq!(FIXTURE.project_http("world-api:v2"), Ok(None));
        assert_eq!(FIXTURE.project_http("world-api:v1/neighbor"), Ok(None));
    }

    #[test]
    fn a_deprecation_notice_need_not_announce_shutdown() {
        let notice = VersionNotice {
            sunsets_at: None,
            ..FIXTURE
        };
        assert_eq!(
            notice.project_http(FIXTURE.subject),
            Ok(Some(NoticeHeaders {
                deprecation: "@1798761600".to_owned(),
                sunset: None,
            }))
        );
    }

    #[test]
    fn informational_phase_changes_at_exact_boundaries_without_implying_shutdown() {
        let sunset = 1_803_859_200;
        for (second, phase) in [
            (FIXTURE.deprecates_at - 1, NoticePhase::Scheduled),
            (FIXTURE.deprecates_at, NoticePhase::Deprecated),
            (sunset - 1, NoticePhase::Deprecated),
            (sunset, NoticePhase::AnnouncedSunsetReached),
        ] {
            assert_eq!(FIXTURE.phase_at(FIXTURE.subject, second), Ok(Some(phase)));
        }
        let no_sunset = VersionNotice {
            sunsets_at: None,
            ..FIXTURE
        };
        assert_eq!(
            no_sunset.phase_at(FIXTURE.subject, sunset),
            Ok(Some(NoticePhase::Deprecated))
        );
        assert_eq!(FIXTURE.phase_at("world-api:v2", sunset), Ok(None));
        assert_eq!(
            FIXTURE.phase_at(FIXTURE.subject, -1),
            Err(NoticeError::DateOutOfRange)
        );

        let invalid = VersionNotice {
            sunsets_at: Some(FIXTURE.deprecates_at - 1),
            ..FIXTURE
        };
        assert_eq!(
            invalid.phase_at(FIXTURE.subject, 0),
            Err(NoticeError::SunsetBeforeDeprecation)
        );
    }

    #[test]
    fn incoherent_dates_do_not_emit_partial_headers() {
        for (deprecated, sunset, error) in [
            (-1, None, NoticeError::DateOutOfRange),
            (0, Some(253_402_300_800), NoticeError::DateOutOfRange),
            (
                FIXTURE.deprecates_at,
                Some(FIXTURE.deprecates_at - 1),
                NoticeError::SunsetBeforeDeprecation,
            ),
        ] {
            let notice = VersionNotice {
                subject: FIXTURE.subject,
                deprecates_at: deprecated,
                sunsets_at: sunset,
            };
            assert_eq!(notice.project_http(FIXTURE.subject), Err(error));
        }
    }

    #[test]
    fn review_uses_one_exact_subject_and_never_interprets_neighbors() {
        let neighbor = VersionNotice {
            subject: "world-api:v1/neighbor",
            deprecates_at: -1,
            sunsets_at: None,
        };
        assert_eq!(
            review_exact(&[neighbor, FIXTURE], FIXTURE.subject, FIXTURE.deprecates_at),
            Ok(Some(NoticeReview {
                phase: NoticePhase::Deprecated,
                headers: NoticeHeaders {
                    deprecation: "@1798761600".to_owned(),
                    sunset: Some("Mon, 01 Mar 2027 00:00:00 GMT".to_owned()),
                },
            }))
        );
        assert_eq!(
            review_exact(&[neighbor, FIXTURE], "world-api:v2", -1),
            Ok(None)
        );
    }

    #[test]
    fn review_refuses_duplicate_subjects_in_either_order() {
        let revised = VersionNotice {
            sunsets_at: None,
            ..FIXTURE
        };
        for notices in [[FIXTURE, revised], [revised, FIXTURE], [FIXTURE, FIXTURE]] {
            assert_eq!(
                review_exact(&notices, FIXTURE.subject, FIXTURE.deprecates_at),
                Err(NoticeReviewError::AmbiguousSubject)
            );
        }
    }

    #[test]
    fn review_refuses_invalid_schedule_or_observation_without_partial_values() {
        let broken = VersionNotice {
            sunsets_at: Some(0),
            ..FIXTURE
        };
        assert_eq!(
            review_exact(&[broken], FIXTURE.subject, 0),
            Err(NoticeReviewError::InvalidSchedule(
                NoticeError::SunsetBeforeDeprecation
            ))
        );
        assert_eq!(
            review_exact(&[FIXTURE], FIXTURE.subject, -1),
            Err(NoticeReviewError::InvalidSchedule(
                NoticeError::DateOutOfRange
            ))
        );
    }

    #[test]
    fn notice_index_matches_single_review_and_isolates_duplicates()
    -> Result<(), NoticeIndexTooLarge> {
        let sibling = VersionNotice {
            subject: "world-api:v1/neighbor",
            ..FIXTURE
        };
        let bad = VersionNotice {
            subject: "world-api:v2",
            deprecates_at: -1,
            sunsets_at: None,
        };
        let records = [sibling, FIXTURE, sibling, bad, sibling];
        let index = NoticeIndex::new(&records, 5)?;
        for name in [FIXTURE.subject, sibling.subject, bad.subject, "absent"] {
            assert_eq!(
                index.review(name, FIXTURE.deprecates_at),
                review_exact(&records, name, FIXTURE.deprecates_at)
            );
        }
        assert_eq!(
            index.review(sibling.subject, -1),
            Err(NoticeReviewError::AmbiguousSubject)
        );
        assert_eq!(index.review("absent", -1), Ok(None));
        Ok(())
    }

    #[test]
    fn notice_index_bounds_records_before_collapsing_duplicates() -> Result<(), NoticeIndexTooLarge>
    {
        assert!(matches!(
            NoticeIndex::new(&[FIXTURE, FIXTURE], 1),
            Err(NoticeIndexTooLarge)
        ));
        assert!(matches!(
            NoticeIndex::new(&vec![FIXTURE; MAX_INDEXED_NOTICES + 1], usize::MAX),
            Err(NoticeIndexTooLarge)
        ));
        let accepted = NoticeIndex::new(&vec![FIXTURE; MAX_INDEXED_NOTICES], usize::MAX)?;
        assert_eq!(
            accepted.review(FIXTURE.subject, 0),
            Err(NoticeReviewError::AmbiguousSubject)
        );
        Ok(())
    }

    #[test]
    fn phase_and_error_display_and_error_source_are_stable() {
        use std::error::Error as _;

        assert_eq!(NoticePhase::Scheduled.as_str(), "scheduled");
        assert_eq!(NoticePhase::Deprecated.as_str(), "deprecated");
        assert_eq!(
            NoticePhase::AnnouncedSunsetReached.as_str(),
            "announced_sunset_reached"
        );
        assert_eq!(NoticePhase::Deprecated.to_string(), "deprecated");

        let inner = NoticeError::SunsetBeforeDeprecation;
        assert!(!inner.to_string().is_empty());
        assert!(!NoticeError::DateOutOfRange.to_string().is_empty());

        let wrapped = NoticeReviewError::InvalidSchedule(inner);
        assert!(wrapped.to_string().contains(&inner.to_string()));
        assert!(wrapped.source().is_some());
        assert!(NoticeReviewError::AmbiguousSubject.source().is_none());
        assert!(!NoticeReviewError::AmbiguousSubject.to_string().is_empty());
        assert!(!NoticeIndexTooLarge.to_string().is_empty());
    }

    #[test]
    fn notice_index_introspection_reports_counts_and_sorted_subjects()
    -> Result<(), NoticeIndexTooLarge> {
        let empty = NoticeIndex::new(&[], 8)?;
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert_eq!(empty.ambiguous_count(), 0);
        assert!(!empty.contains_subject(FIXTURE.subject));

        let dup = VersionNotice {
            subject: "alpha:v1",
            ..FIXTURE
        };
        let records = [FIXTURE, dup, dup];
        let index = NoticeIndex::new(&records, 8)?;
        assert!(!index.is_empty());
        assert_eq!(index.len(), 2);
        assert_eq!(index.ambiguous_count(), 1);
        assert!(index.contains_subject("alpha:v1"));
        assert!(index.contains_subject(FIXTURE.subject));
        assert!(!index.contains_subject("missing:v1"));
        let collected: Vec<&str> = index.subjects().collect();
        assert_eq!(collected, vec!["alpha:v1", FIXTURE.subject]);
        Ok(())
    }
}
