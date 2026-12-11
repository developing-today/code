//! Pure schedule queries over a bounded synthetic GTFS subset.
//!
//! Times are service-day seconds interpreted from local noon minus twelve
//! hours, as GTFS specifies. This keeps departures stable across daylight
//! saving transitions without reading the host's timezone database at
//! runtime; the IANA zone is supplied with the schedule.

use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use thiserror::Error;

/// A weekly service pattern from `calendar.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceCalendar {
    /// GTFS service identifier.
    pub service_id: String,
    /// First date on which this pattern applies, inclusive.
    pub start_date: NaiveDate,
    /// Last date on which this pattern applies, inclusive.
    pub end_date: NaiveDate,
    /// Monday through Sunday activity flags.
    pub weekdays: [bool; 7],
}

/// A date-specific service override from `calendar_dates.txt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionType {
    /// GTFS exception type 1: add service.
    Added,
    /// GTFS exception type 2: remove service.
    Removed,
}

/// One date-specific service override.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDate {
    /// Service identifier affected by the exception.
    pub service_id: String,
    /// Date of the exception.
    pub date: NaiveDate,
    /// Whether service is added or removed.
    pub exception: ExceptionType,
}

/// A trip's route and service association.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trip {
    /// GTFS trip identifier.
    pub trip_id: String,
    /// GTFS route identifier.
    pub route_id: String,
    /// GTFS service identifier.
    pub service_id: String,
    /// Optional rider-facing destination.
    pub headsign: Option<String>,
}

/// A single departure at a stop from `stop_times.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopTime {
    /// GTFS trip identifier.
    pub trip_id: String,
    /// GTFS stop identifier.
    pub stop_id: String,
    /// GTFS departure time in `HH:MM:SS`, allowing hours greater than 23.
    pub departure_time: String,
    /// Ordering within the trip; retained for stable duplicate-time ordering.
    pub stop_sequence: u32,
}

/// A scheduled departure returned for a stop and service date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Departure {
    /// GTFS trip identifier.
    pub trip_id: String,
    /// GTFS route identifier.
    pub route_id: String,
    /// Optional rider-facing destination.
    pub headsign: Option<String>,
    /// GTFS stop identifier.
    pub stop_id: String,
    /// Service date used to activate the trip.
    pub service_date: NaiveDate,
    /// Original GTFS wall-clock spelling, including extended hours.
    pub scheduled_time: String,
    /// UTC instant calculated from the agency timezone and GTFS service day.
    pub departure_utc: DateTime<Utc>,
}

/// Schedule data for the pure query core.
#[derive(Clone, Debug)]
pub struct Schedule {
    /// Agency timezone used by all stop times in this schedule.
    pub agency_timezone: Tz,
    /// Weekly service calendars.
    pub calendars: Vec<ServiceCalendar>,
    /// Calendar date exceptions.
    pub calendar_dates: Vec<CalendarDate>,
    /// Trips.
    pub trips: Vec<Trip>,
    /// Stop departures.
    pub stop_times: Vec<StopTime>,
}

/// Invalid or internally inconsistent schedule data.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ScheduleError {
    /// A departure time did not follow the supported GTFS time form.
    #[error("invalid GTFS departure time: {0}")]
    InvalidDepartureTime(String),
    /// A stop time referred to no trip in the schedule.
    #[error("stop time refers to missing trip {0}")]
    MissingTrip(String),
    /// A trip referred to no calendar or date exception service.
    #[error("trip {trip_id} refers to missing service {service_id}")]
    MissingService { trip_id: String, service_id: String },
    /// The timezone could not resolve local noon for the service date.
    #[error("cannot resolve local noon for {date} in timezone {timezone}")]
    InvalidServiceNoon { date: NaiveDate, timezone: String },
}

impl Schedule {
    /// Return up to `limit` scheduled departures for a stop and local service
    /// date. Results are ordered by their absolute departure instant, then by
    /// trip and stop sequence. This core estimates no live vehicle times.
    pub fn next_departures(
        &self,
        stop_id: &str,
        service_date: NaiveDate,
        limit: usize,
    ) -> Result<Vec<Departure>, ScheduleError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let mut departures = Vec::new();
        for stop_time in self.stop_times.iter().filter(|row| row.stop_id == stop_id) {
            let trip = self
                .trips
                .iter()
                .find(|trip| trip.trip_id == stop_time.trip_id)
                .ok_or_else(|| ScheduleError::MissingTrip(stop_time.trip_id.clone()))?;
            let calendar = self
                .calendars
                .iter()
                .find(|calendar| calendar.service_id == trip.service_id);
            let exception = self
                .calendar_dates
                .iter()
                .rev()
                .find(|row| row.service_id == trip.service_id && row.date == service_date);
            if calendar.is_none() && exception.is_none() {
                return Err(ScheduleError::MissingService {
                    trip_id: trip.trip_id.clone(),
                    service_id: trip.service_id.clone(),
                });
            }
            let active = exception.map_or_else(
                || {
                    calendar.is_some_and(|calendar| {
                        service_date >= calendar.start_date
                            && service_date <= calendar.end_date
                            && calendar.weekdays
                                [service_date.weekday().num_days_from_monday() as usize]
                    })
                },
                |row| row.exception == ExceptionType::Added,
            );
            if !active {
                continue;
            }

            let seconds = parse_gtfs_time(&stop_time.departure_time)?;
            let noon = service_date.and_hms_opt(12, 0, 0).ok_or_else(|| {
                ScheduleError::InvalidServiceNoon {
                    date: service_date,
                    timezone: self.agency_timezone.to_string(),
                }
            })?;
            let noon_utc = match self.agency_timezone.from_local_datetime(&noon) {
                LocalResult::Single(value) => value.with_timezone(&Utc),
                LocalResult::Ambiguous(_, _) | LocalResult::None => {
                    return Err(ScheduleError::InvalidServiceNoon {
                        date: service_date,
                        timezone: self.agency_timezone.to_string(),
                    });
                }
            };
            // GTFS measures stop_times from local noon minus twelve hours,
            // which is deliberately not always local midnight on DST days.
            let departure_utc = noon_utc - Duration::hours(12) + Duration::seconds(seconds);
            departures.push((
                departure_utc,
                stop_time.stop_sequence,
                trip.trip_id.as_str(),
                Departure {
                    trip_id: trip.trip_id.clone(),
                    route_id: trip.route_id.clone(),
                    headsign: trip.headsign.clone(),
                    stop_id: stop_time.stop_id.clone(),
                    service_date,
                    scheduled_time: stop_time.departure_time.clone(),
                    departure_utc,
                },
            ));
        }

        departures.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(right.2))
        });
        Ok(departures
            .into_iter()
            .take(limit)
            .map(|(_, _, _, departure)| departure)
            .collect())
    }
}

fn parse_gtfs_time(value: &str) -> Result<i64, ScheduleError> {
    let parts: Vec<_> = value.split(':').collect();
    let parsed = match parts.as_slice() {
        [hours, minutes, seconds] => hours
            .parse::<u32>()
            .ok()
            .zip(minutes.parse::<u32>().ok())
            .zip(seconds.parse::<u32>().ok())
            .filter(|((hours, minutes), seconds)| *hours <= 999 && *minutes < 60 && *seconds < 60)
            .map(|((hours, minutes), seconds)| {
                i64::from(hours) * 3600 + i64::from(minutes) * 60 + i64::from(seconds)
            }),
        _ => None,
    };
    parsed.ok_or_else(|| ScheduleError::InvalidDepartureTime(value.to_owned()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use chrono::NaiveDate;
    use chrono_tz::America::Los_Angeles;

    use super::{CalendarDate, ExceptionType, Schedule, ServiceCalendar, StopTime, Trip};

    // Oracle: exact rows from the named synthetic fixture, not an output
    // copied from the implementation. July 4 removes weekday service and
    // adds four holiday trips; only the earliest three may be returned.
    fn synthetic_gtfs_feed_with_holiday_and_dst() -> Schedule {
        Schedule {
            agency_timezone: Los_Angeles,
            calendars: vec![
                ServiceCalendar {
                    service_id: "weekday".into(),
                    start_date: date("2024-07-01"),
                    end_date: date("2024-07-31"),
                    weekdays: [true, true, true, true, true, false, false],
                },
                ServiceCalendar {
                    service_id: "holiday".into(),
                    start_date: date("2024-07-01"),
                    end_date: date("2024-07-31"),
                    weekdays: [false; 7],
                },
                ServiceCalendar {
                    service_id: "dst".into(),
                    start_date: date("2026-03-01"),
                    end_date: date("2026-03-31"),
                    weekdays: [false, false, false, false, false, false, true],
                },
            ],
            calendar_dates: vec![
                CalendarDate {
                    service_id: "weekday".into(),
                    date: date("2024-07-04"),
                    exception: ExceptionType::Removed,
                },
                CalendarDate {
                    service_id: "holiday".into(),
                    date: date("2024-07-04"),
                    exception: ExceptionType::Added,
                },
            ],
            trips: vec![
                trip("regular-1", "weekday"),
                trip("holiday-1", "holiday"),
                trip("holiday-2", "holiday"),
                trip("holiday-3", "holiday"),
                trip("holiday-4", "holiday"),
                trip("dst-before", "dst"),
                trip("dst-after", "dst"),
            ],
            stop_times: vec![
                stop_time("regular-1", "stop-a", "08:00:00", 1),
                stop_time("holiday-1", "stop-a", "25:10:00", 1),
                stop_time("holiday-2", "stop-a", "25:20:00", 1),
                stop_time("holiday-3", "stop-a", "25:30:00", 1),
                stop_time("holiday-4", "stop-a", "25:40:00", 1),
                stop_time("dst-before", "stop-dst", "01:50:00", 1),
                stop_time("dst-after", "stop-dst", "02:10:00", 2),
            ],
        }
    }

    #[test]
    fn synthetic_fixture_returns_three_holiday_departures_at_25_hours() {
        let result = synthetic_gtfs_feed_with_holiday_and_dst()
            .next_departures("stop-a", date("2024-07-04"), 3)
            .expect("fixture schedule is valid");
        let oracle: Vec<(&str, &str)> = vec![
            ("holiday-1", "25:10:00"),
            ("holiday-2", "25:20:00"),
            ("holiday-3", "25:30:00"),
        ];
        assert_eq!(
            result
                .iter()
                .map(|row| (row.trip_id.as_str(), row.scheduled_time.as_str()))
                .collect::<Vec<_>>(),
            oracle
        );
    }

    #[test]
    fn spring_forward_uses_gtfs_noon_minus_twelve_hour_service_day() {
        let result = synthetic_gtfs_feed_with_holiday_and_dst()
            .next_departures("stop-dst", date("2026-03-08"), 3)
            .expect("fixture schedule is valid");
        let oracle: Vec<(&str, &str, &str)> = vec![
            ("dst-before", "01:50:00", "2026-03-08T08:50:00Z"),
            ("dst-after", "02:10:00", "2026-03-08T09:10:00Z"),
        ];
        assert_eq!(result.len(), oracle.len());
        for (row, (trip, scheduled, utc)) in result.iter().zip(oracle) {
            assert_eq!(row.trip_id, trip);
            assert_eq!(row.scheduled_time, scheduled);
            assert_eq!(row.departure_utc.to_rfc3339(), utc.replace('Z', "+00:00"));
        }
    }

    #[test]
    fn query_is_bounded_and_empty_for_a_removed_regular_service() {
        let schedule = synthetic_gtfs_feed_with_holiday_and_dst();
        assert!(
            schedule
                .next_departures("stop-a", date("2024-07-04"), 0)
                .expect("valid date")
                .is_empty()
        );
        let regular = schedule
            .next_departures("stop-a", date("2024-07-03"), 10)
            .expect("valid date");
        assert_eq!(regular.len(), 1);
        assert_eq!(regular[0].trip_id, "regular-1");
    }

    proptest::proptest! {
        #[test]
        fn limit_bounds_and_results_are_always_chronological(limit in 0usize..8) {
            let result = synthetic_gtfs_feed_with_holiday_and_dst()
                .next_departures("stop-a", date("2024-07-04"), limit)
                .expect("fixture schedule is valid");
            let chronological = result
                .windows(2)
                .all(|rows| rows[0].departure_utc <= rows[1].departure_utc);
            proptest::prop_assert!(result.len() <= limit);
            proptest::prop_assert!(chronological);
        }
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("valid fixture date")
    }

    fn trip(trip_id: &str, service_id: &str) -> Trip {
        Trip {
            trip_id: trip_id.into(),
            route_id: "route-a".into(),
            service_id: service_id.into(),
            headsign: Some("Synthetic destination".into()),
        }
    }

    fn stop_time(
        trip_id: &str,
        stop_id: &str,
        departure_time: &str,
        stop_sequence: u32,
    ) -> StopTime {
        StopTime {
            trip_id: trip_id.into(),
            stop_id: stop_id.into(),
            departure_time: departure_time.into(),
            stop_sequence,
        }
    }
}
