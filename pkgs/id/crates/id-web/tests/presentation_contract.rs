#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_web::presentation::{
    ASSET_PATH, BUNDLE_HTML_PATH, BUNDLE_PATH, BundleFormat, Pages, content_type, crc32, tar, zip,
    zstd_raw,
};

#[test]
fn presentation_constants_defaults_and_content_types() {
    assert_eq!(ASSET_PATH, "/v1/apps/{app}/assets/{*path}");
    assert_eq!(BUNDLE_PATH, "/v1/apps/{app}/bundle");
    assert_eq!(BUNDLE_HTML_PATH, "/v1/apps/{app}/bundle.html");
    assert_eq!(Pages::default(), Pages::Multi);
    assert_eq!(BundleFormat::default(), BundleFormat::TarZst);

    assert_eq!(content_type("index.html"), "text/html");
    assert_eq!(content_type("app.js"), "text/javascript");
    assert_eq!(
        content_type("data.unknownextxyz"),
        "application/octet-stream"
    );
}

#[test]
fn presentation_crc32_and_archive_encoders() {
    // Standard IEEE 802.3 CRC-32 check vector for "123456789".
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);

    let files = vec![("hello.txt".to_owned(), b"hello world".to_vec())];
    let zip_bytes = zip(&files).expect("encode zip");
    assert!(zip_bytes.starts_with(b"PK\x03\x04"));

    let tar_bytes = tar(&files).expect("encode tar");
    assert_eq!(tar_bytes.len() % 512, 0);
    assert!(!tar_bytes.is_empty());

    let raw = zstd_raw(b"payload");
    assert!(raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]));
}
