//! Contract and regression tests for `id_core::gtfs_schedule` (Refs #30150).

use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::America::New_York;
use id_core::gtfs_schedule::{
    CalendarDate, ExceptionType, GtfsFeedLimits, GtfsParseError, GtfsStop, Schedule, ScheduleError,
    ServiceCalendar, StopTime, Trip, parse_gtfs_stops, parse_gtfs_tables,
};

fn ymd(year: i32, month: u32, day: u32) -> Result<NaiveDate, String> {
    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| format!("invalid test date {year}-{month:02}-{day:02}"))
}

fn utc_hms(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
) -> Result<chrono::DateTime<Utc>, String> {
    Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
        .single()
        .ok_or_else(|| {
            format!("invalid UTC timestamp {year}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
        })
}

#[test]
fn gtfs_feed_limits_default_matches_contract() {
    let limits = GtfsFeedLimits::default();
    assert_eq!(limits.max_total_bytes, 8 * 1024 * 1024);
    assert_eq!(limits.max_rows_per_table, 100_000);
}

#[test]
fn parse_gtfs_stops_valid_quoted_crlf_and_extra_columns() -> Result<(), String> {
    let csv = b"stop_id,stop_code,stop_name\r\nS1,100,\"Central \"\"Main\"\" Station\"\r\nS2,,\"North, Pier\"\r\n";
    let stops = parse_gtfs_stops(csv, GtfsFeedLimits::default()).map_err(|e| e.to_string())?;
    assert_eq!(
        stops,
        vec![
            GtfsStop {
                id: String::from("S1"),
                name: String::from("Central \"Main\" Station"),
            },
            GtfsStop {
                id: String::from("S2"),
                name: String::from("North, Pier"),
            },
        ]
    );
    Ok(())
}

#[test]
fn parse_gtfs_stops_rejects_limits_controls_blanks_and_duplicates() {
    let tiny_bytes = GtfsFeedLimits {
        max_total_bytes: 10,
        max_rows_per_table: 10,
    };
    assert_eq!(
        parse_gtfs_stops(b"stop_id,stop_name\nS1,Central\n", tiny_bytes),
        Err(GtfsParseError::TooManyBytes { max_bytes: 10 })
    );

    let one_row = GtfsFeedLimits {
        max_total_bytes: 4096,
        max_rows_per_table: 1,
    };
    assert_eq!(
        parse_gtfs_stops(b"stop_id,stop_name\nS1,A\nS2,B\n", one_row),
        Err(GtfsParseError::TooManyRows {
            table: String::from("stops.txt"),
            max_rows: 1,
        })
    );

    assert_eq!(
        parse_gtfs_stops(b"stop_id\nS1\n", GtfsFeedLimits::default()),
        Err(GtfsParseError::MissingColumn {
            table: String::from("stops.txt"),
            column: String::from("stop_name"),
        })
    );

    assert_eq!(
        parse_gtfs_stops(b"stop_id,stop_name\nS1\n", GtfsFeedLimits::default()),
        Err(GtfsParseError::WrongColumnCount {
            table: String::from("stops.txt"),
            row: 2,
        })
    );

    assert_eq!(
        parse_gtfs_stops(
            b"stop_id,stop_name\n   ,Central\n",
            GtfsFeedLimits::default()
        ),
        Err(GtfsParseError::InvalidField {
            table: String::from("stops.txt"),
            row: 2,
            column: String::from("stop_id"),
            value: String::from("   "),
        })
    );

    assert_eq!(
        parse_gtfs_stops(
            b"stop_id,stop_name\nS1,Bad\x1bName\n",
            GtfsFeedLimits::default()
        ),
        Err(GtfsParseError::InvalidField {
            table: String::from("stops.txt"),
            row: 2,
            column: String::from("stop_name"),
            value: String::from("Bad\x1bName"),
        })
    );

    assert_eq!(
        parse_gtfs_stops(
            b"stop_id,stop_name\nS1,Alpha\nS1,Beta\n",
            GtfsFeedLimits::default()
        ),
        Err(GtfsParseError::DuplicateId {
            table: String::from("stops.txt"),
            column: String::from("stop_id"),
            value: String::from("S1"),
        })
    );
}

#[test]
fn parse_gtfs_tables_roundtrip_and_indexed_schedule_parity() -> Result<(), String> {
    let calendar = b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n\
        WKD,1,1,1,1,1,0,0,20260601,20260630\n\
        HOL,0,0,0,0,0,0,0,20260601,20260630\n";
    let calendar_dates = b"service_id,date,exception_type\n\
        WKD,20260619,2\n\
        HOL,20260619,1\n";
    let trips = b"route_id,service_id,trip_id,trip_headsign\n\
        R1,WKD,T1,Downtown\n\
        R2,HOL,T2,Night Owl\n\
        R2,HOL,T3,\n";
    let stop_times = b"trip_id,stop_id,departure_time,stop_sequence\n\
        T1,ST1,08:15:00,1\n\
        T2,ST1,25:30:00,2\n\
        T3,ST1,24:10:00,1\n";

    let schedule = parse_gtfs_tables(
        New_York,
        calendar,
        calendar_dates,
        trips,
        stop_times,
        GtfsFeedLimits::default(),
    )
    .map_err(|e| e.to_string())?;
    let indexed = schedule.indexed();

    // Regular Thursday 2026-06-18: only WKD active.
    let thursday = ymd(2026, 6, 18)?;
    let one_shot = schedule
        .next_departures("ST1", thursday, 5)
        .map_err(|e| e.to_string())?;
    let via_index = indexed
        .next_departures("ST1", thursday, 5)
        .map_err(|e| e.to_string())?;
    assert_eq!(one_shot, via_index);
    assert_eq!(one_shot.len(), 1);
    assert_eq!(one_shot[0].trip_id, "T1");
    assert_eq!(one_shot[0].route_id, "R1");
    assert_eq!(one_shot[0].headsign.as_deref(), Some("Downtown"));
    assert_eq!(one_shot[0].scheduled_time, "08:15:00");
    assert_eq!(one_shot[0].service_date, thursday);

    // Holiday Friday 2026-06-19: WKD removed, HOL added; T3 (24:10) precedes T2 (25:30).
    let holiday = ymd(2026, 6, 19)?;
    let hol_one_shot = schedule
        .next_departures("ST1", holiday, 5)
        .map_err(|e| e.to_string())?;
    let hol_indexed = indexed
        .next_departures("ST1", holiday, 5)
        .map_err(|e| e.to_string())?;
    assert_eq!(hol_one_shot, hol_indexed);
    assert_eq!(hol_one_shot.len(), 2);
    assert_eq!(hol_one_shot[0].trip_id, "T3");
    assert_eq!(hol_one_shot[0].headsign, None);
    assert_eq!(hol_one_shot[1].trip_id, "T2");
    assert_eq!(hol_one_shot[1].headsign.as_deref(), Some("Night Owl"));

    // Limit 0 and unknown stop return empty.
    assert!(
        indexed
            .next_departures("ST1", holiday, 0)
            .map_err(|e| e.to_string())?
            .is_empty()
    );
    assert!(
        indexed
            .next_departures("UNKNOWN", holiday, 5)
            .map_err(|e| e.to_string())?
            .is_empty()
    );
    Ok(())
}

#[test]
fn parse_gtfs_tables_rejects_malformed_csv_fields_and_duplicates() {
    let ok_cal = b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nS1,1,0,0,0,0,0,0,20260101,20261231\n";
    let ok_dates = b"service_id,date,exception_type\n";
    let ok_trips = b"route_id,service_id,trip_id\nR1,S1,T1\n";
    let ok_st = b"trip_id,stop_id,departure_time,stop_sequence\nT1,P1,09:00:00,1\n";

    // Bare carriage return -> InvalidCsv.
    let bad_cr = b"service_id,date,exception_type\rS1,20260101,1\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, bad_cr, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidCsv { ref table, .. }) if table == "calendar_dates.txt"
    ));

    // Unterminated quote -> InvalidCsv.
    let bad_quote = b"route_id,service_id,trip_id\n\"R1,S1,T1\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, ok_dates, bad_quote, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidCsv { ref table, .. }) if table == "trips.txt"
    ));

    // Duplicate header column -> InvalidCsv.
    let dup_hdr = b"service_id,service_id,date,exception_type\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, dup_hdr, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidCsv { ref table, row: 1, .. }) if table == "calendar_dates.txt"
    ));

    // Invalid UTF-8 -> InvalidCsv.
    let bad_utf8: &[u8] = b"service_id,date,exception_type\n\xff,20260101,1\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, bad_utf8, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidCsv { ref table, .. }) if table == "calendar_dates.txt"
    ));

    // start_date > end_date -> InvalidField.
    let reversed_cal = b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nS1,1,0,0,0,0,0,0,20261231,20260101\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, reversed_cal, ok_dates, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidField { ref table, ref column, .. }) if table == "calendar.txt" && column == "end_date"
    ));

    // Invalid exception_type "3" -> InvalidField.
    let bad_exc = b"service_id,date,exception_type\nS1,20260101,3\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, bad_exc, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidField { ref table, ref column, .. }) if table == "calendar_dates.txt" && column == "exception_type"
    ));

    // Duplicate (service_id, date) -> DuplicateId.
    let dup_exc = b"service_id,date,exception_type\nS1,20260101,1\nS1,20260101,2\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, dup_exc, ok_trips, ok_st, GtfsFeedLimits::default()),
        Err(GtfsParseError::DuplicateId { ref table, ref column, .. }) if table == "calendar_dates.txt" && column == "service_id/date"
    ));

    // Invalid departure_time "12:60:00" -> InvalidField.
    let bad_time = b"trip_id,stop_id,departure_time,stop_sequence\nT1,P1,12:60:00,1\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, ok_dates, ok_trips, bad_time, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidField { ref table, ref column, .. }) if table == "stop_times.txt" && column == "departure_time"
    ));

    // Invalid stop_sequence "abc" -> InvalidField.
    let bad_seq = b"trip_id,stop_id,departure_time,stop_sequence\nT1,P1,09:00:00,abc\n";
    assert!(matches!(
        parse_gtfs_tables(New_York, ok_cal, ok_dates, ok_trips, bad_seq, GtfsFeedLimits::default()),
        Err(GtfsParseError::InvalidField { ref table, ref column, .. }) if table == "stop_times.txt" && column == "stop_sequence"
    ));
}

#[test]
fn schedule_dst_noon_minus_twelve_hours_spring_and_fall() -> Result<(), String> {
    let schedule = Schedule {
        agency_timezone: New_York,
        calendars: vec![ServiceCalendar {
            service_id: String::from("SUN"),
            start_date: ymd(2026, 1, 1)?,
            end_date: ymd(2026, 12, 31)?,
            weekdays: [false, false, false, false, false, false, true],
        }],
        calendar_dates: Vec::new(),
        trips: vec![Trip {
            trip_id: String::from("T-DST"),
            route_id: String::from("R-DST"),
            service_id: String::from("SUN"),
            headsign: None,
        }],
        stop_times: vec![
            StopTime {
                trip_id: String::from("T-DST"),
                stop_id: String::from("S-DST"),
                departure_time: String::from("02:30:00"),
                stop_sequence: 1,
            },
            StopTime {
                trip_id: String::from("T-DST"),
                stop_id: String::from("S-DST"),
                departure_time: String::from("24:30:00"),
                stop_sequence: 2,
            },
        ],
    };

    // Spring forward 2026-03-08 (EDT -04:00 at noon -> noon is 16:00Z, epoch is 04:00Z).
    let spring = ymd(2026, 3, 8)?;
    let spring_deps = schedule
        .next_departures("S-DST", spring, 5)
        .map_err(|e| e.to_string())?;
    assert_eq!(spring_deps.len(), 2);
    assert_eq!(spring_deps[0].departure_utc, utc_hms(2026, 3, 8, 6, 30, 0)?);
    assert_eq!(spring_deps[1].departure_utc, utc_hms(2026, 3, 9, 4, 30, 0)?);

    // Fall back 2026-11-01 (EST -05:00 at noon -> noon is 17:00Z, epoch is 05:00Z).
    let fall = ymd(2026, 11, 1)?;
    let fall_deps = schedule
        .next_departures("S-DST", fall, 5)
        .map_err(|e| e.to_string())?;
    assert_eq!(fall_deps.len(), 2);
    assert_eq!(fall_deps[0].departure_utc, utc_hms(2026, 11, 1, 7, 30, 0)?);
    assert_eq!(fall_deps[1].departure_utc, utc_hms(2026, 11, 2, 5, 30, 0)?);
    Ok(())
}

#[test]
fn schedule_error_paths_missing_trip_service_and_late_bad_time() -> Result<(), String> {
    let day = ymd(2026, 6, 15)?;

    let missing_trip = Schedule {
        agency_timezone: New_York,
        calendars: Vec::new(),
        calendar_dates: Vec::new(),
        trips: Vec::new(),
        stop_times: vec![StopTime {
            trip_id: String::from("NO-SUCH-TRIP"),
            stop_id: String::from("S1"),
            departure_time: String::from("08:00:00"),
            stop_sequence: 1,
        }],
    };
    assert_eq!(
        missing_trip.next_departures("S1", day, 1),
        Err(ScheduleError::MissingTrip(String::from("NO-SUCH-TRIP")))
    );

    let missing_service = Schedule {
        agency_timezone: New_York,
        calendars: Vec::new(),
        calendar_dates: Vec::new(),
        trips: vec![Trip {
            trip_id: String::from("T1"),
            route_id: String::from("R1"),
            service_id: String::from("MISSING-SVC"),
            headsign: None,
        }],
        stop_times: vec![StopTime {
            trip_id: String::from("T1"),
            stop_id: String::from("S1"),
            departure_time: String::from("08:00:00"),
            stop_sequence: 1,
        }],
    };
    assert_eq!(
        missing_service.next_departures("S1", day, 1),
        Err(ScheduleError::MissingService {
            trip_id: String::from("T1"),
            service_id: String::from("MISSING-SVC"),
        })
    );

    // Even with limit = 1, a later invalid departure_time must still error.
    let bad_later_time = Schedule {
        agency_timezone: New_York,
        calendars: Vec::new(),
        calendar_dates: vec![CalendarDate {
            service_id: String::from("SVC1"),
            date: day,
            exception: ExceptionType::Added,
        }],
        trips: vec![Trip {
            trip_id: String::from("T1"),
            route_id: String::from("R1"),
            service_id: String::from("SVC1"),
            headsign: None,
        }],
        stop_times: vec![
            StopTime {
                trip_id: String::from("T1"),
                stop_id: String::from("S1"),
                departure_time: String::from("08:00:00"),
                stop_sequence: 1,
            },
            StopTime {
                trip_id: String::from("T1"),
                stop_id: String::from("S1"),
                departure_time: String::from("1000:00:00"),
                stop_sequence: 2,
            },
        ],
    };
    assert_eq!(
        bad_later_time.next_departures("S1", day, 1),
        Err(ScheduleError::InvalidDepartureTime(String::from(
            "1000:00:00"
        )))
    );
    Ok(())
}
