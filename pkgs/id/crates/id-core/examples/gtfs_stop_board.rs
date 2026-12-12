//! Read-only board for a trusted local four-table GTFS subset. No live data.
//! cargo run -p id-core --example gtfs_stop_board -- [--html] DIR IANA_TZ YYYY-MM-DD STOP_ID

use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use chrono::NaiveDate;
use chrono_tz::Tz;
use id_core::gtfs_schedule::{Departure, GtfsFeedLimits, parse_gtfs_tables};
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

fn escape_html(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn html_board(
    stop: &str,
    day: NaiveDate,
    zone: Tz,
    range: Option<(NaiveDate, NaiveDate)>,
    within: bool,
    departures: &[Departure],
) -> Result<String, std::fmt::Error> {
    let mut out = String::from(concat!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">",
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'\">",
        "<title>Scheduled departures</title></head><body><main>",
        "<h1>Scheduled departures</h1>",
    ));
    write!(out, "<p>Stop: {}. Service day: {day}. Time zone: {zone}.</p>", escape_html(stop))?;
    if let Some((start, end)) = range {
        write!(out, "<p>Feed dates: {start} through {end}.</p>")?;
    }
    if !within {
        out.push_str("<p>Outside or unknown feed coverage.</p>");
    } else if departures.is_empty() {
        out.push_str("<p>No departures in this feed for this stop and day.</p>");
    } else {
        out.push_str(concat!(
            "<table><caption>First scheduled departures (service-day time and UTC)</caption>",
            "<thead><tr><th scope=\"col\">Route</th><th scope=\"col\">Trip</th>",
            "<th scope=\"col\">Destination</th><th scope=\"col\">Service-day time</th>",
            "<th scope=\"col\">Departure (UTC)</th></tr></thead><tbody>",
        ));
        for row in departures {
            let utc = row.departure_utc.to_rfc3339();
            write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><time datetime=\"{utc}\">{utc}</time></td></tr>",
                escape_html(&row.route_id),
                escape_html(&row.trip_id),
                escape_html(row.headsign.as_deref().unwrap_or("")),
                escape_html(&row.scheduled_time),
            )?;
        }
        out.push_str("</tbody></table>");
    }
    out.push_str("<p>Scheduled data only; no live updates.</p></main></body></html>");
    Ok(out)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).peekable();
    let html = args.peek().is_some_and(|arg| arg.as_os_str() == "--html");
    if html {
        args.next();
    }
    let args: [std::ffi::OsString; 4] = args.collect::<Vec<_>>()
        .try_into().map_err(|_| invalid("usage: gtfs_stop_board [--html] DIR IANA_TZ YYYY-MM-DD STOP_ID"))?;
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
    if html {
        println!("{}", html_board(&stop, day, zone, start.zip(end), within, &rows)?);
        return Ok(());
    }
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
