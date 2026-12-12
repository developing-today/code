//! Pure projection of versioned deprecation notices. This layer selects
//! neither the publisher nor which resource behavior is available.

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
        let sunset = self.checked_sunset()?.map(|instant| {
            instant.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
        });
        Ok(Some(NoticeHeaders {
            deprecation: format!("@{}", self.deprecates_at),
            sunset,
        }))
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
        if now.timestamp() < self.deprecates_at {
            Ok(Some(NoticePhase::Scheduled))
        } else if sunset.is_some_and(|second| now >= second) {
            Ok(Some(NoticePhase::AnnouncedSunsetReached))
        } else {
            Ok(Some(NoticePhase::Deprecated))
        }
    }

    fn checked_sunset(self) -> Result<Option<DateTime<Utc>>, NoticeError> {
        utc_second(self.deprecates_at)?;
        self.sunsets_at.map(|second| {
            let instant = utc_second(second)?;
            if second < self.deprecates_at {
                return Err(NoticeError::SunsetBeforeDeprecation);
            }
            Ok(instant)
        }).transpose()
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
        let no_sunset = VersionNotice { sunsets_at: None, ..FIXTURE };
        assert_eq!(no_sunset.phase_at(FIXTURE.subject, sunset), Ok(Some(NoticePhase::Deprecated)));
        assert_eq!(FIXTURE.phase_at("world-api:v2", sunset), Ok(None));
        assert_eq!(FIXTURE.phase_at(FIXTURE.subject, -1), Err(NoticeError::DateOutOfRange));

        let invalid = VersionNotice { sunsets_at: Some(FIXTURE.deprecates_at - 1), ..FIXTURE };
        assert_eq!(invalid.phase_at(FIXTURE.subject, 0), Err(NoticeError::SunsetBeforeDeprecation));
    }

    #[test]
    fn incoherent_dates_do_not_emit_partial_headers() {
        for (deprecated, sunset, error) in [
            (-1, None, NoticeError::DateOutOfRange),
            (0, Some(253_402_300_800), NoticeError::DateOutOfRange),
            (FIXTURE.deprecates_at, Some(FIXTURE.deprecates_at - 1), NoticeError::SunsetBeforeDeprecation),
        ] {
            let notice = VersionNotice {
                subject: FIXTURE.subject,
                deprecates_at: deprecated,
                sunsets_at: sunset,
            };
            assert_eq!(notice.project_http(FIXTURE.subject), Err(error));
        }
    }
}
