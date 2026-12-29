//! Strict RFC 4180 CSV parsing (code#25267).
//!
//! RFC 4180 registers `text/csv` and fixes the grammar most "CSV"
//! readers only approximate (§2, ABNF in §2's grammar):
//!
//! ```text
//! file      = [header CRLF] record *(CRLF record) [CRLF]
//! record    = field *(COMMA field)
//! field     = escaped / non-escaped
//! escaped   = DQUOTE *(TEXTDATA / COMMA / CR / LF / 2DQUOTE) DQUOTE
//! non-escaped = *TEXTDATA
//! TEXTDATA  = %x20-21 / %x23-2B / %x2D-7E   ; no DQUOTE, no COMMA
//! ```
//!
//! The strict reading this module enforces:
//!
//! * Records are separated by CRLF. A bare CR or LF outside a quoted
//!   field is malformed — inside a quoted field, CR, LF, and CRLF
//!   are data (multi-line fields).
//! * A quoted field's `""` unescapes to one `"`. A `"` anywhere in an
//!   unquoted field, or any character other than COMMA / CRLF / EOF
//!   after a closing quote, is malformed.
//! * Spaces are data: nothing is trimmed, ever (§2.4 — "spaces are
//!   considered part of a field and should not be ignored").
//! * The final record's trailing CRLF is optional (§2.2).
//! * Every record must have the same field count as the first
//!   (§2.4 — "each record should contain the same number of fields").
//!
//! And the MIME side (§3): the media type is `text/csv`, with an
//! optional `header` parameter of `present` or `absent` (default
//! `absent`) saying whether the first record is a header row. When
//! `header=present` is negotiated, [`parse_csv`] surfaces the first
//! record separately as [`CsvDocument::header`]; the field-count
//! rule then binds the data records to the header's width.

/// A parsed CSV document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvDocument {
    /// The first record, when `header=present` was negotiated.
    pub header: Option<Vec<String>>,
    /// The data records (all records, when no header was negotiated).
    pub records: Vec<Vec<String>>,
}

/// Why a document was rejected. `offset` is a byte offset into the
/// input at (or nearest) the offending construct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvError {
    /// A CR outside a quoted field was not followed by LF, or an LF
    /// appeared outside a quoted field without its CR.
    BareLineBreak { offset: usize },
    /// A `"` appeared inside an unquoted field.
    QuoteInUnquotedField { offset: usize },
    /// A quoted field never closed before EOF.
    UnterminatedQuotedField { offset: usize },
    /// Something other than COMMA / CRLF / EOF followed a closing
    /// quote.
    TrailingAfterQuote { offset: usize },
    /// A record's field count differs from the first record's.
    RaggedRecord {
        record_index: usize,
        expected: usize,
        got: usize,
    },
    /// A control character other than CR/LF appeared (TEXTDATA is
    /// printable ASCII in the strict grammar).
    ControlCharacter { offset: usize },
}

impl std::fmt::Display for CsvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CsvError::BareLineBreak { offset } => {
                write!(f, "bare CR or LF outside a quoted field at byte {offset}")
            }
            CsvError::QuoteInUnquotedField { offset } => {
                write!(f, "double quote inside an unquoted field at byte {offset}")
            }
            CsvError::UnterminatedQuotedField { offset } => {
                write!(f, "quoted field starting at byte {offset} never closes")
            }
            CsvError::TrailingAfterQuote { offset } => {
                write!(
                    f,
                    "unexpected character after closing quote at byte {offset}"
                )
            }
            CsvError::RaggedRecord {
                record_index,
                expected,
                got,
            } => write!(
                f,
                "record {record_index} has {got} fields, expected {expected}"
            ),
            CsvError::ControlCharacter { offset } => {
                write!(f, "control character at byte {offset}")
            }
        }
    }
}

impl std::error::Error for CsvError {}

/// Whether the document's first record is a header row — the RFC
/// 4180 §3 `header` parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderPresence {
    Present,
    Absent,
}

/// The negotiated `text/csv` parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CsvMediaType {
    pub header: HeaderPresence,
}

/// Why a media type string was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaTypeError {
    /// Not `text/csv`.
    NotCsv { found: String },
    /// A parameter other than `header` (strict: the registration
    /// defines only `header` and the common `charset`; `charset` is
    /// accepted and ignored — RFC 4180 fixes no encoding, and this
    /// parser takes `&str`).
    UnknownParameter { name: String },
    /// `header` with a value other than `present` / `absent`.
    BadHeaderValue { value: String },
    /// The same parameter given twice.
    DuplicateParameter { name: String },
}

impl std::fmt::Display for MediaTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MediaTypeError::NotCsv { found } => write!(f, "media type {found:?} is not text/csv"),
            MediaTypeError::UnknownParameter { name } => {
                write!(f, "unknown text/csv parameter {name:?}")
            }
            MediaTypeError::BadHeaderValue { value } => {
                write!(f, "header parameter value {value:?} is not present/absent")
            }
            MediaTypeError::DuplicateParameter { name } => {
                write!(f, "parameter {name:?} given twice")
            }
        }
    }
}

impl std::error::Error for MediaTypeError {}

/// Parse a `Content-Type` value for a CSV body: `text/csv` with an
/// optional `header=present|absent` (and an accepted, ignored
/// `charset`). Type, subtype, parameter names, and the header value
/// are case-insensitive per RFC 2045 / RFC 4180 §3.
pub fn parse_csv_media_type(content_type: &str) -> Result<CsvMediaType, MediaTypeError> {
    let mut parts = content_type.split(';');
    let essence = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    if essence != "text/csv" {
        return Err(MediaTypeError::NotCsv { found: essence });
    }
    let mut header = HeaderPresence::Absent;
    let mut seen_header = false;
    let mut seen_charset = false;
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (name, value) = match part.split_once('=') {
            Some((n, v)) => (
                n.trim().to_ascii_lowercase(),
                v.trim().trim_matches('"').to_ascii_lowercase(),
            ),
            None => (part.to_ascii_lowercase(), String::new()),
        };
        match name.as_str() {
            "header" => {
                if seen_header {
                    return Err(MediaTypeError::DuplicateParameter { name });
                }
                seen_header = true;
                header = match value.as_str() {
                    "present" => HeaderPresence::Present,
                    "absent" => HeaderPresence::Absent,
                    _ => return Err(MediaTypeError::BadHeaderValue { value }),
                };
            }
            "charset" => {
                if seen_charset {
                    return Err(MediaTypeError::DuplicateParameter { name });
                }
                seen_charset = true;
            }
            _ => return Err(MediaTypeError::UnknownParameter { name }),
        }
    }
    Ok(CsvMediaType { header })
}

/// Parse `input` as a strict RFC 4180 document. `header` comes from
/// the negotiated media type: with [`HeaderPresence::Present`] the
/// first record is returned as the document's header and the rest as
/// data records.
pub fn parse_csv(input: &str, header: HeaderPresence) -> Result<CsvDocument, CsvError> {
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    let mut records: Vec<Vec<String>> = Vec::new();
    // An empty input is an empty file: zero records (the grammar's
    // [header CRLF] and record list are all optional against an
    // immediately-EOF file in the lenient reading every producer
    // uses; strictness here would reject the empty upload only).
    while pos < bytes.len() {
        let (record, next) = parse_record(bytes, pos, records.len())?;
        records.push(record);
        pos = next;
    }
    if let Some((first, rest)) = records.split_first() {
        let expected = first.len();
        for (index, record) in rest.iter().enumerate() {
            if record.len() != expected {
                return Err(CsvError::RaggedRecord {
                    record_index: index + 1,
                    expected,
                    got: record.len(),
                });
            }
        }
    }
    match header {
        HeaderPresence::Absent => Ok(CsvDocument {
            header: None,
            records,
        }),
        HeaderPresence::Present => {
            let mut iter = records.into_iter();
            let header = iter.next();
            Ok(CsvDocument {
                header,
                records: iter.collect(),
            })
        }
    }
}

/// Parse one record starting at `start`; returns the fields and the
/// offset just past the record's terminating CRLF (or EOF).
fn parse_record(
    bytes: &[u8],
    start: usize,
    _record_index: usize,
) -> Result<(Vec<String>, usize), CsvError> {
    let mut fields = Vec::new();
    let mut pos = start;
    loop {
        let (field, next, end) = parse_field(bytes, pos)?;
        fields.push(field);
        pos = next;
        match end {
            FieldEnd::Comma => continue,
            FieldEnd::RecordBreak => return Ok((fields, pos)),
            FieldEnd::Eof => return Ok((fields, pos)),
        }
    }
}

enum FieldEnd {
    Comma,
    RecordBreak,
    Eof,
}

/// Parse one field starting at `start`; returns its unescaped value,
/// the offset just past the field terminator, and which terminator
/// it was.
fn parse_field(bytes: &[u8], start: usize) -> Result<(String, usize, FieldEnd), CsvError> {
    if start < bytes.len() && bytes[start] == b'"' {
        parse_quoted_field(bytes, start)
    } else {
        parse_bare_field(bytes, start)
    }
}

fn parse_quoted_field(bytes: &[u8], start: usize) -> Result<(String, usize, FieldEnd), CsvError> {
    let mut value = Vec::new();
    let mut pos = start + 1;
    loop {
        if pos >= bytes.len() {
            return Err(CsvError::UnterminatedQuotedField { offset: start });
        }
        match bytes[pos] {
            b'"' => {
                if pos + 1 < bytes.len() && bytes[pos + 1] == b'"' {
                    value.push(b'"');
                    pos += 2;
                } else {
                    // Closing quote: only COMMA, CRLF, or EOF may follow.
                    let after = pos + 1;
                    if after >= bytes.len() {
                        return Ok((finish(value), after, FieldEnd::Eof));
                    }
                    match bytes[after] {
                        b',' => return Ok((finish(value), after + 1, FieldEnd::Comma)),
                        b'\r' => {
                            if after + 1 < bytes.len() && bytes[after + 1] == b'\n' {
                                return Ok((finish(value), after + 2, FieldEnd::RecordBreak));
                            }
                            return Err(CsvError::BareLineBreak { offset: after });
                        }
                        _ => return Err(CsvError::TrailingAfterQuote { offset: after }),
                    }
                }
            }
            // CR, LF, and CRLF inside quotes are data (multi-line
            // fields); other control characters are not TEXTDATA.
            b'\r' | b'\n' => {
                value.push(bytes[pos]);
                pos += 1;
            }
            0x00..=0x1F => return Err(CsvError::ControlCharacter { offset: pos }),
            _ => {
                value.push(bytes[pos]);
                pos += 1;
            }
        }
    }
}

fn parse_bare_field(bytes: &[u8], start: usize) -> Result<(String, usize, FieldEnd), CsvError> {
    let mut value = Vec::new();
    let mut pos = start;
    while pos < bytes.len() {
        match bytes[pos] {
            b',' => return Ok((finish(value), pos + 1, FieldEnd::Comma)),
            b'\r' => {
                if pos + 1 < bytes.len() && bytes[pos + 1] == b'\n' {
                    return Ok((finish(value), pos + 2, FieldEnd::RecordBreak));
                }
                return Err(CsvError::BareLineBreak { offset: pos });
            }
            b'\n' => return Err(CsvError::BareLineBreak { offset: pos }),
            b'"' => return Err(CsvError::QuoteInUnquotedField { offset: pos }),
            0x00..=0x1F => return Err(CsvError::ControlCharacter { offset: pos }),
            _ => {
                value.push(bytes[pos]);
                pos += 1;
            }
        }
    }
    Ok((finish(value), pos, FieldEnd::Eof))
}

/// Field bytes are input bytes minus the quoting structure; the
/// input is a `&str`, and every byte copied here is either ASCII or
/// part of a multi-byte UTF-8 sequence that is never split (commas,
/// quotes, and CR/LF are all ASCII), so the value is valid UTF-8.
fn finish(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}
