//! RFC 4180 CSV conformance tests (code#25267).
//!
//! Oracle: the RFC 4180 §2 grammar and examples — quoted multi-line
//! fields, doubled-quote unescaping, literal space preservation,
//! the optional trailing CRLF — plus the §3 `text/csv; header=`
//! MIME negotiation.

use idp_provider::csv_rfc4180::{
    CsvError, HeaderPresence, MediaTypeError, parse_csv, parse_csv_media_type,
};

fn doc(input: &str) -> Vec<Vec<String>> {
    parse_csv(input, HeaderPresence::Absent).unwrap().records
}

#[test]
fn simple_records_and_optional_trailing_crlf() {
    let expected = vec![
        vec!["aaa".to_string(), "bbb".to_string(), "ccc".to_string()],
        vec!["zzz".to_string(), "yyy".to_string(), "xxx".to_string()],
    ];
    // RFC 4180 §2.2: the last record's trailing CRLF is optional.
    assert_eq!(doc("aaa,bbb,ccc\r\nzzz,yyy,xxx\r\n"), expected);
    assert_eq!(doc("aaa,bbb,ccc\r\nzzz,yyy,xxx"), expected);
}

#[test]
fn quoted_field_may_contain_crlf_and_commas() {
    // The RFC's multi-line example shape: CRLF inside quotes is data,
    // not a record break.
    let records = doc("\"aaa\",\"b\r\nbb\",\"ccc\"\r\nzzz,yyy,xxx");
    assert_eq!(
        records,
        vec![
            vec!["aaa".to_string(), "b\r\nbb".to_string(), "ccc".to_string()],
            vec!["zzz".to_string(), "yyy".to_string(), "xxx".to_string()],
        ]
    );
    // A bare LF inside quotes is likewise data.
    let records = doc("\"a\nb\",c");
    assert_eq!(
        records,
        vec![vec!["a\nb".to_string(), "c".to_string()]]
    );
}

#[test]
fn doubled_quotes_unescape_to_one_quote() {
    // RFC 4180 §2.7 example.
    let records = doc("\"aaa\",\"b\"\"bb\",\"ccc\"");
    assert_eq!(
        records,
        vec![vec![
            "aaa".to_string(),
            "b\"bb".to_string(),
            "ccc".to_string()
        ]]
    );
    // A field that is only an escaped quote.
    let records = doc("\"\"\"\"");
    assert_eq!(records, vec![vec!["\"".to_string()]]);
    // An empty quoted field.
    let records = doc("\"\",x");
    assert_eq!(records, vec![vec![String::new(), "x".to_string()]]);
}

#[test]
fn spaces_are_preserved_literally() {
    // RFC 4180 §2.4: spaces are part of the field, never trimmed —
    // including around quoted fields' contents.
    let records = doc(" aaa ,ccc ");
    assert_eq!(
        records,
        vec![vec![" aaa ".to_string(), "ccc ".to_string()]]
    );
    let records = doc("\" aaa \",bbb");
    assert_eq!(
        records,
        vec![vec![" aaa ".to_string(), "bbb".to_string()]]
    );
}

#[test]
fn bare_line_breaks_outside_quotes_are_rejected() {
    assert_eq!(
        parse_csv("aaa,bbb\nccc,ddd", HeaderPresence::Absent),
        Err(CsvError::BareLineBreak { offset: 7 })
    );
    assert_eq!(
        parse_csv("aaa,bbb\rccc,ddd", HeaderPresence::Absent),
        Err(CsvError::BareLineBreak { offset: 7 })
    );
}

#[test]
fn malformed_quoting_is_rejected() {
    // Quote inside an unquoted field.
    assert_eq!(
        parse_csv("aa\"a,bbb", HeaderPresence::Absent),
        Err(CsvError::QuoteInUnquotedField { offset: 2 })
    );
    // Unterminated quoted field.
    assert_eq!(
        parse_csv("\"aaa,bbb", HeaderPresence::Absent),
        Err(CsvError::UnterminatedQuotedField { offset: 0 })
    );
    // Junk after a closing quote.
    assert_eq!(
        parse_csv("\"aaa\"x,bbb", HeaderPresence::Absent),
        Err(CsvError::TrailingAfterQuote { offset: 5 })
    );
}

#[test]
fn ragged_records_are_rejected() {
    assert_eq!(
        parse_csv("aaa,bbb,ccc\r\nzzz,yyy", HeaderPresence::Absent),
        Err(CsvError::RaggedRecord {
            record_index: 1,
            expected: 3,
            got: 2
        })
    );
}

#[test]
fn empty_input_and_empty_fields() {
    assert_eq!(doc(""), Vec::<Vec<String>>::new());
    assert_eq!(
        doc(",,"),
        vec![vec![String::new(), String::new(), String::new()]]
    );
    assert_eq!(doc("aaa,"), vec![vec!["aaa".to_string(), String::new()]]);
}

#[test]
fn header_present_splits_the_first_record() {
    let parsed =
        parse_csv("name,age\r\nada,36\r\ngrace,85", HeaderPresence::Present).unwrap();
    assert_eq!(
        parsed.header,
        Some(vec!["name".to_string(), "age".to_string()])
    );
    assert_eq!(
        parsed.records,
        vec![
            vec!["ada".to_string(), "36".to_string()],
            vec!["grace".to_string(), "85".to_string()],
        ]
    );
    // Without negotiation the header row is just a record.
    let parsed = parse_csv("name,age\r\nada,36", HeaderPresence::Absent).unwrap();
    assert_eq!(parsed.header, None);
    assert_eq!(parsed.records.len(), 2);
}

#[test]
fn media_type_negotiation() {
    // Default: header absent.
    assert_eq!(
        parse_csv_media_type("text/csv").unwrap().header,
        HeaderPresence::Absent
    );
    assert_eq!(
        parse_csv_media_type("text/csv; header=present").unwrap().header,
        HeaderPresence::Present
    );
    // Case-insensitive essence and values; charset accepted.
    assert_eq!(
        parse_csv_media_type("Text/CSV; charset=utf-8; header=PRESENT")
            .unwrap()
            .header,
        HeaderPresence::Present
    );
    assert_eq!(
        parse_csv_media_type("text/csv; header=absent").unwrap().header,
        HeaderPresence::Absent
    );
    // Not CSV at all.
    assert_eq!(
        parse_csv_media_type("text/plain"),
        Err(MediaTypeError::NotCsv {
            found: "text/plain".to_string()
        })
    );
    // A header value the registration does not define.
    assert_eq!(
        parse_csv_media_type("text/csv; header=maybe"),
        Err(MediaTypeError::BadHeaderValue {
            value: "maybe".to_string()
        })
    );
    // Unknown and duplicate parameters are rejected.
    assert_eq!(
        parse_csv_media_type("text/csv; boundary=x"),
        Err(MediaTypeError::UnknownParameter {
            name: "boundary".to_string()
        })
    );
    assert_eq!(
        parse_csv_media_type("text/csv; header=present; header=absent"),
        Err(MediaTypeError::DuplicateParameter {
            name: "header".to_string()
        })
    );
}

#[test]
fn negotiated_header_drives_the_parse() {
    // End to end: the media type decides whether record 1 is data.
    let media = parse_csv_media_type("text/csv; header=present").unwrap();
    let parsed = parse_csv("a,b\r\n1,2", media.header).unwrap();
    assert_eq!(parsed.header.as_ref().unwrap().len(), 2);
    assert_eq!(parsed.records, vec![vec!["1".to_string(), "2".to_string()]]);
}
