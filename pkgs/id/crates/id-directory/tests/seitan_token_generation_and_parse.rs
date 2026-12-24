#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::seitan::token::{ALPHABET, PLUS_INDEX, TOKEN_LEN, Token, TokenError};

#[test]
fn generated_token_meets_format_and_roundtrips() {
    let token = Token::generate();
    let s = token.as_str();
    assert_eq!(s.len(), TOKEN_LEN);
    assert_eq!(s.as_bytes()[PLUS_INDEX], b'+');
    for (i, b) in s.bytes().enumerate() {
        if i == PLUS_INDEX {
            assert_eq!(b, b'+');
        } else {
            assert!(ALPHABET.contains(&b), "unexpected byte {b} at {i}");
        }
    }
    let parsed = Token::parse(s).unwrap();
    assert_eq!(parsed.as_str(), s);
}

#[test]
fn debug_output_is_redacted() {
    let token = Token::generate();
    let dbg = format!("{token:?}");
    assert!(dbg.contains("redacted"));
    assert!(!dbg.contains(token.as_str()));
}

#[test]
fn parse_rejects_invalid_length_ascii_plus_and_symbol() {
    assert_eq!(Token::parse("short"), Err(TokenError::Length(5)));

    let mut bad_plus = "aaaaaa-aaaaaaaaaaa".to_owned();
    assert_eq!(bad_plus.len(), TOKEN_LEN);
    assert_eq!(Token::parse(&bad_plus), Err(TokenError::PlusPosition));

    bad_plus.replace_range(PLUS_INDEX..=PLUS_INDEX, "+");
    assert!(Token::parse(&bad_plus).is_ok());

    // '0', '1', 'i', 'l', 'o', 't' are excluded from ALPHABET
    let bad_sym = "0aaaaa+aaaaaaaaaaa";
    assert_eq!(Token::parse(bad_sym), Err(TokenError::Symbol('0')));

    // Non-ASCII byte count == TOKEN_LEN (16 ASCII + 1 two-byte UTF-8 char)
    let non_ascii = "aaaaaa+aaaaaaaaaé";
    assert_eq!(non_ascii.len(), TOKEN_LEN);
    assert_eq!(Token::parse(non_ascii), Err(TokenError::NotAscii));
}
