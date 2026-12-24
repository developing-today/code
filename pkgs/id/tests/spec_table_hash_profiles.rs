//! Spec-derived test table: `HashProfile` tokens/digests and `ProfileDispatch`
//! streaming verification, UTF-8 chunking, policy exclusion, and byte budgets.
//!
//! Workstream: #20793 (Epic #20785; Refs #10192).
//! Source contract:
//! - `pkgs/id/crates/id-core/src/id_shape.rs:160-235`
//! - `pkgs/id/crates/id-core/src/hash_profile.rs:7-24, 130-180, 238-356`
//!
//! Coverage statement:
//! - Covered: `HashProfile::from_token` exact bijection, known-answer digests for
//!   `raw-blake3-256` and `atlas-chunk-sha256-utf8`, cross-profile non-interchangeability,
//!   incremental UTF-8 chunk-boundary handling, `ProfileDispatch` policy exclusion before read,
//!   and `max_content_bytes` exact boundary.
//! - Not covered: I/O `Interrupted` retry loop on custom `Read` error injectors.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{self, Read};

use id_core::hash_profile::{ProfileDispatch, Verified};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

fn hex_to_32(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64);
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().chunks_exact(2).enumerate() {
        let s = std::str::from_utf8(chunk).unwrap();
        out[i] = u8::from_str_radix(s, 16).unwrap();
    }
    out
}

/// Reader that yields at most `step` bytes per `read` call to exercise chunk-split UTF-8.
struct ChunkedReader<'a> {
    data: &'a [u8],
    pos: usize,
    step: usize,
}

impl<'a> Read for ChunkedReader<'a> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = self.data.len() - self.pos;
        if remaining == 0 {
            return Ok(0);
        }
        let n = remaining.min(self.step).min(buf.len());
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Reader that panics if `read` is ever called — verifies profile exclusion happens before reading.
struct PanicReader;

impl Read for PanicReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        panic!("ProfileDispatch must reject excluded profile before touching stream");
    }
}

#[test]
fn spec_table_hash_profile_token_bijection_and_known_digests() {
    // Exact token parsing table (id_shape.rs:183-196).
    let token_rows: [(&str, Option<HashProfile>); 7] = [
        ("raw-blake3-256", Some(HashProfile::RawBlake3_256)),
        (
            "atlas-chunk-sha256-utf8",
            Some(HashProfile::AtlasChunkSha256Utf8),
        ),
        ("RAW-BLAKE3-256", None),
        ("raw_blake3_256", None),
        ("sha256", None),
        ("blake3", None),
        ("", None),
    ];
    for (token, expected) in token_rows {
        assert_eq!(HashProfile::from_token(token), expected, "token={token:?}");
    }

    // Known-answer vectors (id_shape.rs:63-67, 218-235).
    let raw_empty = hex_to_32("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
    let sha256_empty =
        hex_to_32("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    let sha256_abc = hex_to_32("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");

    assert_eq!(HashProfile::RawBlake3_256.digest(b"").unwrap(), raw_empty);
    assert_eq!(
        HashProfile::AtlasChunkSha256Utf8.digest(b"").unwrap(),
        sha256_empty
    );
    assert_eq!(
        HashProfile::AtlasChunkSha256Utf8.digest(b"abc").unwrap(),
        sha256_abc
    );

    // Cross-profile separation: raw-blake3-256 digest of "" does NOT verify under Atlas profile.
    let dispatch = ProfileDispatch::default();
    let cross_id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, raw_empty);
    let err = dispatch.verify_bytes(&cross_id, b"").unwrap_err();
    assert_eq!(err.rejection(), Some(&IdShapeError::DigestMismatch));
}

#[test]
fn spec_table_profile_dispatch_policy_utf8_and_budget_boundaries() {
    // 1. Policy exclusion rejects before reading a single byte (hash_profile.rs:18-19, 305-306).
    let only_raw = ProfileDispatch::new(ParsePolicy::only(HashProfile::RawBlake3_256), 1024);
    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"hello").unwrap();
    let err = only_raw.verify_content(&atlas_id, PanicReader).unwrap_err();
    assert_eq!(
        err.rejection(),
        Some(&IdShapeError::UnsupportedProfile {
            profile: "atlas-chunk-sha256-utf8".to_string(),
        })
    );

    // 2. Multi-byte UTF-8 split 1 byte per read succeeds under Atlas profile (hash_profile.rs:20-23).
    let utf8_text = "café 🚀 日本語".as_bytes();
    let utf8_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, utf8_text).unwrap();
    let dispatch = ProfileDispatch::default();
    let verified = dispatch
        .verify_content(
            &utf8_id,
            ChunkedReader {
                data: utf8_text,
                pos: 0,
                step: 1,
            },
        )
        .unwrap();
    assert_eq!(
        verified,
        Verified {
            profile: HashProfile::AtlasChunkSha256Utf8,
            bytes: utf8_text.len() as u64,
        }
    );

    // 3. Invalid UTF-8 under Atlas profile rejects as InvalidProfileParameters, NOT DigestMismatch.
    for bad_utf8 in [&b"\xff"[..], &b"\xe2\x82"[..], &b"ok\x80"[..]] {
        let err = dispatch.verify_bytes(&utf8_id, bad_utf8).unwrap_err();
        assert!(
            matches!(
                err.rejection(),
                Some(IdShapeError::InvalidProfileParameters {
                    profile: HashProfile::AtlasChunkSha256Utf8,
                    ..
                })
            ),
            "bad_utf8={bad_utf8:?} got {err:?}"
        );
    }

    // 4. Content byte budget: exact == budget succeeds, budget + 1 rejects as ResourceLimit.
    let bounded = ProfileDispatch::new(ParsePolicy::ALL, 5);
    let ok_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"12345").unwrap();
    let over_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"123456").unwrap();
    assert_eq!(
        bounded.verify_bytes(&ok_id, b"12345").unwrap(),
        Verified {
            profile: HashProfile::RawBlake3_256,
            bytes: 5,
        }
    );
    let err = bounded.verify_bytes(&over_id, b"123456").unwrap_err();
    assert!(matches!(
        err.rejection(),
        Some(IdShapeError::ResourceLimit { actual: 6, .. })
    ));
}
