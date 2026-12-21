#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;

#[test]
fn uri_tokens_and_display_match_canonical_forms() {
    assert_eq!(ArrayAddress::empty().to_uri_tokens(), "");
    assert_eq!(ArrayAddress::empty().to_string(), "");
    assert_eq!(
        ArrayAddress::from_uri_tokens("").unwrap(),
        ArrayAddress::empty()
    );

    let addr = ArrayAddress::new(vec![
        None,
        Some(Vec::new()),
        Some(b"AZaz09-._~".to_vec()),
        Some(b"a/b c%".to_vec()),
    ]);
    let tokens = addr.to_uri_tokens();
    assert_eq!(tokens, "~/b./b.AZaz09-._~/b.a%2Fb%20c%25");
    assert_eq!(addr.to_string(), tokens);
    assert_eq!(ArrayAddress::from_uri_tokens(&tokens).unwrap(), addr);
}

#[test]
fn from_uri_tokens_accepts_lowercase_percent_hex_and_normalizes_to_uppercase() {
    let parsed = ArrayAddress::from_uri_tokens("b.%0a%ff%2f/~").unwrap();
    assert_eq!(
        parsed,
        ArrayAddress::new(vec![Some(vec![0x0a, 0xff, 0x2f]), None])
    );
    assert_eq!(parsed.to_uri_tokens(), "b.%0A%FF%2F/~");
}

#[test]
fn all_256_byte_values_roundtrip_through_uri_tokens() {
    let all_bytes: Vec<u8> = (0u8..=255u8).collect();
    let addr = ArrayAddress::new(vec![Some(all_bytes)]);
    let tokens = addr.to_uri_tokens();
    let decoded = ArrayAddress::from_uri_tokens(&tokens).unwrap();
    assert_eq!(decoded, addr);
    assert_eq!(decoded.to_uri_tokens(), tokens);
}
