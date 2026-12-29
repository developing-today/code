#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::jwt::base64url;

#[test]
fn base64url_encodes_without_padding_and_uses_url_safe_alphabet() {
    assert_eq!(base64url(b""), "");
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");

    let encoded = base64url(&[0xfb, 0xff, 0xfe]);
    assert!(!encoded.contains('+'));
    assert!(!encoded.contains('/'));
    assert!(!encoded.contains('='));
}
