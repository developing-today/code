//! RFC 4180 `text/csv` parsing, strict (code#25267).
//!
//! RFC 4180 §2 defines the common CSV format as an ABNF grammar:
//!
//! ```text
//! file      = [header CRLF] *(record CRLF) [record]
//! record    = field *(COMMA field)
//! field     = escaped / non-escaped
//! escaped   = DQUOTE *(TEXTDATA / COMMA / CR / LF / 2DQUOTE) DQUOTE
//! non-escaped = *TEXTDATA
//! ```
//!
//! This module implements that grammar strictly, because the
//! conformance suite it serves exists to pin the places lenient
//! parsers diverge:
//!
//! * Records are separated by CRLF. A bare CR or LF outside a
//!   quoted field is an error, never a separator.
//! * A quoted field may contain commas, CR, and LF verbatim — a
//!   multi-line field keeps its embedded CRLF byte-for-byte.
//! * `""` inside a quoted field unescapes to one literal `"`.
//! * Spaces are part of a field (§2.4: "Spaces are considered part
//!   of a field and should not be ignored") — nothing is trimmed.
//! * The final record's trailing CRLF is optional (§2.2).
//! * Every record carries the same number of fields (§2.4).
//!
//! The `header` parameter of the `text/csv` MIME type (§3) is
//! negotiated by [`parse_content_type`]: `header=present` means the
//! first record is a header row, `header=absent` (the default when
//! the parameter is omitted) means it is data.

use std::fmt;

/// The `header` parameter of a `text/csv` content type (RFC 4180 §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderParam {
    /// The first record is a header row (`header=present`).
    Present,
    /// The first record is data (`header=absent`, the default).
    Absent,
}

/// A parsed `text/csv` content type: the media type plus its
/// negotiated `header` parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvContentType {
    pub header: HeaderParam,
}

/// Negotiate a `Content-Type` value for a CSV body.
///
/// Accepts `text/csv` (media type case-insensitive, per MIME) with
/// an optional `header=present` / `header=absent` parameter; other
/// parameters (e.g. `charset`) are ignored. Anything else — a
/// different media type, an unknown `header` value, a repeated
/// `header` parameter — is an error: guessing here would silently
/// reinterpret the first record.
///
/// # Errors
///
/// Returns [`CsvError::ContentType`] describing the rejection.
pub fn parse_content_type(value: &str) -> Result<CsvContentType, CsvError> {
    let mut parts = value.split(';');
    let media = parts.next().unwrap_or("").trim();
    if !media.eq_ignore_ascii_case("text/csv") {
        return Err(CsvError::ContentType(format!(
            "media type is not text/csv: {media:?}"
        )));
    }
    let mut header = HeaderParam::Absent;
    let mut seen_header = false;
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((name, val)) = part.split_once('=') else {
            return Err(CsvError::ContentType(format!(
                "malformed parameter: {part:?}"
            )));
        };
        if name.trim().eq_ignore_ascii_case("header") {
            if seen_header {
                return Err(CsvError::ContentType(
                    "duplicate header parameter".to_owned(),
                ));
            }
            seen_header = true;
            let val = val.trim().trim_matches('"');
            header = match val.to_ascii_lowercase().as_str() {
                "present" => HeaderParam::Present,
                "absent" => HeaderParam::Absent,
                other => {
                    return Err(CsvError::ContentType(format!(
                        "unknown header parameter value: {other:?}"
                    )));
                }
            };
        }
    }
    Ok(CsvContentType { header })
}

/// A parsed CSV document split by the negotiated header parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvTable {
    /// The header row, when the content type said `header=present`.
    pub header: Option<Vec<String>>,
    /// The data records, in file order.
    pub records: Vec<Vec<String>>,
}

/// Parse `input` under the negotiated `header` parameter.
///
/// # Errors
///
/// Returns [`CsvError`] on any grammar violation (see the module
/// docs for the strictness rules).
pub fn parse_table(input: &str, header: HeaderParam) -> Result<CsvTable, CsvError> {
    let mut records = parse_records(input)?;
    let header_row = match header {
        HeaderParam::Present => {
            if records.is_empty() {
                None
            } else {
                Some(records.remove(0))
            }
        }
        HeaderParam::Absent => None,
    };
    Ok(CsvTable {
        header: header_row,
        records,
    })
}

/// Parse `input` as a bare list of records (no header semantics).
///
/// # Errors
///
/// Returns [`CsvError`] on any grammar violation.
pub fn parse_records(input: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let bytes = input.as_bytes();
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let (record, next) = parse_record(input, pos)?;
        records.push(record);
        pos = next;
    }
    // §2.4: "Each record should contain the same number of fields
    // throughout the file." Strict mode enforces it.
    if let Some(first) = records.first() {
        for (idx, record) in records.iter().enumerate() {
            if record.len() != first.len() {
                return Err(CsvError::FieldCount {
                    record: idx + 1,
                    expected: first.len(),
                    found: record.len(),
                });
            }
        }
    }
    Ok(records)
}

/// Parse one record starting at byte `pos`; returns the fields and
/// the offset just past the record's CRLF (or end of input).
fn parse_record(input: &str, mut pos: usize) -> Result<(Vec<String>, usize), CsvError> {
    let mut fields = Vec::new();
    loop {
        let (field, next, end) = parse_field(input, pos)?;
        fields.push(field);
        match end {
            // `next` points at the delimiter; consume it.
            FieldEnd::Comma => pos = next + 1,
            FieldEnd::Crlf => return Ok((fields, next + 2)),
            FieldEnd::Eof => return Ok((fields, next)),
            FieldEnd::BareCr => return Err(CsvError::BareCarriageReturn { offset: next }),
            FieldEnd::BareLf => return Err(CsvError::BareLineFeed { offset: next }),
        }
    }
}

enum FieldEnd {
    Comma,
    Crlf,
    Eof,
    BareCr,
    BareLf,
}

/// Parse one field starting at byte `pos`. Returns the field text,
/// the offset of the delimiter that ended it, and which delimiter
/// that was.
fn parse_field(input: &str, pos: usize) -> Result<(String, usize, FieldEnd), CsvError> {
    let bytes = input.as_bytes();
    if pos < bytes.len() && bytes[pos] == b'"' {
        // escaped = DQUOTE *(TEXTDATA / COMMA / CR / LF / 2DQUOTE) DQUOTE
        let mut out = String::new();
        let mut i = pos + 1;
        loop {
            if i >= bytes.len() {
                return Err(CsvError::UnterminatedQuote { offset: pos });
            }
            match bytes[i] {
                b'"' => {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                        out.push('"');
                        i += 2;
                    } else {
                        // Closing quote: only COMMA, CRLF, or EOF
                        // may follow.
                        let after = i + 1;
                        if after < bytes.len() && !matches!(bytes[after], b',' | b'\r' | b'\n') {
                            return Err(CsvError::TrailingAfterQuote { offset: after });
                        }
                        return Ok((out, after, classify_end(bytes, after)));
                    }
                }
                b => {
                    // TEXTDATA / COMMA / CR / LF verbatim. Input is
                    // &str, so copy whole UTF-8 chars.
                    let ch_len = utf8_len(b);
                    out.push_str(&input[i..i + ch_len]);
                    i += ch_len;
                }
            }
        }
    }
    // non-escaped = *TEXTDATA — ends at COMMA, CR, LF, or EOF; a
    // DQUOTE anywhere in it is outside the grammar.
    let mut i = pos;
    while i < bytes.len() {
        match bytes[i] {
            b',' | b'\r' | b'\n' => break,
            b'"' => return Err(CsvError::QuoteInUnquotedField { offset: i }),
            b => i += utf8_len(b),
        }
    }
    Ok((input[pos..i].to_owned(), i, classify_end(bytes, i)))
}

/// Classify the delimiter at byte `pos` (the offset a field ended
/// at). CRLF is reported as one delimiter; the caller advances past
/// both bytes.
fn classify_end(bytes: &[u8], pos: usize) -> FieldEnd {
    if pos >= bytes.len() {
        return FieldEnd::Eof;
    }
    match bytes[pos] {
        b',' => FieldEnd::Comma,
        b'\r' => {
            if pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
                FieldEnd::Crlf
            } else {
                FieldEnd::BareCr
            }
        }
        _ => FieldEnd::BareLf,
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// Why a CSV input or content type was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CsvError {
    /// The content type is not `text/csv` or its `header`
    /// parameter is malformed.
    ContentType(String),
    /// A quoted field never closed before end of input.
    UnterminatedQuote { offset: usize },
    /// A `"` appeared inside an unquoted field.
    QuoteInUnquotedField { offset: usize },
    /// A CR not followed by LF outside a quoted field.
    BareCarriageReturn { offset: usize },
    /// An LF not preceded by CR outside a quoted field.
    BareLineFeed { offset: usize },
    /// A character other than COMMA / CRLF / EOF followed a
    /// closing quote.
    TrailingAfterQuote { offset: usize },
    /// Records disagree on field count (RFC 4180 §2.4).
    FieldCount {
        record: usize,
        expected: usize,
        found: usize,
    },
}

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContentType(msg) => write!(f, "csv content type: {msg}"),
            Self::UnterminatedQuote { offset } => {
                write!(f, "unterminated quoted field at byte {offset}")
            }
            Self::QuoteInUnquotedField { offset } => {
                write!(f, "quote inside unquoted field at byte {offset}")
            }
            Self::BareCarriageReturn { offset } => {
                write!(f, "bare CR at byte {offset} (records end with CRLF)")
            }
            Self::BareLineFeed { offset } => {
                write!(f, "bare LF at byte {offset} (records end with CRLF)")
            }
            Self::TrailingAfterQuote { offset } => {
                write!(
                    f,
                    "unexpected character after closing quote at byte {offset}"
                )
            }
            Self::FieldCount {
                record,
                expected,
                found,
            } => write!(f, "record {record} has {found} fields, expected {expected}"),
        }
    }
}

impl std::error::Error for CsvError {}
