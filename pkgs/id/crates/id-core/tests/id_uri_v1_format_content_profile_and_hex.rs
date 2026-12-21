#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::id_uri_format::format_content;
use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn format_content_writes_lowercase_hex_and_rejects_non_raw_blake3_profile() {
    let id = ContentId::new(HashProfile::RawBlake3_256, [0xab; 32]);
    let formatted = format_content("local", "blobs", &id).unwrap();
    let expected = format!(
        "id://local/blobs/v1/content/raw-blake3-256.{}",
        "ab".repeat(32)
    );
    assert_eq!(formatted, expected);
    assert_eq!(parse(&formatted).unwrap().format(), expected);

    let atlas = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0xab; 32]);
    assert_eq!(
        format_content("local", "blobs", &atlas),
        Err(UriParseError::UnsupportedHashProfile)
    );
}
