#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_directory::seitan` (Refs #10192).

use std::time::Duration;

use id_directory::seitan::derive::InviteId;
use id_directory::seitan::freshness::{DEFAULT_WINDOW, Freshness};
use id_directory::seitan::token::{ALPHABET, PLUS_INDEX, TOKEN_LEN, Token, TokenError};

#[test]
fn seitan_token_generate_and_parse_roundtrip() {
    let tok = Token::generate();
    let raw = tok.as_str();
    assert_eq!(raw.len(), TOKEN_LEN);
    assert_eq!(raw.as_bytes()[PLUS_INDEX], b'+');
    for (idx, b) in raw.bytes().enumerate() {
        if idx != PLUS_INDEX {
            assert!(ALPHABET.contains(&b));
        }
    }
    let parsed = Token::parse(&format!("  {raw}  ")).expect("trimmed token parses");
    assert_eq!(parsed.as_str(), raw);
}

#[test]
fn seitan_token_parse_rejects_bad_length_plus_position_and_symbol() {
    assert_eq!(Token::parse("short").unwrap_err(), TokenError::Length(5));
    assert_eq!(
        Token::parse("aaaaaaaaaaaaaaaaaa").unwrap_err(),
        TokenError::PlusPosition
    );
    // 'l' is excluded from the unambiguous Seitan alphabet.
    assert_eq!(
        Token::parse("aaaaaa+aaaaaaaaaal").unwrap_err(),
        TokenError::Symbol('l')
    );
}

#[test]
fn seitan_freshness_precedence_and_invite_id_hex_validation() {
    let default_f = Freshness {
        server: None,
        world: None,
        inviter: None,
    };
    assert_eq!(default_f.window(), DEFAULT_WINDOW);

    let inviter_wins = Freshness {
        server: Some(Duration::from_secs(600)),
        world: Some(Duration::from_secs(300)),
        inviter: Some(Duration::from_secs(45)),
    };
    assert_eq!(inviter_wins.window(), Duration::from_secs(45));

    let world_wins = Freshness {
        server: Some(Duration::from_secs(600)),
        world: Some(Duration::from_secs(120)),
        inviter: None,
    };
    assert_eq!(world_wins.window(), Duration::from_secs(120));

    let hex = "00112233445566778899aabbccddee27";
    let id = InviteId::from_hex(hex).expect("32 hex chars parse");
    assert_eq!(id.to_hex(), hex);
    assert!(InviteId::from_hex("too-short").is_none());
}
