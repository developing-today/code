//! Offline-replay verification and defensive rejection tests for `id_core::hash_profile`.
//!
//! Exercises `ProfileDispatch`, `CompiledVerifier`, `DigestState`, `Verified`,
//! and `VerifyError` across streaming vs slice parity, cross-profile digest
//! isolation, fail-before-read policy exclusion, incremental UTF-8 validation,
//! EINTR retry and I/O error propagation, exact content-budget boundaries,
//! strict profile token dispatch, and single-bit tamper detection.

use std::io::{self, Read};

use anyhow::Result;
use id_core::hash_profile::{ProfileDispatch, Verified};
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};

#[derive(Debug)]
struct ChunkedReader<'a> {
    data: &'a [u8],
    pos: usize,
    chunk_size: usize,
    reads: usize,
}

impl<'a> ChunkedReader<'a> {
    const fn new(data: &'a [u8], chunk_size: usize) -> Self {
        Self {
            data,
            pos: 0,
            chunk_size,
            reads: 0,
        }
    }
}

impl Read for ChunkedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        if self.pos >= self.data.len() {
            return Ok(0);
        }
        let end = (self.pos + self.chunk_size.min(buf.len())).min(self.data.len());
        let n = end - self.pos;
        buf[..n].copy_from_slice(&self.data[self.pos..end]);
        self.pos = end;
        Ok(n)
    }
}

#[derive(Debug)]
struct InterruptedReader<'a> {
    data: &'a [u8],
    pos: usize,
    fail_next_with_eintr: bool,
}

impl<'a> InterruptedReader<'a> {
    const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            fail_next_with_eintr: true,
        }
    }
}

impl Read for InterruptedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.fail_next_with_eintr && self.pos < self.data.len() {
            self.fail_next_with_eintr = false;
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "simulated eintr",
            ));
        }
        if self.pos >= self.data.len() {
            return Ok(0);
        }
        let n = 3usize.min(buf.len()).min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        self.fail_next_with_eintr = true;
        Ok(n)
    }
}

#[derive(Debug)]
struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken stream"))
    }
}

#[test]
fn test_streaming_verify_content_matches_verify_bytes_for_both_profiles() -> Result<()> {
    let dispatch = ProfileDispatch::default();
    let payloads: [&[u8]; 3] = [
        b"",
        b"deterministic offline replay payload",
        "offline-replay \u{1f980} \u{65e5}\u{672c}\u{8a9e}".as_bytes(),
    ];

    for profile in HashProfile::ALL {
        for payload in payloads {
            let id = ContentId::of_bytes(profile, payload)?;
            let expected_len = u64::try_from(payload.len())?;
            let expected = Verified {
                profile,
                bytes: expected_len,
            };

            let from_bytes = dispatch.verify_bytes(&id, payload)?;
            assert_eq!(from_bytes, expected);

            // 1-byte chunks force multi-byte UTF-8 code points to split across reads.
            let mut reader = ChunkedReader::new(payload, 1);
            let from_stream = dispatch.verify_content(&id, &mut reader)?;
            assert_eq!(from_stream, expected);
        }
    }
    Ok(())
}

#[test]
fn test_cross_profile_digest_is_never_accepted_as_other_profile() -> Result<()> {
    let dispatch = ProfileDispatch::default();
    let payload = b"cross-profile isolation test";

    let blake3_id = ContentId::of_bytes(HashProfile::RawBlake3_256, payload)?;
    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, payload)?;

    let blake3_retagged_as_atlas =
        ContentId::new(HashProfile::AtlasChunkSha256Utf8, *blake3_id.digest());
    let atlas_retagged_as_blake3 = ContentId::new(HashProfile::RawBlake3_256, *atlas_id.digest());

    for forged in [&blake3_retagged_as_atlas, &atlas_retagged_as_blake3] {
        let bytes_err = dispatch.verify_bytes(forged, payload);
        assert!(matches!(
            bytes_err.as_ref().err().and_then(|e| e.rejection()),
            Some(IdShapeError::DigestMismatch)
        ));
        let stream_err = dispatch.verify_content(forged, ChunkedReader::new(payload, 4));
        assert!(matches!(
            stream_err.as_ref().err().and_then(|e| e.rejection()),
            Some(IdShapeError::DigestMismatch)
        ));
    }
    Ok(())
}

#[test]
fn test_excluded_profile_rejects_before_reading_a_single_byte() -> Result<()> {
    let raw_only = ProfileDispatch::new(ParsePolicy::only(HashProfile::RawBlake3_256), 1024);
    let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"hello")?;
    let mut reader = ChunkedReader::new(b"hello", 1);

    let err = raw_only.verify_content(&atlas_id, &mut reader);
    assert!(matches!(
        err.as_ref().err().and_then(|e| e.rejection()),
        Some(IdShapeError::UnsupportedProfile { .. })
    ));
    assert_eq!(reader.reads, 0);
    Ok(())
}

#[test]
fn test_atlas_utf8_rejects_invalid_and_truncated_utf8_as_invalid_profile_parameters() -> Result<()>
{
    let dispatch = ProfileDispatch::default();
    let atlas_dummy = ContentId::new(HashProfile::AtlasChunkSha256Utf8, [0x11; 32]);
    let bad_utf8: [&[u8]; 4] = [
        &[0xFF, 0xFE],
        &[0xC0, 0xAF],
        &[0xED, 0xA0, 0x80],
        &[0xF0, 0x9F, 0xA6],
    ];

    for sample in bad_utf8 {
        let bytes_err = dispatch.verify_bytes(&atlas_dummy, sample);
        assert!(matches!(
            bytes_err.as_ref().err().and_then(|e| e.rejection()),
            Some(IdShapeError::InvalidProfileParameters {
                profile: HashProfile::AtlasChunkSha256Utf8,
                ..
            })
        ));

        let stream_err = dispatch.verify_content(&atlas_dummy, ChunkedReader::new(sample, 1));
        assert!(matches!(
            stream_err.as_ref().err().and_then(|e| e.rejection()),
            Some(IdShapeError::InvalidProfileParameters {
                profile: HashProfile::AtlasChunkSha256Utf8,
                ..
            })
        ));

        // RawBlake3_256 accepts arbitrary non-UTF-8 bytes cleanly.
        let raw_id = ContentId::of_bytes(HashProfile::RawBlake3_256, sample)?;
        let verified = dispatch.verify_bytes(&raw_id, sample)?;
        assert_eq!(verified.profile, HashProfile::RawBlake3_256);
    }
    Ok(())
}

#[test]
fn test_verify_content_retries_interrupted_reads_and_propagates_other_io_errors() -> Result<()> {
    let dispatch = ProfileDispatch::default();
    let payload = b"interrupted stream recovery check";
    let id = ContentId::of_bytes(HashProfile::RawBlake3_256, payload)?;

    let verified = dispatch.verify_content(&id, InterruptedReader::new(payload))?;
    assert_eq!(
        verified,
        Verified {
            profile: HashProfile::RawBlake3_256,
            bytes: u64::try_from(payload.len())?,
        }
    );

    let io_err = dispatch.verify_content(&id, FailingReader);
    assert!(io_err.as_ref().err().is_some_and(|e| e.is_io()));
    assert!(io_err.as_ref().err().and_then(|e| e.rejection()).is_none());
    Ok(())
}

#[test]
fn test_exact_content_budget_boundary_in_verify_content_and_verify_bytes() -> Result<()> {
    let budget_8 = ProfileDispatch::new(ParsePolicy::ALL, 8);
    let exact = b"12345678";
    let over = b"123456789";

    let exact_id = ContentId::of_bytes(HashProfile::RawBlake3_256, exact)?;
    let over_id = ContentId::of_bytes(HashProfile::RawBlake3_256, over)?;

    assert_eq!(
        budget_8.verify_bytes(&exact_id, exact)?,
        Verified {
            profile: HashProfile::RawBlake3_256,
            bytes: 8,
        }
    );
    assert_eq!(
        budget_8.verify_content(&exact_id, ChunkedReader::new(exact, 3))?,
        Verified {
            profile: HashProfile::RawBlake3_256,
            bytes: 8,
        }
    );

    let bytes_over = budget_8.verify_bytes(&over_id, over);
    assert_eq!(
        bytes_over.as_ref().err().and_then(|e| e.rejection()),
        Some(&IdShapeError::ResourceLimit {
            limit: "content bytes per verification",
            actual: 9,
        })
    );
    let stream_over = budget_8.verify_content(&over_id, ChunkedReader::new(over, 3));
    assert_eq!(
        stream_over.as_ref().err().and_then(|e| e.rejection()),
        Some(&IdShapeError::ResourceLimit {
            limit: "content bytes per verification",
            actual: 9,
        })
    );

    // Zero-byte budget still permits empty payload, rejects 1 byte.
    let budget_0 = ProfileDispatch::new(ParsePolicy::ALL, 0);
    let empty_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"")?;
    let one_id = ContentId::of_bytes(HashProfile::RawBlake3_256, b"x")?;
    assert_eq!(budget_0.verify_bytes(&empty_id, b"")?.bytes, 0);
    assert!(matches!(
        budget_0
            .verify_bytes(&one_id, b"x")
            .as_ref()
            .err()
            .and_then(|e| e.rejection()),
        Some(IdShapeError::ResourceLimit { actual: 1, .. })
    ));
    Ok(())
}

#[test]
fn test_resolve_token_requires_exact_case_and_respects_policy() -> Result<()> {
    let all = ProfileDispatch::default();
    assert_eq!(
        all.resolve_token("raw-blake3-256")?.profile(),
        HashProfile::RawBlake3_256
    );
    assert_eq!(
        all.resolve_token("atlas-chunk-sha256-utf8")?.profile(),
        HashProfile::AtlasChunkSha256Utf8
    );

    for bad_token in [
        "",
        "RAW-BLAKE3-256",
        " raw-blake3-256",
        "raw-blake3-256 ",
        "raw-blake3",
        "sha256",
    ] {
        assert!(matches!(
            all.resolve_token(bad_token),
            Err(IdShapeError::UnsupportedProfile { .. })
        ));
    }

    let atlas_only = ProfileDispatch::new(ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8), 64);
    assert!(matches!(
        atlas_only.resolve_token("raw-blake3-256"),
        Err(IdShapeError::UnsupportedProfile { .. })
    ));
    assert_eq!(
        atlas_only
            .resolve_token("atlas-chunk-sha256-utf8")?
            .profile(),
        HashProfile::AtlasChunkSha256Utf8
    );
    Ok(())
}

#[test]
fn test_single_bit_tamper_rejected_across_incremental_and_direct_verification() -> Result<()> {
    let dispatch = ProfileDispatch::default();
    let payload = b"abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ01";

    for profile in HashProfile::ALL {
        let id = ContentId::of_bytes(profile, payload)?;

        for flip_idx in [0usize, payload.len() / 2, payload.len() - 1] {
            let mut mutated = payload.to_vec();
            mutated[flip_idx] ^= 0x01;
            assert_eq!(
                dispatch
                    .verify_bytes(&id, &mutated)
                    .as_ref()
                    .err()
                    .and_then(|e| e.rejection()),
                Some(&IdShapeError::DigestMismatch)
            );
            assert_eq!(
                dispatch
                    .verify_content(&id, ChunkedReader::new(&mutated, 7))
                    .as_ref()
                    .err()
                    .and_then(|e| e.rejection()),
                Some(&IdShapeError::DigestMismatch)
            );
        }

        let truncated = &payload[..payload.len() - 1];
        assert_eq!(
            dispatch
                .verify_bytes(&id, truncated)
                .as_ref()
                .err()
                .and_then(|e| e.rejection()),
            Some(&IdShapeError::DigestMismatch)
        );
    }
    Ok(())
}
