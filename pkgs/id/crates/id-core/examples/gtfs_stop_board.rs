//! Read-only board for a trusted local four-table GTFS subset. No live data.
//! cargo run -p id-core --example gtfs_stop_board -- DIR IANA_TZ YYYY-MM-DD STOP_ID

use std::error::Error;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use chrono::NaiveDate;
use chrono_tz::Tz;
use id_core::gtfs_schedule::{GtfsFeedLimits, parse_gtfs_tables};
use serde_json::json;

const LIMITS: GtfsFeedLimits = GtfsFeedLimits {
    max_total_bytes: 1024 * 1024,
    max_rows_per_table: 2_000,
};
const TABLES: [&str; 4] = ["calendar.txt", "calendar_dates.txt", "trips.txt", "stop_times.txt"];

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn argument(value: std::ffi::OsString) -> io::Result<String> {
    value.into_string().map_err(|_| invalid("zone, date, and stop id must be UTF-8"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: [std::ffi::OsString; 4] = std::env::args_os().skip(1).collect::<Vec<_>>()
        .try_into().map_err(|_| invalid("usage: gtfs_stop_board DIR IANA_TZ YYYY-MM-DD STOP_ID"))?;
    let [directory, zone, day, stop] = args;
    let directory = PathBuf::from(directory);
    let zone: Tz = argument(zone)?.parse().map_err(|_| invalid("expected an IANA agency timezone"))?;
    let day = NaiveDate::parse_from_str(&argument(day)?, "%Y-%m-%d")?;
    let stop = argument(stop)?;
    if stop.is_empty() {
        return Err(invalid("stop id must not be empty").into());
    }
    let mut remaining = LIMITS.max_total_bytes;
    let mut data = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (name, bytes) in TABLES.into_iter().zip(&mut data) {
        let path = directory.join(name);
        if !path.symlink_metadata()?.file_type().is_file() {
            return Err(invalid("each table must be a regular local file").into());
        }
        File::open(path)?.take(remaining as u64 + 1).read_to_end(bytes)?;
        remaining = remaining.checked_sub(bytes.len()).ok_or_else(|| invalid("combined feed exceeds 1 MiB"))?;
    }
    let [calendar, exceptions, trips, times] = &data;
    let schedule = parse_gtfs_tables(zone, calendar, exceptions, trips, times, LIMITS)?;
    let start = schedule.calendars.iter().map(|x| x.start_date)
        .chain(schedule.calendar_dates.iter().map(|x| x.date)).min();
    let end = schedule.calendars.iter().map(|x| x.end_date)
        .chain(schedule.calendar_dates.iter().map(|x| x.date)).max();
    let within = matches!((start, end), (Some(a), Some(b)) if (a..=b).contains(&day));
    let rows = if within { schedule.next_departures(&stop, day, 3)? } else { Vec::new() };
    let departures: Vec<_> = rows.into_iter().map(|row| json!({
        "route_id": row.route_id,
        "trip_id": row.trip_id,
        "headsign": row.headsign,
        "scheduled_time": row.scheduled_time,
        "departure_utc": row.departure_utc.to_rfc3339(),
    })).collect();
    println!("{}", json!({
        "kind": "scheduled",
        "feed_coverage": if within { "within_feed_dates" } else { "outside_or_unknown" },
        "feed_date_start": start.map(|date| date.to_string()),
        "feed_date_end": end.map(|date| date.to_string()),
        "service_date": day.to_string(),
        "agency_timezone": zone.to_string(),
        "stop_id": stop,
        "departures": departures,
    }));
    Ok(())
}
