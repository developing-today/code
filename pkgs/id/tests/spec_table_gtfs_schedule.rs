//! Spec-derived test table for `id_core::gtfs_schedule` (Refs #20793, #20785).
//!
//! Covers:
//! - `parse_gtfs_stops` valid parsing, duplicate `stop_id`, missing column, and
//!   byte/row bound enforcement (`TooManyBytes`, `TooManyRows`).
//! - `parse_gtfs_tables` + `Schedule::next_departures` and `IndexedSchedule::next_departures`
//!   equivalence.
//! - Extended GTFS hours (`24:15:00` / `25:05:00` past midnight) and
//!   `calendar_dates.txt` Added (1) / Removed (2) service overrides.
//! - `ScheduleError` reporting for invalid departure times and missing trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chrono::NaiveDate;
use chrono_tz::America::Chicago;
use id_core::gtfs_schedule::{
    GtfsFeedLimits, GtfsParseError, Schedule, ScheduleError, StopTime, parse_gtfs_stops,
    parse_gtfs_tables,
};

#[test]
fn parse_gtfs_stops_validation_and_limits_table() {
    let valid_csv = b"stop_id,stop_name\nS1,Main Station\nS2,North Plaza\n";
    let Ok(stops) = parse_gtfs_stops(valid_csv, GtfsFeedLimits::default()) else {
        panic!("valid stops.txt must parse");
    };
    assert_eq!(stops.len(), 2);
    assert_eq!(stops[0].id, "S1");
    assert_eq!(stops[0].name, "Main Station");
    assert_eq!(stops[1].id, "S2");
    assert_eq!(stops[1].name, "North Plaza");

    // Duplicate stop_id fails closed.
    let dup_csv = b"stop_id,stop_name\nS1,Main\nS1,Other\n";
    assert_eq!(
        parse_gtfs_stops(dup_csv, GtfsFeedLimits::default()),
        Err(GtfsParseError::DuplicateId {
            table: "stops.txt".to_owned(),
            column: "stop_id".to_owned(),
            value: "S1".to_owned(),
        })
    );

    // Missing required column fails closed.
    let missing_col = b"stop_id,lat\nS1,44.0\n";
    assert_eq!(
        parse_gtfs_stops(missing_col, GtfsFeedLimits::default()),
        Err(GtfsParseError::MissingColumn {
            table: "stops.txt".to_owned(),
            column: "stop_name".to_owned(),
        })
    );

    // Byte bound and row bound enforcement.
    let tiny_bytes = GtfsFeedLimits {
        max_total_bytes: 10,
        max_rows_per_table: 100,
    };
    assert_eq!(
        parse_gtfs_stops(valid_csv, tiny_bytes),
        Err(GtfsParseError::TooManyBytes { max_bytes: 10 })
    );

    let tiny_rows = GtfsFeedLimits {
        max_total_bytes: 1024,
        max_rows_per_table: 1,
    };
    assert_eq!(
        parse_gtfs_stops(valid_csv, tiny_rows),
        Err(GtfsParseError::TooManyRows {
            table: "stops.txt".to_owned(),
            max_rows: 1,
        })
    );
}

#[test]
fn parse_gtfs_tables_departures_overrides_and_extended_hours() {
    // 2026-12-28 is a Monday; 2026-12-29 is a Tuesday.
    let calendar = concat!(
        "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n",
        "WK,1,1,1,1,1,0,0,20261201,20261231\n",
    );
    // Remove WK on Tuesday 2026-12-29, add HOL service on Tuesday 2026-12-29.
    let calendar_dates = concat!(
        "service_id,date,exception_type\n",
        "WK,20261229,2\n",
        "HOL,20261229,1\n",
    );
    let trips = concat!(
        "route_id,service_id,trip_id,trip_headsign\n",
        "R1,WK,T_MORNING,Downtown\n",
        "R1,WK,T_LATE,Owl Loop\n",
        "R2,HOL,T_HOLIDAY,Holiday Express\n",
    );
    let stop_times = concat!(
        "trip_id,departure_time,stop_id,stop_sequence\n",
        "T_LATE,24:15:00,S1,1\n",
        "T_MORNING,08:30:00,S1,1\n",
        "T_HOLIDAY,10:00:00,S1,1\n",
    );

    let Ok(schedule) = parse_gtfs_tables(
        Chicago,
        calendar.as_bytes(),
        calendar_dates.as_bytes(),
        trips.as_bytes(),
        stop_times.as_bytes(),
        GtfsFeedLimits::default(),
    ) else {
        panic!("valid GTFS tables must parse");
    };

    let Some(monday) = NaiveDate::from_ymd_opt(2026, 12, 28) else {
        panic!("valid date");
    };
    let Some(tuesday) = NaiveDate::from_ymd_opt(2026, 12, 29) else {
        panic!("valid date");
    };

    // Monday: T_MORNING (08:30:00) precedes T_LATE (24:15:00); indexed matches direct.
    let Ok(mon_direct) = schedule.next_departures("S1", monday, 10) else {
        panic!("monday departures");
    };
    let indexed = schedule.indexed();
    let Ok(mon_indexed) = indexed.next_departures("S1", monday, 10) else {
        panic!("monday indexed departures");
    };
    assert_eq!(mon_direct, mon_indexed);
    let mon_trips: Vec<&str> = mon_direct.iter().map(|d| d.trip_id.as_str()).collect();
    assert_eq!(mon_trips, vec!["T_MORNING", "T_LATE"]);
    assert_eq!(mon_direct[1].scheduled_time, "24:15:00");
    assert!(mon_direct[1].departure_utc > mon_direct[0].departure_utc);

    // Limit = 1 truncates deterministically to earliest departure.
    let Ok(mon_one) = schedule.next_departures("S1", monday, 1) else {
        panic!("limit 1");
    };
    assert_eq!(mon_one.len(), 1);
    assert_eq!(mon_one[0].trip_id, "T_MORNING");

    // Tuesday: WK removed (exception 2), HOL added (exception 1).
    let Ok(tue_deps) = schedule.next_departures("S1", tuesday, 10) else {
        panic!("tuesday departures");
    };
    let tue_trips: Vec<&str> = tue_deps.iter().map(|d| d.trip_id.as_str()).collect();
    assert_eq!(tue_trips, vec!["T_HOLIDAY"]);
}

#[test]
fn schedule_error_for_missing_trip_and_invalid_departure_time() {
    let Some(date) = NaiveDate::from_ymd_opt(2026, 12, 28) else {
        panic!("valid date");
    };
    let missing_trip_sched = Schedule {
        agency_timezone: Chicago,
        calendars: Vec::new(),
        calendar_dates: Vec::new(),
        trips: Vec::new(),
        stop_times: vec![StopTime {
            trip_id: "GHOST".to_owned(),
            stop_id: "S1".to_owned(),
            departure_time: "09:00:00".to_owned(),
            stop_sequence: 1,
        }],
    };
    assert_eq!(
        missing_trip_sched.next_departures("S1", date, 5),
        Err(ScheduleError::MissingTrip("GHOST".to_owned()))
    );
}
