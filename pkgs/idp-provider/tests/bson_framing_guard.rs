use idp_provider::bson_framing_guard::{
    BsonError, BsonTemporal, TYPE_DATETIME, TYPE_STRING, TYPE_TIMESTAMP, decode_temporal,
    is_temporal_type, parse_bson_string,
};

fn frame(s: &str) -> Vec<u8> {
    let mut v = ((s.len() + 1) as i32).to_le_bytes().to_vec();
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    v
}

#[test]
fn valid_string_round_trips() {
    assert_eq!(parse_bson_string(&frame("hello")), Ok("hello"));
    assert_eq!(parse_bson_string(&frame("")), Ok(""));
    assert_eq!(parse_bson_string(&frame("héllo")), Ok("héllo"));
}

#[test]
fn too_short_and_nonpositive_lengths_rejected() {
    assert_eq!(parse_bson_string(&[1, 0, 0]), Err(BsonError::TooShort));
    let mut zero = 0i32.to_le_bytes().to_vec();
    zero.push(0);
    assert_eq!(parse_bson_string(&zero), Err(BsonError::LengthTooSmall));
    let mut neg = (-3i32).to_le_bytes().to_vec();
    neg.extend_from_slice(b"ab\0");
    assert_eq!(parse_bson_string(&neg), Err(BsonError::LengthTooSmall));
}

#[test]
fn length_mismatch_rejected_both_ways() {
    let mut long = frame("abc");
    long.push(b'x');
    assert_eq!(parse_bson_string(&long), Err(BsonError::LengthMismatch));
    let short = frame("abcdef")[..6].to_vec();
    assert_eq!(parse_bson_string(&short), Err(BsonError::LengthMismatch));
}

#[test]
fn missing_terminator_and_interior_nul_rejected() {
    let mut no_term = frame("abc");
    let n = no_term.len();
    no_term[n - 1] = b'!';
    assert_eq!(
        parse_bson_string(&no_term),
        Err(BsonError::MissingTerminator)
    );
    let mut interior = (4i32).to_le_bytes().to_vec();
    interior.extend_from_slice(b"a\0b\0");
    assert_eq!(parse_bson_string(&interior), Err(BsonError::InteriorNul));
}

#[test]
fn invalid_utf8_rejected() {
    let mut v = 3i32.to_le_bytes().to_vec();
    v.extend_from_slice(&[0xFF, 0xFE, 0x00]);
    assert_eq!(parse_bson_string(&v), Err(BsonError::InvalidUtf8));
}

#[test]
fn date_decodes_as_signed_epoch_millis() {
    let payload = (-1i64).to_le_bytes();
    assert_eq!(
        decode_temporal(TYPE_DATETIME, &payload),
        Ok(BsonTemporal::Date { epoch_ms: -1 })
    );
}

#[test]
fn timestamp_decodes_as_seconds_plus_increment() {
    let raw: u64 = ((1_700_000_000u64) << 32) | 42;
    assert_eq!(
        decode_temporal(TYPE_TIMESTAMP, &raw.to_le_bytes()),
        Ok(BsonTemporal::Timestamp {
            seconds: 1_700_000_000,
            increment: 42
        })
    );
}

#[test]
fn same_bytes_are_not_interchangeable_between_date_and_timestamp() {
    let raw: u64 = ((1_700_000_000u64) << 32) | 42;
    let as_date = decode_temporal(TYPE_DATETIME, &raw.to_le_bytes()).unwrap();
    let as_ts = decode_temporal(TYPE_TIMESTAMP, &raw.to_le_bytes()).unwrap();
    assert_ne!(as_date, as_ts);
    assert_eq!(
        decode_temporal(TYPE_STRING, &raw.to_le_bytes()),
        Err(BsonError::UnknownTemporalType)
    );
    assert!(is_temporal_type(TYPE_DATETIME) && is_temporal_type(TYPE_TIMESTAMP));
    assert!(!is_temporal_type(TYPE_STRING));
}
