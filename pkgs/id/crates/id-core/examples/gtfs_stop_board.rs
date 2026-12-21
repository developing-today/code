//! Read-only board for a trusted local four-table GTFS subset. No live data.
//! cargo run -p id-core --example gtfs_stop_board -- [--html] DIR IANA_TZ YYYY-MM-DD STOP_ID
//! Or pass [--html] --favorite FILE DIR YYYY-MM-DD to reopen a saved stop.
//! Search a local stops.txt directory: --find-stop TEXT DIR (JSON to stdout).
//! Save a favorite: --output NEW_FILE --create-favorite DIR IANA_TZ STOP_ID.
//! Insert --output FILE after --html (if present) to write a new board without replacing a file.
//! The JSON file is {"format":"id.gtfs-stop-favorite.v1","stop_id":"S1","agency_timezone":"America/Chicago"}.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use chrono_tz::Tz;
use id_core::gtfs_schedule::{Departure, GtfsFeedLimits, parse_gtfs_stops, parse_gtfs_tables};
use serde::Deserialize;
use serde_json::json;

const LIMITS: GtfsFeedLimits = GtfsFeedLimits {
    max_total_bytes: 1024 * 1024,
    max_rows_per_table: 2_000,
};
const TABLES: [&str; 4] = [
    "calendar.txt",
    "calendar_dates.txt",
    "trips.txt",
    "stop_times.txt",
];

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn argument(value: std::ffi::OsString) -> io::Result<String> {
    value
        .into_string()
        .map_err(|_| invalid("zone, date, and stop id must be UTF-8"))
}

enum BoardPositionals {
    Favorite {
        favorite: PathBuf,
        directory: PathBuf,
        day: std::ffi::OsString,
    },
    Direct {
        directory: PathBuf,
        zone: std::ffi::OsString,
        day: std::ffi::OsString,
        stop: std::ffi::OsString,
    },
}

fn parse_board_positionals(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> io::Result<BoardPositionals> {
    let mut args = args.into_iter();
    let first = args
        .next()
        .ok_or_else(|| invalid("missing board arguments"))?;
    let mut remaining: Vec<_> = args.collect();
    if first == "--favorite" {
        if remaining.len() != 3 {
            return Err(invalid("expected --favorite FILE DIR YYYY-MM-DD"));
        }
        let day = remaining.pop().unwrap();
        let directory = PathBuf::from(remaining.pop().unwrap());
        let favorite = PathBuf::from(remaining.pop().unwrap());
        Ok(BoardPositionals::Favorite {
            favorite,
            directory,
            day,
        })
    } else {
        if remaining.len() != 3 {
            return Err(invalid("expected DIR IANA_TZ YYYY-MM-DD STOP_ID"));
        }
        let stop = remaining.pop().unwrap();
        let day = remaining.pop().unwrap();
        let zone = remaining.pop().unwrap();
        Ok(BoardPositionals::Direct {
            directory: PathBuf::from(first),
            zone,
            day,
            stop,
        })
    }
}

const FAVORITE_FORMAT: &str = "id.gtfs-stop-favorite.v1";
const FAVORITE_MAX_BYTES: u64 = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StopFavorite {
    format: String,
    stop_id: String,
    agency_timezone: String,
}

fn parse_favorite(bytes: &[u8]) -> Result<(Tz, String), Box<dyn Error>> {
    if bytes.len() as u64 > FAVORITE_MAX_BYTES {
        return Err(invalid("favorite exceeds 4096 bytes").into());
    }
    let favorite: StopFavorite = serde_json::from_slice(bytes)?;
    if favorite.format != FAVORITE_FORMAT
        || favorite.stop_id.is_empty()
        || favorite.stop_id.len() > 256
        || favorite.stop_id.chars().any(char::is_control)
    {
        return Err(invalid("expected a v1 favorite with a bounded stop id").into());
    }
    let zone = favorite
        .agency_timezone
        .parse()
        .map_err(|_| invalid("expected an IANA agency timezone"))?;
    Ok((zone, favorite.stop_id))
}

fn read_favorite(path: PathBuf) -> Result<(Tz, String), Box<dyn Error>> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err(invalid("favorite must be a regular local file").into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(FAVORITE_MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    parse_favorite(&bytes)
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

fn feed_age(
    as_of: NaiveDate,
    range: Option<(NaiveDate, NaiveDate)>,
) -> (&'static str, &'static str) {
    match range {
        Some((start, _)) if as_of < start => {
            ("before_feed_dates", "The feed dates had not started.")
        }
        Some((_, end)) if as_of > end => (
            "past_feed_dates",
            "The feed dates have ended. Use a current feed for travel.",
        ),
        Some(_) => (
            "within_feed_dates",
            "The check date falls inside the feed dates.",
        ),
        None => ("unknown", "The feed dates are unknown."),
    }
}

fn html_board(
    stop: &str,
    day: NaiveDate,
    zone: Tz,
    range: Option<(NaiveDate, NaiveDate)>,
    within: bool,
    as_of: Option<NaiveDate>,
    departures: &[Departure],
) -> Result<String, std::fmt::Error> {
    let mut out = String::from(concat!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">",
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'\">",
        "<title>Scheduled departures</title></head><body><main>",
        "<h1>Scheduled departures</h1>",
    ));
    write!(
        out,
        "<p>Stop: {}. Service day: {day}. Time zone: {zone}.</p>",
        escape_html(stop)
    )?;
    if let Some((start, end)) = range {
        write!(out, "<p>Feed dates: {start} through {end}.</p>")?;
    }
    if let Some(as_of) = as_of {
        let (_, message) = feed_age(as_of, range);
        write!(out, "<p>Feed checked as of {as_of}. {message}</p>")?;
    }
    if !within {
        out.push_str("<p>Outside or unknown feed coverage.</p>");
    } else if departures.is_empty() {
        out.push_str("<p>No departures in this feed for this stop and day.</p>");
    } else {
        out.push_str(concat!(
            "<table><caption>First scheduled departures (service-day time, agency local time and UTC)</caption>",
            "<thead><tr><th scope=\"col\">Route</th><th scope=\"col\">Trip</th>",
            "<th scope=\"col\">Destination</th><th scope=\"col\">Service-day time</th>",
            "<th scope=\"col\">Departure (agency local)</th><th scope=\"col\">Departure (UTC)</th></tr></thead><tbody>",
        ));
        for row in departures {
            let utc = row.departure_utc.to_rfc3339();
            let local = row.departure_utc.with_timezone(&zone).to_rfc3339();
            write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td><time datetime=\"{local}\">{local}</time></td><td><time datetime=\"{utc}\">{utc}</time></td></tr>",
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

fn emit_board(board: &str, destination: Option<&Path>) -> io::Result<()> {
    let Some(path) = destination else {
        return writeln!(io::stdout().lock(), "{board}");
    };
    if path.file_name().is_none() {
        return Err(invalid("output must name a new board file"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    writeln!(staged, "{board}")?;
    staged.as_file().sync_all()?;
    // A complete file is published in the same directory without replacing
    // a prior board, symlink, or concurrent writer. No directory durability claim.
    staged.persist_noclobber(path).map_err(|err| err.error)?;
    Ok(())
}

const STOP_RESULT_LIMIT: usize = 20;

fn stop_search(data: &[u8], query: &str) -> Result<serde_json::Value, Box<dyn Error>> {
    let query = query.trim();
    if query.is_empty() || query.len() > 128 || query.chars().any(char::is_control) {
        return Err(invalid("stop search requires 1–128 UTF-8 bytes of text").into());
    }
    let key = query.to_lowercase();
    // The parser validates all rows and rejects duplicate exact IDs. Keep
    // only the best displayed matches, while counting all matches.
    let mut best = BTreeMap::new();
    let mut count = 0;
    for stop in parse_gtfs_stops(data, LIMITS)? {
        let name = stop.name.to_lowercase();
        let id = stop.id.to_lowercase();
        let rank = if id == key {
            0
        } else if name == key {
            1
        } else if id.contains(&key) || name.contains(&key) {
            2
        } else {
            continue;
        };
        count += 1;
        let candidate = (rank, stop.id);
        if best.len() == STOP_RESULT_LIMIT {
            if best
                .last_key_value()
                .is_some_and(|(last, _)| &candidate >= last)
            {
                continue;
            }
            best.pop_last();
        }
        best.insert(candidate, stop.name);
    }
    let stops: Vec<_> = best
        .into_iter()
        .map(|((_, id), name)| json!({ "stop_id": id, "stop_name": name }))
        .collect();
    Ok(
        json!({ "kind": "stop_directory", "match_count": count, "truncated": count > stops.len(), "stops": stops }),
    )
}

fn read_stop_directory(directory: &Path) -> io::Result<Vec<u8>> {
    let path = directory.join("stops.txt");
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err(invalid("stops.txt must be a regular local file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(LIMITS.max_total_bytes as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn favorite_for_stop(directory: &[u8], zone: Tz, stop_id: &str) -> Result<String, Box<dyn Error>> {
    let encoded = json!({
        "format": FAVORITE_FORMAT,
        "stop_id": stop_id,
        "agency_timezone": zone.to_string(),
    })
    .to_string();
    // Use the same validation as a later reader, before creating anything.
    parse_favorite(encoded.as_bytes())?;
    let stops = parse_gtfs_stops(directory, LIMITS)?;
    if !stops.iter().any(|stop| stop.id == stop_id) {
        return Err(invalid("stop id not found; run --find-stop and choose an exact ID").into());
    }
    Ok(encoded)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1).peekable();
    let html = args.peek().is_some_and(|arg| arg.as_os_str() == "--html");
    if html {
        args.next();
    }
    const USAGE: &str = "usage: gtfs_stop_board [--html] [--output NEW_FILE] [--as-of YYYY-MM-DD] DIR IANA_TZ YYYY-MM-DD STOP_ID, or [--html] [--output NEW_FILE] [--as-of YYYY-MM-DD] --favorite FILE DIR YYYY-MM-DD";
    let output = if args.peek().is_some_and(|arg| arg.as_os_str() == "--output") {
        args.next();
        Some(PathBuf::from(args.next().ok_or_else(|| invalid(USAGE))?))
    } else {
        None
    };
    let as_of = if args.peek().is_some_and(|arg| arg.as_os_str() == "--as-of") {
        args.next();
        let raw = argument(args.next().ok_or_else(|| invalid(USAGE))?)?;
        Some(NaiveDate::parse_from_str(&raw, "%Y-%m-%d")?)
    } else {
        None
    };
    if args
        .peek()
        .is_some_and(|arg| arg.as_os_str() == "--find-stop")
    {
        args.next();
        let [query, directory]: [std::ffi::OsString; 2] = args
            .take(3)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| invalid("usage: gtfs_stop_board --find-stop TEXT DIR"))?;
        if html || output.is_some() || as_of.is_some() {
            return Err(invalid("--find-stop writes JSON to stdout and does not accept --html, --output, or --as-of").into());
        }
        let query = query
            .into_string()
            .map_err(|_| invalid("stop search text must be UTF-8"))?;
        let matches = stop_search(&read_stop_directory(Path::new(&directory))?, &query)?;
        emit_board(&matches.to_string(), None)?;
        return Ok(());
    }
    if args
        .peek()
        .is_some_and(|arg| arg.as_os_str() == "--create-favorite")
    {
        const FAVORITE_USAGE: &str =
            "usage: gtfs_stop_board --output NEW_FILE --create-favorite DIR IANA_TZ STOP_ID";
        if as_of.is_some() {
            return Err(invalid(FAVORITE_USAGE).into());
        }
        args.next();
        let [directory, zone, stop]: [std::ffi::OsString; 3] = args
            .take(4)
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| invalid(FAVORITE_USAGE))?;
        let destination = output
            .as_deref()
            .filter(|_| !html)
            .ok_or_else(|| invalid(FAVORITE_USAGE))?;
        let zone = argument(zone)?
            .parse()
            .map_err(|_| invalid("expected an IANA agency timezone"))?;
        let stop = argument(stop)?;
        let file = favorite_for_stop(&read_stop_directory(Path::new(&directory))?, zone, &stop)?;
        emit_board(&file, Some(destination))?;
        return Ok(());
    }
    let (directory, zone, day, stop) = match parse_board_positionals(args) {
        Ok(BoardPositionals::Favorite {
            favorite,
            directory,
            day,
        }) => {
            let (zone, stop) = read_favorite(favorite)?;
            (directory, zone, day, stop)
        }
        Ok(BoardPositionals::Direct {
            directory,
            zone,
            day,
            stop,
        }) => {
            let zone = argument(zone)?
                .parse()
                .map_err(|_| invalid("expected an IANA agency timezone"))?;
            (directory, zone, day, argument(stop)?)
        }
        Err(_) => return Err(invalid(USAGE).into()),
    };
    let day = NaiveDate::parse_from_str(&argument(day)?, "%Y-%m-%d")?;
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
        File::open(path)?
            .take(remaining as u64 + 1)
            .read_to_end(bytes)?;
        remaining = remaining
            .checked_sub(bytes.len())
            .ok_or_else(|| invalid("combined feed exceeds 1 MiB"))?;
    }
    let [calendar, exceptions, trips, times] = &data;
    let schedule = parse_gtfs_tables(zone, calendar, exceptions, trips, times, LIMITS)?;
    let start = schedule
        .calendars
        .iter()
        .map(|x| x.start_date)
        .chain(schedule.calendar_dates.iter().map(|x| x.date))
        .min();
    let end = schedule
        .calendars
        .iter()
        .map(|x| x.end_date)
        .chain(schedule.calendar_dates.iter().map(|x| x.date))
        .max();
    let within = matches!((start, end), (Some(a), Some(b)) if (a..=b).contains(&day));
    let rows = if within {
        schedule.next_departures(&stop, day, 3)?
    } else {
        Vec::new()
    };
    if html {
        emit_board(
            &html_board(&stop, day, zone, start.zip(end), within, as_of, &rows)?,
            output.as_deref(),
        )?;
        return Ok(());
    }
    let departures: Vec<_> = rows
        .into_iter()
        .map(|row| {
            json!({
                "route_id": row.route_id,
                "trip_id": row.trip_id,
                "headsign": row.headsign,
                "scheduled_time": row.scheduled_time,
                "departure_utc": row.departure_utc.to_rfc3339(),
                "departure_local": row.departure_utc.with_timezone(&zone).to_rfc3339(),
            })
        })
        .collect();
    let mut board = json!({
        "kind": "scheduled",
        "feed_coverage": if within { "within_feed_dates" } else { "outside_or_unknown" },
        "feed_date_start": start.map(|date| date.to_string()),
        "feed_date_end": end.map(|date| date.to_string()),
        "service_date": day.to_string(),
        "agency_timezone": zone.to_string(),
        "stop_id": stop,
        "departures": departures,
    });
    if let Some(as_of) = as_of {
        board["feed_as_of"] = json!(as_of.to_string());
        board["feed_as_of_status"] = json!(feed_age(as_of, start.zip(end)).0);
    }
    emit_board(&board.to_string(), output.as_deref())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_check_date_distinguishes_expiry_and_a_feed_not_yet_in_effect() {
        let date = |day| NaiveDate::from_ymd_opt(2024, 7, day).unwrap();
        let range = Some((date(3), date(10)));
        assert_eq!(feed_age(date(2), range).0, "before_feed_dates");
        assert_eq!(feed_age(date(3), range).0, "within_feed_dates");
        assert_eq!(feed_age(date(10), range).0, "within_feed_dates");
        assert_eq!(feed_age(date(11), range).0, "past_feed_dates");
        assert_eq!(feed_age(date(11), None).0, "unknown");
    }

    #[test]
    fn documented_board_invocations_accept_exact_arguments_and_reject_trailing_ones() {
        let direct = ["feed", "America/Chicago", "2026-12-13", "S1"].map(std::ffi::OsString::from);
        assert!(matches!(
            parse_board_positionals(direct.clone()),
            Ok(BoardPositionals::Direct { directory, zone, day, stop })
                if directory == PathBuf::from("feed")
                    && zone == "America/Chicago"
                    && day == "2026-12-13"
                    && stop == "S1"
        ));
        let mut direct_with_extra = direct.to_vec();
        direct_with_extra.push("extra".into());
        assert!(parse_board_positionals(direct_with_extra).is_err());

        let favorite =
            ["--favorite", "saved.json", "feed", "2026-12-13"].map(std::ffi::OsString::from);
        assert!(matches!(
            parse_board_positionals(favorite.clone()),
            Ok(BoardPositionals::Favorite { favorite, directory, day })
                if favorite == PathBuf::from("saved.json")
                    && directory == PathBuf::from("feed")
                    && day == "2026-12-13"
        ));
        let mut favorite_with_extra = favorite.to_vec();
        favorite_with_extra.push("extra".into());
        assert!(parse_board_positionals(favorite_with_extra).is_err());
    }

    #[test]
    fn board_publication_never_replaces_existing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.html");
        emit_board("first complete board", Some(&path)).unwrap();
        assert_eq!(
            emit_board("different board", Some(&path))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "first complete board\n"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn stop_directory_ranks_exact_matches_and_bounds_partial_results() {
        let mut data = String::from(
            "stop_name,stop_id\n\"Depot, North\",north\nDepot,depot\nDepot,different\n",
        );
        for i in (0..24).rev() {
            writeln!(data, "Depot South,{i:02}").unwrap();
        }
        let report = stop_search(data.as_bytes(), " DePoT ").unwrap();
        assert_eq!(report["match_count"], 27);
        assert_eq!(report["truncated"], true);
        let matches = report["stops"].as_array().unwrap();
        assert_eq!(matches.len(), 20);
        assert_eq!(matches[0]["stop_id"], "depot");
        assert_eq!(matches[1]["stop_id"], "different");
        assert_eq!(matches[2]["stop_id"], "00");
        let north = stop_search(data.as_bytes(), "north").unwrap();
        assert_eq!(north["stops"][0]["stop_name"], "Depot, North");
        assert_eq!(
            stop_search(data.as_bytes(), "missing").unwrap()["match_count"],
            0
        );
    }

    #[test]
    fn stop_directory_retains_late_high_ranks_without_losing_total_matches() {
        let mut data = String::from("stop_id,stop_name\n");
        for i in (0..1_980).rev() {
            writeln!(data, "part-{i:04},Depot South").unwrap();
        }
        data.push_str("name-match,Depot\nDEPOT,North Terminal\n");
        let report = stop_search(data.as_bytes(), "depot").unwrap();
        assert_eq!(report["match_count"], 1_982);
        assert_eq!(report["truncated"], true);
        let actual: Vec<_> = report["stops"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["stop_id"].as_str().unwrap().to_owned())
            .collect();
        let expected: Vec<_> = ["DEPOT".to_owned(), "name-match".to_owned()]
            .into_iter()
            .chain((0..18).map(|i| format!("part-{i:04}")))
            .collect();
        assert_eq!(actual, expected);

        data.push_str("part-0000,Depot duplicate\n");
        assert!(stop_search(data.as_bytes(), "depot").is_err());
    }

    #[test]
    fn stop_directory_refuses_malformed_duplicate_or_unbounded_inputs() {
        assert!(stop_search(b"stop_id,stop_name\na,One\na,Two\n", "one").is_err());
        assert!(stop_search(b"stop_id,name\na,One\n", "one").is_err());
        assert!(stop_search(b"stop_id,stop_name\na,\n", "one").is_err());
        assert!(stop_search(b"stop_id,stop_name\na,One\n", " ").is_err());
        assert!(stop_search(b"stop_id,stop_name\na,One\n", &"x".repeat(129)).is_err());
        let mut rows = String::from("stop_id,stop_name\n");
        for i in 0..=LIMITS.max_rows_per_table {
            writeln!(rows, "{i},One").unwrap();
        }
        assert!(stop_search(rows.as_bytes(), "one").is_err());
        assert!(stop_search(&vec![b'x'; LIMITS.max_total_bytes + 1], "one").is_err());
    }

    #[test]
    fn created_favorite_contains_only_the_validated_exact_stop_and_zone() {
        let directory = b"stop_id,stop_name\nS1,Depot\ns2,Depot\n";
        let zone: Tz = "America/Chicago".parse().unwrap();
        let encoded = favorite_for_stop(directory, zone, "S1").unwrap();
        assert_eq!(
            parse_favorite(encoded.as_bytes()).unwrap(),
            (zone, "S1".to_owned())
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&encoded).unwrap(),
            json!({
                "format": FAVORITE_FORMAT, "stop_id": "S1", "agency_timezone": "America/Chicago",
            })
        );
        assert!(favorite_for_stop(directory, zone, "s1").is_err());
        assert!(favorite_for_stop(directory, zone, "Depot").is_err());
        assert!(favorite_for_stop(b"stop_id,stop_name\nS1,One\nS1,Two\n", zone, "S1").is_err());
    }

    #[test]
    fn favorite_accepts_only_a_bounded_stop_and_explicit_zone() {
        let fixture = br#"{"format":"id.gtfs-stop-favorite.v1","stop_id":"S1","agency_timezone":"America/Chicago"}"#;
        let (zone, stop) = parse_favorite(fixture).unwrap();
        assert_eq!(zone, chrono_tz::America::Chicago);
        assert_eq!(stop, "S1");
        let duplicate = br#"{"format":"id.gtfs-stop-favorite.v1","stop_id":"S","stop_id":"T","agency_timezone":"UTC"}"#;
        let external = br#"{"format":"id.gtfs-stop-favorite.v1","stop_id":"S","agency_timezone":"UTC","directory":"elsewhere"}"#;
        let bad_zone =
            br#"{"format":"id.gtfs-stop-favorite.v1","stop_id":"S","agency_timezone":"XYZ"}"#;
        assert!(parse_favorite(duplicate).is_err());
        assert!(parse_favorite(external).is_err());
        assert!(parse_favorite(bad_zone).is_err());
        assert!(parse_favorite(&vec![b' '; FAVORITE_MAX_BYTES as usize + 1]).is_err());
    }
}
