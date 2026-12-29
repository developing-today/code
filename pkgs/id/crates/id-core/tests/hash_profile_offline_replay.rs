//! Offline-replay verification tests for `id_core::hash_profile`.
//!
//! Covers streaming UTF-8 validation across chunk splits, cross-profile
//! non-interchangeability, pre-read policy exclusion, exact token dispatch,
//! content byte budgets, and single-bit tamper rejection.

use std::io::{self, Read};

use id_core::hash_profile::{
    COMPILED_VERIFIERS, DEFAULT_MAX_CONTENT_BYTES, ProfileDispatch, Verified, VerifyError,
};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

struct OneByteReader<'a> {
    data: &'a [u8],
    pos: usize,
    reads: usize,
}

impl<'a> OneByteReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            reads: 0,
        }
    }
}

impl Read for OneByteReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.pos >= self.data.len() || buf.is_empty() {
            return Ok(0);
        }
        buf[0] = self.data[self.pos];
        self.pos += 1;
        Ok(1)
    }
}

#[test]
fn offline_replay_streaming_utf8_accepts_split_multibyte_codepoints_and_rejects_truncated() {
    let dispatch = ProfileDispatch::default();
    assert_eq!(dispatch.max_content_bytes(), DEFAULT_MAX_CONTENT_BYTES);

    let text = "caf\u{00e9} \u{1f680} offline-replay";
    let bytes = text.as_bytes();
    let id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, bytes);
    assert!(id.is_ok());
    if let Ok(id) = id {
        let reader = OneByteReader::new(bytes);
        let verified = dispatch.verify_content(&id, reader);
        assert!(verified.is_ok());
        if let Ok(v) = verified {
            assert_eq!(
                v,
                Verified {
                    profile: HashProfile::AtlasChunkSha256Utf8,
                    bytes: bytes.len() as u64,
                }
            );
        }

        // Truncated 4-byte UTF-8 sequence must reject as InvalidProfileParameters, not DigestMismatch.
        let truncated = &bytes[..bytes.len() - 1];
        let bad_utf8 = &[0xF0u8, 0x9F, 0x9A]; // incomplete rocket emoji
        let err = dispatch.verify_content(&id, OneByteReader::new(bad_utf8));
        assert!(matches!(
            err,
            Err(VerifyError::Rejected(
                IdShapeError::InvalidProfileParameters {
                    profile: HashProfile::AtlasChunkSha256Utf8,
                    ..
                }
            ))
        ));
        // Valid UTF-8 but truncated payload must reject as DigestMismatch.
        let mismatch = dispatch.verify_bytes(&id, truncated);
        assert!(matches!(
            mismatch,
            Err(VerifyError::Rejected(IdShapeError::DigestMismatch))
        ));
    }
}

#[test]
fn offline_replay_excluded_profile_reads_zero_bytes_from_stream() {
    let blake3_only = ProfileDispatch::new(ParsePolicy::only(HashProfile::RawBlake3_256), 1024);
    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"hello");
    assert!(atlas_id.is_ok());
    if let Ok(atlas_id) = atlas_id {
        let mut reader = OneByteReader::new(b"hello");
        let err = blake3_only.verify_content(&atlas_id, &mut reader);
        assert!(matches!(
            err,
            Err(VerifyError::Rejected(
                IdShapeError::UnsupportedProfile { .. }
            ))
        ));
        assert_eq!(reader.reads, 0);
    }
}

#[test]
fn offline_replay_cross_profile_digests_are_never_interchangeable() {
    let payload = b"deterministic-offline-payload";
    let raw_id = ContentId::of_bytes(HashProfile::RawBlake3_256, payload);
    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, payload);
    assert!(raw_id.is_ok() && atlas_id.is_ok());
    if let (Ok(raw_id), Ok(atlas_id)) = (raw_id, atlas_id) {
        assert_ne!(raw_id.profile(), atlas_id.profile());
        assert_ne!(raw_id.digest(), atlas_id.digest());

        // Single-bit flip in payload must fail both profiles with DigestMismatch.
        let mut tampered = payload.to_vec();
        tampered[0] ^= 0x01;
        let dispatch = ProfileDispatch::default();
        assert!(matches!(
            dispatch.verify_bytes(&raw_id, &tampered),
            Err(VerifyError::Rejected(IdShapeError::DigestMismatch))
        ));
        assert!(matches!(
            dispatch.verify_bytes(&atlas_id, &tampered),
            Err(VerifyError::Rejected(IdShapeError::DigestMismatch))
        ));
    }
}

#[test]
fn offline_replay_resolve_token_is_exact_and_budget_enforces_limit() {
    let dispatch = ProfileDispatch::new(ParsePolicy::ALL, 8);
    for verifier in &COMPILED_VERIFIERS {
        let resolved = dispatch.resolve_token(verifier.token());
        assert!(resolved.is_ok());
        if let Ok(v) = resolved {
            assert_eq!(v.profile(), verifier.profile());
        }
        let upper = verifier.token().to_ascii_uppercase();
        assert!(matches!(
            dispatch.resolve_token(&upper),
            Err(IdShapeError::UnsupportedProfile { .. })
        ));
    }
    assert!(matches!(
        dispatch.resolve_token("sha256"),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));

    let over_budget = b"123456789"; // 9 bytes > 8-byte cap
    let id = ContentId::of_bytes(HashProfile::RawBlake3_256, over_budget);
    assert!(id.is_ok());
    if let Ok(id) = id {
        let err = dispatch.verify_content(&id, OneByteReader::new(over_budget));
        assert!(matches!(
            err,
            Err(VerifyError::Rejected(IdShapeError::ResourceLimit {
                actual: 9,
                ..
            }))
        ));
    }
}
