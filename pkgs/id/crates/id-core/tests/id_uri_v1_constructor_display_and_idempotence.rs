#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::id_uri_format::format;
use id_core::id_uri_parse::{IdUriV1, UriParseError, UriTarget, parse};

#[test]
fn id_uri_v1_new_format_and_display_are_idempotent() {
    let arr_uri = IdUriV1::new(
        "peer0",
        "docs",
        UriTarget::Array(ArrayAddress::new(vec![Some(b"hello".to_vec()), None])),
    )
    .unwrap();
    let text = format(&arr_uri);
    assert_eq!(text, arr_uri.format());
    assert_eq!(text, arr_uri.to_string());
    assert_eq!(parse(&text).unwrap(), arr_uri);

    let bad_content = IdUriV1::new(
        "peer0",
        "docs",
        UriTarget::Content(ContentId::new(HashProfile::AtlasChunkSha256Utf8, [1u8; 32])),
    );
    assert_eq!(bad_content, Err(UriParseError::UnsupportedHashProfile));
}
