//! Tests for the RFC 4180 CSV parser (code#25267).
//!
//! Named oracles: the RFC 4180 §2 grammar and its §2.6/§2.7
//! examples (quoted fields, embedded CRLF, doubled quotes), the
//! §2.4 space-preservation and same-field-count rules, the §2.2
//! optional final CRLF, and the §3 `text/csv` MIME negotiation
//! (`header=present` / `header=absent`, default absent).

use idp_provider::csv_rfc4180::{
    parse_content_type, parse_records, parse_table, CsvError, HeaderParam,
};

// ---- §2.7 examples ---------------------------------------------------

#[test]
fn rfc_example_simple_rows() {
    // RFC 4180 §2.7-adjacent shape: plain comma-separated records.
    let records = parse_records("aaa,bbb,ccc\r\nzzz,yyy,xxx\r\n").expect("parses");
    assert_eq!(
        records,
        vec![vec!["aaa", "bbb", "ccc"], vec!["zzz", "yyy", "xxx"],]
    );
}

#[test]
fn quoted_field_with_embedded_comma() {
    let records = parse_records("\"aaa\",\"bbb\",\"ccc\"\r\n").expect("parses");
    assert_eq!(records, vec![vec!["aaa", "bbb", "ccc"]]);
    let records = parse_records("\"a,a\",b\r\n").expect("parses");
    assert_eq!(records, vec![vec!["a,a", "b"]]);
}

// ---- Track C169: multi-line quoted fields ----------------------------

#[test]
fn quoted_crlf_is_preserved_verbatim() {
    // A CRLF inside quotes is field content, not a record break,
    // and it survives byte-for-byte.
    let records = parse_records("\"aaa\",\"bb\r\nb\",\"ccc\"\r\nzzz,yyy,xxx\r\n").expect("parses");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0], vec!["aaa", "bb\r\nb", "ccc"]);
    assert_eq!(records[1], vec!["zzz", "yyy", "xxx"]);
}

#[test]
fn quoted_bare_lf_inside_quotes_is_content() {
    // CR and LF are both TEXTDATA-class inside an escaped field.
    let records = parse_records("\"a\nb\",c\r\n").expect("parses");
    assert_eq!(records, vec![vec!["a\nb", "c"]]);
}

// ---- Track C170: doubled quotes ---------------------------------------

#[test]
fn doubled_quotes_unescape_to_one_quote() {
    // RFC 4180 §2.7: "aaa","b""bb","ccc"
    let records = parse_records("\"aaa\",\"b\"\"bb\",\"ccc\"\r\n").expect("parses");
    assert_eq!(records, vec![vec!["aaa", "b\"bb", "ccc"]]);
}

#[test]
fn field_that_is_only_a_quote() {
    let records = parse_records("\"\"\"\"\r\n").expect("parses");
    assert_eq!(records, vec![vec!["\""]]);
}

#[test]
fn empty_quoted_and_unquoted_fields() {
    let records = parse_records("\"\",,x\r\n").expect("parses");
    assert_eq!(records, vec![vec!["", "", "x"]]);
}

// ---- Track C171: spaces, trailing CRLF, MIME header -------------------

#[test]
fn spaces_are_preserved_not_trimmed() {
    // §2.4: "Spaces are considered part of a field and should not
    // be ignored."
    let records = parse_records("aaa, bbb ,  ccc  \r\n").expect("parses");
    assert_eq!(records, vec![vec!["aaa", " bbb ", "  ccc  "]]);
    let records = parse_records("\" aaa \",bbb\r\n").expect("parses");
    assert_eq!(records, vec![vec![" aaa ", "bbb"]]);
}

#[test]
fn trailing_crlf_is_optional() {
    // §2.2: "The last record in the file may or may not have an
    // ending line break (assumed CRLF)."
    let with = parse_records("aaa,bbb\r\nccc,ddd\r\n").expect("parses");
    let without = parse_records("aaa,bbb\r\nccc,ddd").expect("parses");
    assert_eq!(with, without);
    assert_eq!(with.len(), 2);
}

#[test]
fn empty_input_is_zero_records() {
    assert_eq!(parse_records("").expect("parses").len(), 0);
}

#[test]
fn header_present_splits_first_record() {
    let ct = parse_content_type("text/csv; header=present").expect("negotiates");
    assert_eq!(ct.header, HeaderParam::Present);
    let table = parse_table("name,age\r\nada,36\r\ngrace,85\r\n", ct.header).expect("parses");
    assert_eq!(
        table.header.as_deref(),
        Some(&["name".to_string(), "age".to_string()][..])
    );
    assert_eq!(table.records.len(), 2);
    assert_eq!(table.records[0], vec!["ada", "36"]);
}

#[test]
fn header_absent_is_the_default() {
    // §3: the header parameter defaults to "absent" when omitted.
    let ct = parse_content_type("text/csv").expect("negotiates");
    assert_eq!(ct.header, HeaderParam::Absent);
    let table = parse_table("name,age\r\nada,36\r\n", ct.header).expect("parses");
    assert_eq!(table.header, None);
    assert_eq!(table.records.len(), 2);
}

#[test]
fn header_absent_explicit_and_charset_ignored() {
    let ct = parse_content_type("text/csv; charset=utf-8; header=absent").expect("negotiates");
    assert_eq!(ct.header, HeaderParam::Absent);
}

#[test]
fn content_type_rejections() {
    assert!(matches!(
        parse_content_type("text/plain"),
        Err(CsvError::ContentType(_))
    ));
    assert!(matches!(
        parse_content_type("text/csv; header=sometimes"),
        Err(CsvError::ContentType(_))
    ));
    assert!(matches!(
        parse_content_type("text/csv; header=present; header=absent"),
        Err(CsvError::ContentType(_))
    ));
    // Media type matching is case-insensitive (MIME), and a quoted
    // parameter value is accepted.
    let ct = parse_content_type("Text/CSV; header=\"present\"").expect("negotiates");
    assert_eq!(ct.header, HeaderParam::Present);
}

// ---- Strictness negatives ----------------------------------------------

#[test]
fn bare_lf_and_bare_cr_are_errors() {
    assert!(matches!(
        parse_records("aaa,bbb\nccc,ddd\r\n"),
        Err(CsvError::BareLineFeed { .. })
    ));
    assert!(matches!(
        parse_records("aaa,bbb\rccc,ddd\r\n"),
        Err(CsvError::BareCarriageReturn { .. })
    ));
}

#[test]
fn unterminated_quote_is_an_error() {
    assert!(matches!(
        parse_records("\"aaa,bbb\r\n"),
        Err(CsvError::UnterminatedQuote { .. })
    ));
}

#[test]
fn quote_in_unquoted_field_is_an_error() {
    assert!(matches!(
        parse_records("aa\"a,bbb\r\n"),
        Err(CsvError::QuoteInUnquotedField { .. })
    ));
}

#[test]
fn trailing_characters_after_closing_quote_are_an_error() {
    assert!(matches!(
        parse_records("\"aaa\"x,bbb\r\n"),
        Err(CsvError::TrailingAfterQuote { .. })
    ));
}

#[test]
fn ragged_records_are_an_error() {
    // §2.4: every record carries the same number of fields.
    assert!(matches!(
        parse_records("aaa,bbb\r\nccc\r\n"),
        Err(CsvError::FieldCount {
            record: 2,
            expected: 2,
            found: 1
        })
    ));
}
