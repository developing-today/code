#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::id_uri_parse::{UriTarget, parse};

#[test]
fn v1_content_uri_parses_digest_and_normalizes_scheme_case() {
    let mut digest = [0u8; 32];
    for (i, b) in digest.iter_mut().enumerate() {
        *b = u8::try_from(i).unwrap();
    }
    let hex_digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let canonical = format!("id://local/blobs/v1/content/raw-blake3-256.{hex_digest}");
    let upper_scheme = format!("ID://local/blobs/v1/content/raw-blake3-256.{hex_digest}");

    let parsed = parse(&upper_scheme).unwrap();
    assert_eq!(parsed.resolver_hint(), "local");
    assert_eq!(parsed.namespace(), "blobs");
    assert_eq!(
        parsed.target(),
        &UriTarget::Content(ContentId::new(HashProfile::RawBlake3_256, digest))
    );
    assert_eq!(parsed.format(), canonical);
}
