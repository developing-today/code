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
    MissingService {
        /// Identifier of the trip that refers to the missing service.
        trip_id: String,
        /// Identifier of the service the trip refers to.
        service_id: String,
    },
    /// The timezone could not resolve local noon for the service date.
    #[error("cannot resolve local noon for {date} in timezone {timezone}")]
    InvalidServiceNoon {
        /// The service date whose local noon could not be resolved.
        date: NaiveDate,
        /// Name of the agency timezone the date was resolved in.
        timezone: String,
    },
    /// The departure instant fell outside the representable date-time range.
    #[error("departure time {departure_time} on {date} is out of range")]
    DepartureOutOfRange {
        /// The service date of the out-of-range departure.
        date: NaiveDate,
        /// The departure time text that fell outside the representable range.
        departure_time: String,
    },
}

/// Explicit resource bounds for parsing four in-memory GTFS text tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GtfsFeedLimits {
    /// Maximum combined bytes across the four tables.
    pub max_total_bytes: usize,
    /// Maximum data rows in any one table (the header is not counted).
    pub max_rows_per_table: usize,
}

impl Default for GtfsFeedLimits {
    fn default() -> Self {
        Self {
            max_total_bytes: 8 * 1024 * 1024,
            max_rows_per_table: 100_000,
        }
    }
}

/// A bounded table was malformed or exceeded its declared resource limits.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum GtfsParseError {
    /// The sum of input table lengths exceeded the configured byte bound.
    #[error("GTFS tables exceed the {max_bytes}-byte limit")]
    TooManyBytes {
        /// The configured byte limit the tables exceeded.
        max_bytes: usize,
    },
    /// A table contained more data rows than its configured row bound.
    #[error("GTFS {table} exceeds the {max_rows}-row limit")]
    TooManyRows {
        /// Name of the table that exceeded the row limit.
        table: String,
        /// The configured per-table row limit.
        max_rows: usize,
    },
    /// The input is not valid RFC 4180-style CSV or contains too many columns.
    #[error("invalid CSV in {table} at row {row}: {reason}")]
    InvalidCsv {
        /// Name of the table containing the malformed input.
        table: String,
        /// Data row within the table where parsing failed.
        row: usize,
        /// Why the input is not valid CSV.
        reason: String,
    },
    /// The table has no header or is missing a required column.
    #[error("GTFS {table} is missing required column {column}")]
    MissingColumn {
        /// Name of the table missing the column.
        table: String,
        /// Name of the required column the table lacks.
        column: String,
    },
    /// A data row does not match its header's field count.
    #[error("GTFS {table} row {row} has the wrong number of columns")]
    WrongColumnCount {
        /// Name of the table containing the row.
        table: String,
        /// Data row whose field count differs from the header.
        row: usize,
    },
    /// A required field is empty or has invalid syntax.
    #[error("invalid {column} in GTFS {table} row {row}: {value}")]
    InvalidField {
        /// Name of the table containing the field.
        table: String,
        /// Data row containing the field.
        row: usize,
        /// Name of the column the field belongs to.
        column: String,
        /// The field's text as it appeared in the table.
        value: String,
    },
    /// A primary key is repeated within a GTFS table.
    #[error("duplicate {column} {value} in GTFS {table}")]
    DuplicateId {
        /// Name of the table containing the repeated key.
        table: String,
        /// Name of the primary-key column.
        column: String,
        /// The repeated key value.
        value: String,
    },
}

/// Minimal stop identity and display name from a local GTFS stop directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GtfsStop {
    /// Identifier used in stop times and saved favorites.
    pub id: String,
    /// Original spelling from the feed.
    pub name: String,
}

/// Parse the separately bounded `stops.txt` directory without loading a schedule.
pub fn parse_gtfs_stops(
    data: &[u8],
    limits: GtfsFeedLimits,
) -> Result<Vec<GtfsStop>, GtfsParseError> {
    const TABLE: &str = "stops.txt";
    if data.len() > limits.max_total_bytes {
        return Err(GtfsParseError::TooManyBytes {
            max_bytes: limits.max_total_bytes,
        });
    }
    let rows = parse_csv_table(data, TABLE, limits.max_rows_per_table)?;
    let header = header_columns(&rows, TABLE, &["stop_id", "stop_name"])?;
    let mut seen = std::collections::BTreeSet::new();
    rows.iter()
        .enumerate()
        .skip(1)
        .map(|(idx, row)| {
            let pos = idx + 1;
            check_row_width(row, header.width, TABLE, pos)?;
            let id = required_field(row, header.indices["stop_id"], TABLE, pos, "stop_id")?;
            let name = required_field(row, header.indices["stop_name"], TABLE, pos, "stop_name")?;
            if id.trim().is_empty() || id.chars().any(char::is_control) {
                return Err(invalid_field(TABLE, pos, "stop_id", id));
            }
            if name.trim().is_empty() || name.chars().any(char::is_control) {
                return Err(invalid_field(TABLE, pos, "stop_name", name));
            }
            ensure_unique(&mut seen, TABLE, "stop_id", id)?;
            Ok(GtfsStop {
                id: id.to_owned(),
                name: name.to_owned(),
            })
        })
        .collect()
}

/// Parse the bounded GTFS core tables into a schedule-query model.
///
/// Inputs are already-resident byte slices; the combined byte bound is checked
/// before parsing or allocating row data. Each table is then capped by its data
/// row count, and records are limited to 32 columns.
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
pub fn parse_gtfs_tables(
    agency_timezone: Tz,
    calendar: &[u8],
    calendar_dates: &[u8],
    trips: &[u8],
    stop_times: &[u8],
    limits: GtfsFeedLimits,
) -> Result<Schedule, GtfsParseError> {
    let total_bytes = [calendar, calendar_dates, trips, stop_times]
        .into_iter()
        .try_fold(0usize, |sum, table| sum.checked_add(table.len()))
        .filter(|sum| *sum <= limits.max_total_bytes);
    if total_bytes.is_none() {
        return Err(GtfsParseError::TooManyBytes {
            max_bytes: limits.max_total_bytes,
        });
    }

    let calendar_rows = parse_csv_table(calendar, "calendar.txt", limits.max_rows_per_table)?;
    let calendar_dates_rows = parse_csv_table(
        calendar_dates,
        "calendar_dates.txt",
        limits.max_rows_per_table,
    )?;
    let trip_rows = parse_csv_table(trips, "trips.txt", limits.max_rows_per_table)?;
    let stop_time_rows = parse_csv_table(stop_times, "stop_times.txt", limits.max_rows_per_table)?;

    let mut calendars = Vec::new();
    let mut service_ids = std::collections::BTreeSet::new();
    let columns = header_columns(
        &calendar_rows,
        "calendar.txt",
        &[
            "service_id",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
            "start_date",
            "end_date",
        ],
    )?;
    for (row_number, row) in calendar_rows.iter().enumerate().skip(1) {
        check_row_width(row, columns.width, "calendar.txt", row_number + 1)?;
        let service_id = required_field(
            row,
            columns.index("service_id"),
            "calendar.txt",
            row_number + 1,
            "service_id",
        )?;
        ensure_unique(&mut service_ids, "calendar.txt", "service_id", service_id)?;
        let mut weekdays = [false; 7];
        for (index, name) in [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
        ]
        .into_iter()
        .enumerate()
        {
            weekdays[index] = match required_field(
                row,
                columns.index(name),
                "calendar.txt",
                row_number + 1,
                name,
            )? {
                "0" => false,
                "1" => true,
                value => return Err(invalid_field("calendar.txt", row_number + 1, name, value)),
            };
        }
        let start_date_text = required_field(
            row,
            columns.index("start_date"),
            "calendar.txt",
            row_number + 1,
            "start_date",
        )?;
        let start_date = parse_gtfs_date(start_date_text).ok_or_else(|| {
            invalid_field(
                "calendar.txt",
                row_number + 1,
                "start_date",
                start_date_text,
            )
        })?;
        let end_date_text = required_field(
            row,
            columns.index("end_date"),
            "calendar.txt",
            row_number + 1,
            "end_date",
        )?;
        let end_date = parse_gtfs_date(end_date_text).ok_or_else(|| {
            invalid_field("calendar.txt", row_number + 1, "end_date", end_date_text)
        })?;
        if start_date > end_date {
            return Err(invalid_field(
                "calendar.txt",
                row_number + 1,
                "end_date",
                end_date_text,
            ));
        }
        calendars.push(ServiceCalendar {
            service_id: service_id.to_owned(),
            start_date,
            end_date,
            weekdays,
        });
    }

    let mut exceptions = Vec::new();
    let mut exception_keys = std::collections::BTreeSet::new();
    let columns = header_columns(
        &calendar_dates_rows,
        "calendar_dates.txt",
        &["service_id", "date", "exception_type"],
    )?;
    for (row_number, row) in calendar_dates_rows.iter().enumerate().skip(1) {
        check_row_width(row, columns.width, "calendar_dates.txt", row_number + 1)?;
        let service_id = required_field(
            row,
            columns.index("service_id"),
            "calendar_dates.txt",
            row_number + 1,
            "service_id",
        )?;
        let date_text = required_field(
            row,
            columns.index("date"),
            "calendar_dates.txt",
            row_number + 1,
            "date",
        )?;
        let date = parse_gtfs_date(date_text).ok_or_else(|| {
            invalid_field("calendar_dates.txt", row_number + 1, "date", date_text)
        })?;
        if !exception_keys.insert((service_id.to_owned(), date)) {
            return Err(GtfsParseError::DuplicateId {
                table: "calendar_dates.txt".to_owned(),
                column: "service_id/date".to_owned(),
                value: format!("{service_id}/{date}"),
            });
        }
        let exception = match required_field(
            row,
            columns.index("exception_type"),
            "calendar_dates.txt",
            row_number + 1,
            "exception_type",
        )? {
            "1" => ExceptionType::Added,
            "2" => ExceptionType::Removed,
            value => {
                return Err(invalid_field(
                    "calendar_dates.txt",
                    row_number + 1,
                    "exception_type",
                    value,
                ));
            }
        };
        exceptions.push(CalendarDate {
            service_id: service_id.to_owned(),
            date,
            exception,
        });
    }

    let mut parsed_trips = Vec::new();
    let mut trip_ids = std::collections::BTreeSet::new();
    let columns = header_columns(
        &trip_rows,
        "trips.txt",
        &["service_id", "trip_id", "route_id"],
    )?;
    for (row_number, row) in trip_rows.iter().enumerate().skip(1) {
        check_row_width(row, columns.width, "trips.txt", row_number + 1)?;
        let trip_id = required_field(
            row,
            columns.index("trip_id"),
            "trips.txt",
            row_number + 1,
            "trip_id",
        )?;
        ensure_unique(&mut trip_ids, "trips.txt", "trip_id", trip_id)?;
        let headsign = columns
            .optional_index("trip_headsign")
            .and_then(|index| (!row[index].is_empty()).then(|| row[index].clone()));
        parsed_trips.push(Trip {
            trip_id: trip_id.to_owned(),
            route_id: required_field(
                row,
                columns.index("route_id"),
                "trips.txt",
                row_number + 1,
                "route_id",
            )?
            .to_owned(),
            service_id: required_field(
                row,
                columns.index("service_id"),
                "trips.txt",
                row_number + 1,
                "service_id",
            )?
            .to_owned(),
            headsign,
        });
    }

    let mut parsed_stop_times = Vec::new();
    let columns = header_columns(
        &stop_time_rows,
        "stop_times.txt",
        &["trip_id", "stop_id", "departure_time", "stop_sequence"],
    )?;
    for (row_number, row) in stop_time_rows.iter().enumerate().skip(1) {
        check_row_width(row, columns.width, "stop_times.txt", row_number + 1)?;
        let departure_time = required_field(
            row,
            columns.index("departure_time"),
            "stop_times.txt",
            row_number + 1,
            "departure_time",
        )?;
        parse_gtfs_time(departure_time).map_err(|_| {
            invalid_field(
                "stop_times.txt",
                row_number + 1,
                "departure_time",
                departure_time,
            )
        })?;
        let stop_sequence = required_field(
            row,
            columns.index("stop_sequence"),
            "stop_times.txt",
            row_number + 1,
            "stop_sequence",
        )?
        .parse::<u32>()
        .map_err(|_| {
            invalid_field(
                "stop_times.txt",
                row_number + 1,
                "stop_sequence",
                &row[columns.index("stop_sequence")],
            )
        })?;
        parsed_stop_times.push(StopTime {
            trip_id: required_field(
                row,
                columns.index("trip_id"),
                "stop_times.txt",
                row_number + 1,
                "trip_id",
            )?
            .to_owned(),
            stop_id: required_field(
                row,
                columns.index("stop_id"),
                "stop_times.txt",
                row_number + 1,
                "stop_id",
            )?
            .to_owned(),
            departure_time: departure_time.to_owned(),
            stop_sequence,
        });
    }

    Ok(Schedule {
        agency_timezone,
        calendars,
        calendar_dates: exceptions,
        trips: parsed_trips,
        stop_times: parsed_stop_times,
    })
}

struct HeaderColumns {
    width: usize,
    indices: std::collections::BTreeMap<String, usize>,
}

impl HeaderColumns {
    fn index(&self, name: &str) -> usize {
        self.indices[name]
    }

    fn optional_index(&self, name: &str) -> Option<usize> {
        self.indices.get(name).copied()
    }
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn parse_csv_table(
    input: &[u8],
    table: &str,
    max_rows: usize,
) -> Result<Vec<Vec<String>>, GtfsParseError> {
    const MAX_COLUMNS: usize = 32;

    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = Vec::new();
    let mut in_quotes = false;
    let mut after_quote = false;
    let mut at_field_start = true;
    let mut offset = 0;

    let finish_field = |field: &mut Vec<u8>, row: &mut Vec<String>, row_number: usize| {
        if row.len() >= MAX_COLUMNS {
            return Err(invalid_csv(table, row_number, "more than 32 columns"));
        }
        let bytes = std::mem::take(field);
        let value = String::from_utf8(bytes)
            .map_err(|_| invalid_csv(table, row_number, "field is not UTF-8"))?;
        row.push(value);
        Ok(())
    };
    let finish_row = |row: &mut Vec<String>, rows: &mut Vec<Vec<String>>| {
        if !rows.is_empty() && rows.len() > max_rows {
            return Err(GtfsParseError::TooManyRows {
                table: table.to_owned(),
                max_rows,
            });
        }
        rows.push(std::mem::take(row));
        Ok(())
    };

    while offset < input.len() {
        let byte = input[offset];
        let row_number = rows.len() + 1;
        if in_quotes {
            if byte == b'"' {
                if input.get(offset + 1) == Some(&b'"') {
                    field.push(b'"');
                    offset += 2;
                    continue;
                }
                in_quotes = false;
                after_quote = true;
                offset += 1;
                continue;
            }
            field.push(byte);
            offset += 1;
            continue;
        }

        if after_quote {
            match byte {
                b',' => {
                    finish_field(&mut field, &mut row, row_number)?;
                    after_quote = false;
                    at_field_start = true;
                }
                b'\n' => {
                    finish_field(&mut field, &mut row, row_number)?;
                    finish_row(&mut row, &mut rows)?;
                    after_quote = false;
                    at_field_start = true;
                }
                b'\r' if input.get(offset + 1) == Some(&b'\n') => {
                    finish_field(&mut field, &mut row, row_number)?;
                    finish_row(&mut row, &mut rows)?;
                    after_quote = false;
                    at_field_start = true;
                    offset += 1;
                }
                _ => {
                    return Err(invalid_csv(
                        table,
                        row_number,
                        "unexpected byte after closing quote",
                    ));
                }
            }
            offset += 1;
            continue;
        }

        match byte {
            b'"' if at_field_start => {
                in_quotes = true;
                at_field_start = false;
            }
            b'"' => return Err(invalid_csv(table, row_number, "quote in an unquoted field")),
            b',' => {
                finish_field(&mut field, &mut row, row_number)?;
                at_field_start = true;
            }
            b'\n' => {
                finish_field(&mut field, &mut row, row_number)?;
                finish_row(&mut row, &mut rows)?;
                at_field_start = true;
            }
            b'\r' if input.get(offset + 1) == Some(&b'\n') => {
                finish_field(&mut field, &mut row, row_number)?;
                finish_row(&mut row, &mut rows)?;
                at_field_start = true;
                offset += 1;
            }
            b'\r' => return Err(invalid_csv(table, row_number, "bare carriage return")),
            _ => {
                field.push(byte);
                at_field_start = false;
            }
        }
        offset += 1;
    }

    if in_quotes {
        return Err(invalid_csv(
            table,
            rows.len() + 1,
            "unterminated quoted field",
        ));
    }
    if after_quote || !at_field_start || !row.is_empty() || !field.is_empty() {
        finish_field(&mut field, &mut row, rows.len() + 1)?;
        finish_row(&mut row, &mut rows)?;
    }
    Ok(rows)
}

fn header_columns(
    rows: &[Vec<String>],
    table: &str,
    required: &[&str],
) -> Result<HeaderColumns, GtfsParseError> {
    let header = rows.first().ok_or_else(|| GtfsParseError::MissingColumn {
        table: table.to_owned(),
        column: "header".to_owned(),
    })?;
    let mut indices = std::collections::BTreeMap::new();
    for (index, name) in header.iter().enumerate() {
        if indices.insert(name.clone(), index).is_some() {
            return Err(invalid_csv(table, 1, "duplicate header column"));
        }
    }
    for name in required {
        if !indices.contains_key(*name) {
            return Err(GtfsParseError::MissingColumn {
                table: table.to_owned(),
                column: (*name).to_owned(),
            });
        }
    }
    Ok(HeaderColumns {
        width: header.len(),
        indices,
    })
}

fn check_row_width(
    row: &[String],
    expected: usize,
    table: &str,
    row_number: usize,
) -> Result<(), GtfsParseError> {
    if row.len() == expected {
        Ok(())
    } else {
        Err(GtfsParseError::WrongColumnCount {
            table: table.to_owned(),
            row: row_number,
        })
    }
}

fn required_field<'a>(
    row: &'a [String],
    index: usize,
    table: &str,
    row_number: usize,
    column: &str,
) -> Result<&'a str, GtfsParseError> {
    row.get(index)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            invalid_field(
                table,
                row_number,
                column,
                row.get(index).map_or("", String::as_str),
            )
        })
}

fn ensure_unique(
    seen: &mut std::collections::BTreeSet<String>,
    table: &str,
    column: &str,
    value: &str,
) -> Result<(), GtfsParseError> {
    if seen.insert(value.to_owned()) {
        Ok(())
    } else {
        Err(GtfsParseError::DuplicateId {
            table: table.to_owned(),
            column: column.to_owned(),
            value: value.to_owned(),
        })
    }
}

fn parse_gtfs_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y%m%d").ok()
}

fn invalid_csv(table: &str, row: usize, reason: &str) -> GtfsParseError {
    GtfsParseError::InvalidCsv {
        table: table.to_owned(),
        row,
        reason: reason.to_owned(),
    }
}

fn invalid_field(table: &str, row: usize, column: &str, value: &str) -> GtfsParseError {
    GtfsParseError::InvalidField {
        table: table.to_owned(),
        row,
        column: column.to_owned(),
        value: value.to_owned(),
    }
}

/// Borrowed stop and trip indexes for repeated queries against one schedule.
///
/// The immutable borrow prevents the table offsets becoming stale. Service
/// activation is still resolved separately for each requested date.
#[derive(Debug)]
pub struct IndexedSchedule<'a> {
    schedule: &'a Schedule,
    by_stop: std::collections::BTreeMap<&'a str, Vec<usize>>,
    trips: std::collections::BTreeMap<&'a str, &'a Trip>,
}

impl IndexedSchedule<'_> {
    /// Return scheduled departures with the same semantics as the one-shot query.
    pub fn next_departures(
        &self,
        stop_id: &str,
        service_date: NaiveDate,
        limit: usize,
    ) -> Result<Vec<Departure>, ScheduleError> {
        let indices = self.by_stop.get(stop_id).map_or(&[][..], Vec::as_slice);
        self.schedule.departures_for(
            indices.iter().copied(),
            service_date,
            limit,
            Some(&self.trips),
        )
    }
}

impl Schedule {
    /// Prepare stop and trip lookups once for a series of offline queries.
    ///
    /// The index adds one integer per stop-time row plus the distinct stop
    /// and trip keys. Prefer the one-shot query if opening only one board.
    #[must_use]
    pub fn indexed(&self) -> IndexedSchedule<'_> {
        let mut by_stop = std::collections::BTreeMap::<&str, Vec<usize>>::new();
        for (index, row) in self.stop_times.iter().enumerate() {
            by_stop.entry(row.stop_id.as_str()).or_default().push(index);
        }
        IndexedSchedule {
            schedule: self,
            by_stop,
            trips: self.trip_index(),
        }
    }

    fn trip_index(&self) -> std::collections::BTreeMap<&str, &Trip> {
        let mut trips = std::collections::BTreeMap::new();
        for trip in &self.trips {
            trips.entry(trip.trip_id.as_str()).or_insert(trip);
        }
        trips
    }

    /// Return up to `limit` scheduled departures for a stop and local service
    /// date. Results are ordered by their absolute departure instant, then by
    /// trip and stop sequence. This core estimates no live vehicle times.
    pub fn next_departures(
        &self,
        stop_id: &str,
        service_date: NaiveDate,
        limit: usize,
    ) -> Result<Vec<Departure>, ScheduleError> {
        let indices = self
            .stop_times
            .iter()
            .enumerate()
            .filter_map(|(index, row)| (row.stop_id == stop_id).then_some(index));
        self.departures_for(indices, service_date, limit, None)
    }

    fn departures_for(
        &self,
        indices: impl Iterator<Item = usize>,
        service_date: NaiveDate,
        limit: usize,
        indexed_trips: Option<&std::collections::BTreeMap<&str, &Trip>>,
    ) -> Result<Vec<Departure>, ScheduleError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut indices = indices.peekable();
        if indices.peek().is_none() {
            return Ok(Vec::new());
        }

        // Retain first-defined trip/calendar and last same-day exception.
        let generated_trips;
        let trips = if let Some(index) = indexed_trips {
            index
        } else {
            generated_trips = self.trip_index();
            &generated_trips
        };
        let weekday = service_date.weekday().num_days_from_monday() as usize;
        let mut services = std::collections::BTreeMap::new();
        for calendar in &self.calendars {
            services
                .entry(calendar.service_id.as_str())
                .or_insert_with(|| {
                    (calendar.start_date..=calendar.end_date).contains(&service_date)
                        && calendar.weekdays[weekday]
                });
        }
        for exception in &self.calendar_dates {
            let active = services
                .entry(exception.service_id.as_str())
                .or_insert(false);
            if exception.date == service_date {
                *active = exception.exception == ExceptionType::Added;
            }
        }

        let mut earliest = std::collections::BinaryHeap::new();
        let mut service_epoch = None;
        for index in indices {
            let stop_time = &self.stop_times[index];
            let trip = trips
                .get(stop_time.trip_id.as_str())
                .ok_or_else(|| ScheduleError::MissingTrip(stop_time.trip_id.clone()))?;
            let active = *services.get(trip.service_id.as_str()).ok_or_else(|| {
                ScheduleError::MissingService {
                    trip_id: trip.trip_id.clone(),
                    service_id: trip.service_id.clone(),
                }
            })?;
            if !active {
                continue;
            }

            // Validate every candidate even when the result is already full.
            let seconds = parse_gtfs_time(&stop_time.departure_time)?;
            let epoch = if let Some(epoch) = service_epoch {
                epoch
            } else {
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
                // GTFS measures from local noon minus twelve hours, which
                // is deliberately not always local midnight on DST days.
                let epoch = noon_utc - Duration::hours(12);
                service_epoch = Some(epoch);
                epoch
            };
            let departure_utc = epoch
                .checked_add_signed(Duration::seconds(seconds))
                .ok_or_else(|| ScheduleError::DepartureOutOfRange {
                    date: service_date,
                    departure_time: stop_time.departure_time.clone(),
                })?;
            let candidate = (
                departure_utc,
                stop_time.stop_sequence,
                trip.trip_id.as_str(),
                index,
            );
            // Input index preserves stable order for equal public keys.
            // Keep only the requested winners and clone their fields later.
            if earliest.len() < limit {
                earliest.push(candidate);
            } else if earliest.peek().is_some_and(|latest| candidate < *latest) {
                earliest.pop();
                earliest.push(candidate);
            }
        }

        Ok(earliest
            .into_sorted_vec()
            .into_iter()
            .map(|(departure_utc, _, trip_id, index)| {
                let trip = trips[trip_id];
                let stop_time = &self.stop_times[index];
                Departure {
                    trip_id: trip.trip_id.clone(),
                    route_id: trip.route_id.clone(),
                    headsign: trip.headsign.clone(),
                    stop_id: stop_time.stop_id.clone(),
                    service_date,
                    scheduled_time: stop_time.departure_time.clone(),
                    departure_utc,
                }
            })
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
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    #![allow(clippy::expect_used)]

    use chrono::NaiveDate;
    use chrono_tz::America::Los_Angeles;

    use super::{
        CalendarDate, ExceptionType, GtfsFeedLimits, GtfsParseError, Schedule, ScheduleError,
        ServiceCalendar, StopTime, Trip, parse_gtfs_tables,
    };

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
    fn bounded_selection_preserves_time_sequence_trip_and_input_ties() {
        let mut schedule = synthetic_gtfs_feed_with_holiday_and_dst();
        schedule.stop_times = vec![
            stop_time("holiday-4", "stop-a", "09:00:00", 1),
            stop_time("holiday-2", "stop-a", "07:05:00", 1),
            stop_time("holiday-1", "stop-a", "07:05:00", 2),
            stop_time("holiday-1", "stop-a", "7:05:00", 2),
            stop_time("holiday-1", "stop-a", "07:05:00", 1),
            stop_time("holiday-3", "stop-a", "06:00:00", 4),
        ];
        let service_day = date("2024-07-04");
        let expected = [
            ("holiday-3", "06:00:00"),
            ("holiday-1", "07:05:00"),
            ("holiday-2", "07:05:00"),
            ("holiday-1", "07:05:00"),
            ("holiday-1", "7:05:00"),
            ("holiday-4", "09:00:00"),
        ];
        for limit in [0, 1, 4, expected.len(), usize::MAX] {
            let rows = schedule
                .next_departures("stop-a", service_day, limit)
                .unwrap();
            let actual: Vec<_> = rows
                .iter()
                .map(|row| (row.trip_id.as_str(), row.scheduled_time.as_str()))
                .collect();
            assert_eq!(actual, expected[..limit.min(expected.len())]);
        }
    }

    #[test]
    fn a_full_departure_limit_does_not_hide_a_late_input_error() {
        let mut schedule = synthetic_gtfs_feed_with_holiday_and_dst();
        schedule
            .stop_times
            .push(stop_time("holiday-1", "stop-a", "bad-time", 99));
        assert!(matches!(
            schedule.next_departures("stop-a", date("2024-07-04"), 1),
            Err(ScheduleError::InvalidDepartureTime(time)) if time == "bad-time"
        ));
    }

    // Oracle: NaiveDate::MAX plus a 999-hour GTFS offset is beyond
    // Chrono's representable range, so the query must return the typed
    // error rather than panic in DateTime + TimeDelta.
    #[test]
    fn max_date_extended_hour_departure_returns_error_instead_of_panicking() {
        let max = NaiveDate::MAX;
        let schedule = Schedule {
            agency_timezone: Los_Angeles,
            calendars: vec![ServiceCalendar {
                service_id: "max".into(),
                start_date: max,
                end_date: max,
                weekdays: [true; 7],
            }],
            calendar_dates: vec![],
            trips: vec![trip("max-1", "max")],
            stop_times: vec![stop_time("max-1", "stop-a", "999:00:00", 1)],
        };
        assert!(matches!(
            schedule.next_departures("stop-a", max, 1),
            Err(ScheduleError::DepartureOutOfRange { date, departure_time })
                if date == max && departure_time == "999:00:00"
        ));
    }

    #[test]
    fn reusable_stop_index_matches_one_shot_queries_and_preserves_input_errors() {
        let mut schedule = synthetic_gtfs_feed_with_holiday_and_dst();
        schedule
            .stop_times
            .push(stop_time("missing-trip", "broken", "08:00:00", 1));
        let index = schedule.indexed();
        for (stop, day) in [
            ("stop-a", "2024-07-03"),
            ("stop-a", "2024-07-04"),
            ("stop-dst", "2026-03-08"),
            ("unknown-stop", "2024-07-04"),
            ("broken", "2024-07-04"),
        ] {
            for limit in [0, 1, 3, 20] {
                let service_day = date(day);
                assert_eq!(
                    index.next_departures(stop, service_day, limit),
                    schedule.next_departures(stop, service_day, limit),
                );
            }
        }
        assert_eq!(index.by_stop.get("stop-a").unwrap(), &[0, 1, 2, 3, 4]);
        assert_eq!(index.by_stop.get("stop-dst").unwrap(), &[5, 6]);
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
        assert_eq!(
            schedule
                .next_departures("stop-a", date("2024-07-04"), 0)
                .expect("valid date"),
            [] as [crate::gtfs_schedule::Departure; 0]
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

    // Oracle: the synthetic CSV rows below activate one weekday trip on July 3,
    // remove it on July 4, and add three holiday trips at the extended GTFS
    // service-day times 25:10, 25:20 and 25:30.
    fn bounded_gtfs_fixture() -> [&'static [u8]; 4] {
        [
            b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nweekday,1,1,1,1,1,0,0,20240701,20240731\nholiday,0,0,0,0,0,0,0,20240701,20240731\n",
            b"service_id,date,exception_type\nweekday,20240704,2\nholiday,20240704,1\n",
            b"route_id,service_id,trip_id,trip_headsign\nr1,weekday,weekday-trip,Weekday\nr1,holiday,holiday-1,\"Holiday, express\"\nr1,holiday,holiday-2,Holiday\nr1,holiday,holiday-3,Holiday\n",
            b"trip_id,arrival_time,departure_time,stop_id,stop_sequence\nweekday-trip,08:00:00,08:00:00,stop-a,1\nholiday-1,25:10:00,25:10:00,stop-a,1\nholiday-2,25:20:00,25:20:00,stop-a,1\nholiday-3,25:30:00,25:30:00,stop-a,1\n",
        ]
    }

    #[test]
    fn bounded_feed_parser_queries_weekday_and_holiday_exceptions() {
        let [calendar, calendar_dates, trips, stop_times] = bounded_gtfs_fixture();
        let schedule = parse_gtfs_tables(
            Los_Angeles,
            calendar,
            calendar_dates,
            trips,
            stop_times,
            GtfsFeedLimits::default(),
        )
        .expect("bounded synthetic GTFS tables are valid");

        let weekday = schedule
            .next_departures("stop-a", date("2024-07-03"), 3)
            .expect("weekday schedule is valid");
        assert_eq!(weekday.len(), 1);
        assert_eq!(weekday[0].trip_id, "weekday-trip");

        let holiday = schedule
            .next_departures("stop-a", date("2024-07-04"), 3)
            .expect("holiday schedule is valid");
        let oracle = [
            ("holiday-1", "25:10:00"),
            ("holiday-2", "25:20:00"),
            ("holiday-3", "25:30:00"),
        ];
        assert_eq!(
            holiday
                .iter()
                .map(|departure| (
                    departure.trip_id.as_str(),
                    departure.scheduled_time.as_str()
                ))
                .collect::<Vec<_>>(),
            oracle
        );
        assert_eq!(holiday[0].headsign.as_deref(), Some("Holiday, express"));
    }

    #[test]
    fn large_shared_stop_keeps_deterministic_order_after_a_service_removal() {
        let day = date("2024-07-04");
        let mut schedule = Schedule {
            agency_timezone: Los_Angeles,
            calendars: Vec::new(),
            calendar_dates: vec![CalendarDate {
                service_id: "s00000".to_owned(),
                date: day,
                exception: ExceptionType::Removed,
            }],
            trips: Vec::new(),
            stop_times: Vec::new(),
        };
        for seq in (0_u32..10_000).rev() {
            let service = format!("s{seq:05}");
            let id = format!("t{seq:05}");
            schedule.calendars.push(ServiceCalendar {
                service_id: service.clone(),
                start_date: day,
                end_date: day,
                weekdays: [true; 7],
            });
            schedule.trips.push(trip(&id, &service));
            schedule
                .stop_times
                .push(stop_time(&id, "stop-a", "12:00:00", seq + 1));
        }
        let rows = schedule
            .next_departures("stop-a", day, 3)
            .expect("large valid schedule");
        assert_eq!(
            rows.iter().map(|d| d.trip_id.as_str()).collect::<Vec<_>>(),
            vec!["t00001", "t00002", "t00003"]
        );
    }

    #[test]
    fn direct_schedule_keeps_first_definitions_and_last_matching_exception() {
        let day = date("2024-07-04");
        let mut schedule = Schedule {
            agency_timezone: Los_Angeles,
            calendars: vec![
                ServiceCalendar {
                    service_id: "s".into(),
                    start_date: day,
                    end_date: day,
                    weekdays: [true; 7],
                },
                ServiceCalendar {
                    service_id: "s".into(),
                    start_date: day,
                    end_date: day,
                    weekdays: [false; 7],
                },
            ],
            calendar_dates: Vec::new(),
            trips: vec![trip("same", "s"), trip("same", "undefined")],
            stop_times: vec![stop_time("same", "stop-a", "12:00:00", 1)],
        };
        assert_eq!(
            schedule
                .next_departures("stop-a", day, 1)
                .expect("first definitions")
                .len(),
            1
        );
        for exception in [ExceptionType::Added, ExceptionType::Removed] {
            schedule.calendar_dates.push(CalendarDate {
                service_id: "s".into(),
                date: day,
                exception,
            });
        }
        assert_eq!(
            schedule
                .next_departures("stop-a", day, 1)
                .expect("last removal"),
            [] as [crate::gtfs_schedule::Departure; 0]
        );
    }

    #[test]
    fn exception_only_service_is_inactive_on_other_dates_not_missing() {
        let calendar = b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\n";
        let exceptions =
            b"service_id,date,exception_type\nspecial,20240704,1\nspecial,20240705,2\n";
        let trips = b"route_id,service_id,trip_id\nr1,special,one\n";
        let stop_times = b"trip_id,departure_time,stop_id,stop_sequence\none,25:10:00,stop-a,1\n";
        let mut schedule = parse_gtfs_tables(
            Los_Angeles,
            calendar,
            exceptions,
            trips,
            stop_times,
            GtfsFeedLimits::default(),
        )
        .expect("exception-only feed parses");
        let active = schedule
            .next_departures("stop-a", date("2024-07-04"), 3)
            .expect("added service");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].scheduled_time, "25:10:00");
        for day in ["2024-07-03", "2024-07-05", "2024-07-06"] {
            assert_eq!(
                schedule
                    .next_departures("stop-a", date(day), 3)
                    .expect("known service is inactive"),
                [] as [crate::gtfs_schedule::Departure; 0]
            );
        }

        schedule.calendar_dates.clear();
        assert!(matches!(
            schedule.next_departures("stop-a", date("2024-07-04"), 3),
            Err(ScheduleError::MissingService { .. })
        ));
    }

    #[test]
    fn bounded_feed_parser_rejects_malformed_and_over_limit_inputs() {
        let [calendar, calendar_dates, trips, stop_times] = bounded_gtfs_fixture();
        let malformed_calendar = b"service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nweekday,yes,1,1,1,1,0,0,20240701,20240731\n";
        assert!(matches!(
            parse_gtfs_tables(
                Los_Angeles,
                malformed_calendar,
                calendar_dates,
                trips,
                stop_times,
                GtfsFeedLimits::default(),
            ),
            Err(GtfsParseError::InvalidField { column, .. }) if column == "monday"
        ));

        let tiny_limits = GtfsFeedLimits {
            max_total_bytes: 8,
            max_rows_per_table: 1,
        };
        assert!(matches!(
            parse_gtfs_tables(
                Los_Angeles,
                calendar,
                calendar_dates,
                trips,
                stop_times,
                tiny_limits,
            ),
            Err(GtfsParseError::TooManyBytes { max_bytes: 8 })
        ));

        let row_limited = GtfsFeedLimits {
            max_total_bytes: 16_384,
            max_rows_per_table: 1,
        };
        assert!(matches!(
            parse_gtfs_tables(
                Los_Angeles,
                calendar,
                calendar_dates,
                trips,
                stop_times,
                row_limited,
            ),
            Err(GtfsParseError::TooManyRows { max_rows: 1, .. })
        ));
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
