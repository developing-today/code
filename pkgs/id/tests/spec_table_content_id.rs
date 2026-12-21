//! Spec-derived V1 content-ID vectors (#20793).
//!
//! Contract: id-core's id_shape module, "Canonical binary encoding",
//! "Text encoding" and "Profiles" (A-9113.1 and A-9113.2, S3.1–S3.3).
//! Both rows use the same literal digest to isolate the profile tags
//! and text tokens. This table covers serialization and typed profile
//! separation, not hash calculation, resource limits or other shapes.

#![allow(clippy::unwrap_used)]

use id_core::id_shape::{ContentId, HashProfile, Id};

const DIGEST: [u8; 32] = *b"0123456789abcdefghijklmnopqrstuv";

struct Vector {
    profile: HashProfile,
    text: &'static str,
    binary: &'static [u8; 35],
}

const CASES: [Vector; 2] = [
    Vector {
        profile: HashProfile::RawBlake3_256,
        text: "content/raw-blake3-256.303132333435363738396162636465666768696a6b6c6d6e6f70717273747576",
        binary: b"\x01\x01\x010123456789abcdefghijklmnopqrstuv",
    },
    Vector {
        profile: HashProfile::AtlasChunkSha256Utf8,
        text: "content/atlas-chunk-sha256-utf8.303132333435363738396162636465666768696a6b6c6d6e6f70717273747576",
        binary: b"\x01\x01\x020123456789abcdefghijklmnopqrstuv",
    },
];

#[test]
fn v1_content_id_exact_text_and_binary_vectors() {
    for row in CASES {
        let expected = Id::Content(ContentId::new(row.profile, DIGEST));
        assert_eq!(Id::parse_text(row.text).unwrap(), expected, "{}", row.text);
        assert_eq!(
            Id::parse_bytes(row.binary).unwrap(),
            expected,
            "{}",
            row.text
        );
        assert_eq!(expected.to_text(), row.text);
        assert_eq!(expected.to_bytes().as_slice(), row.binary);
    }
}

#[test]
fn v1_content_id_same_digest_keeps_profiles_separate() {
    let [raw, atlas] = CASES;
    assert_ne!(
        Id::parse_text(raw.text).unwrap(),
        Id::parse_text(atlas.text).unwrap()
    );
    assert_ne!(
        Id::parse_bytes(raw.binary).unwrap(),
        Id::parse_bytes(atlas.binary).unwrap()
    );
}
