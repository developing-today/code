#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_session::{
    INVITE_DEFAULT_SECS, INVITE_MAX_SECS, MAX_ADMIN_TOKEN_BYTES, MAX_FRAME_BYTES,
    MAX_WORLD_MODULE_BYTES, MAX_WORLD_MODULE_CHUNK_BYTES, check_invite_bounds, decode_hex,
    encode_hex, secret_eq,
};

#[test]
fn invite_bounds_accepts_valid_and_rejects_zero_or_over_max() {
    assert!(INVITE_DEFAULT_SECS <= INVITE_MAX_SECS);
    assert!(MAX_FRAME_BYTES > 0);
    assert!(MAX_WORLD_MODULE_BYTES > MAX_WORLD_MODULE_CHUNK_BYTES);
    assert!(MAX_ADMIN_TOKEN_BYTES > 0);

    assert!(check_invite_bounds(None, None).is_ok());
    assert!(check_invite_bounds(Some(1), Some(1)).is_ok());
    assert!(check_invite_bounds(Some(INVITE_MAX_SECS), Some(5)).is_ok());
    assert!(check_invite_bounds(Some(0), Some(1)).is_err());
    assert!(check_invite_bounds(Some(INVITE_MAX_SECS + 1), Some(1)).is_err());
    assert!(check_invite_bounds(Some(60), Some(0)).is_err());
}

#[test]
fn session_hex_codec_and_secret_eq_behave_consistently() {
    let raw = [0x01_u8, 0x23, 0xab, 0xff];
    let hex = encode_hex(&raw);
    assert_eq!(hex, "0123abff");
    assert_eq!(decode_hex(&hex).unwrap(), raw);
    assert!(decode_hex("zz").is_none());
    assert!(decode_hex("abc").is_none());

    assert!(secret_eq(b"tok-123", b"tok-123"));
    assert!(!secret_eq(b"tok-123", b"tok-124"));
    assert!(!secret_eq(b"tok-123", b"tok-12"));
}
