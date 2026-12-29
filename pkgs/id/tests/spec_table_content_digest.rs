//! Spec-derived digest vectors for #20793, separate from the ID encoding table.
//!
//! ID A-9113.2 (hash-profile dispatch) selects the profile carried by the ID.
//! BLAKE3 official test vectors: unkeyed hashes for lengths 0 and 1025, taking
//! the first 32 bytes of the published extended hash output:
//! https://github.com/BLAKE3-team/BLAKE3/blob/master/test_vectors/test_vectors.json
//! NIST SHA-256 "abc" worked example (UTF-8 ASCII bytes, no normalization):
//! https://csrc.nist.gov/CSRC/media/Projects/Cryptographic-Standards-and-Guidelines/documents/examples/SHA256.pdf
//! Covers digest bytes and streaming on valid inputs, not signature, parser,
//! invalid UTF-8, admission restrictions, or resource-limit boundaries.

#![allow(clippy::unwrap_used)]

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile, ParsePolicy};
use std::io::{self, Read};

struct ShortReads<'a> {
    remaining: &'a [u8],
    width: usize,
}

impl Read for ShortReads<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let limit = output.len().min(self.width);
        self.remaining.read(&mut output[..limit])
    }
}

fn literal_digest(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64);
    let mut digest = [0; 32];
    for (i, pair) in hex.as_bytes().chunks_exact(2).enumerate() {
        digest[i] = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    }
    digest
}

#[test]
fn published_digest_vectors_verify_through_the_id_profile() {
    let blake_multi: Vec<u8> = (0..=250_u8).cycle().take(1025).collect();
    let cases: [(HashProfile, &[u8], &str); 3] = [
        (
            HashProfile::RawBlake3_256,
            b"",
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
        ),
        (
            HashProfile::RawBlake3_256,
            &blake_multi,
            "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
        ),
        (
            HashProfile::AtlasChunkSha256Utf8,
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
    ];
    let dispatch = ProfileDispatch::new(ParsePolicy::ALL, 4096);
    for (profile, bytes, expected) in cases {
        let id = ContentId::new(profile, literal_digest(expected));
        for width in [1, 7, 1024] {
            let verified = dispatch
                .verify_content(
                    &id,
                    ShortReads {
                        remaining: bytes,
                        width,
                    },
                )
                .unwrap();
            assert_eq!(verified.profile, profile);
            assert_eq!(verified.bytes, bytes.len() as u64);
        }
    }
}
