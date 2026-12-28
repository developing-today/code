#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification guards for `id_core::cose_key_thumbprint`.
//!
//! Covers deterministic RFC 9679 `ckt` URI round-tripping across SHA-256/384/512,
//! cross-key mismatch detection, and fail-closed rejection of malformed prefixes,
//! unknown hash names, padded base64url encodings, and wrong digest lengths.

use id_core::cose_key_thumbprint::{
    CKT_URI_PREFIX, CoseKey, HashName, ThumbprintError, parse_ckt_uri,
};

#[test]
fn ed25519_ckt_uri_round_trips_deterministically_across_supported_hashes() {
    let key_a = CoseKey::ed25519([0xA5; 32]);
    let key_b = CoseKey::ed25519([0x5A; 32]);

    for hash in [HashName::Sha256, HashName::Sha384, HashName::Sha512] {
        let uri_1 = key_a.ckt_uri(hash).expect("ckt_uri succeeds");
        let uri_2 = key_a.ckt_uri(hash).expect("ckt_uri is deterministic");
        assert_eq!(uri_1, uri_2);
        assert!(uri_1.starts_with(CKT_URI_PREFIX));

        let (parsed_hash, digest) = parse_ckt_uri(&uri_1).expect("valid ckt URI parses");
        assert_eq!(parsed_hash, hash);
        assert_eq!(digest.len(), hash.digest_len());
        assert!(key_a.matches_ckt_uri(&uri_1).expect("matches own URI"));
        assert!(
            !key_b
                .matches_ckt_uri(&uri_1)
                .expect("distinct key returns false")
        );
    }
}

#[test]
fn parse_ckt_uri_rejects_bad_prefix_unknown_hash_padding_and_wrong_length() {
    let key = CoseKey::ed25519([0x11; 32]);
    let valid_sha256 = key.ckt_uri(HashName::Sha256).expect("valid sha-256 URI");
    let valid_sha512 = key.ckt_uri(HashName::Sha512).expect("valid sha-512 URI");

    // Wrong URI prefix or missing separator
    assert_eq!(
        parse_ckt_uri("urn:example:ckt:sha-256:AAAA"),
        Err(ThumbprintError::NotACktUri)
    );
    assert_eq!(
        parse_ckt_uri(&format!("{CKT_URI_PREFIX}sha-256-no-colon")),
        Err(ThumbprintError::NotACktUri)
    );

    // Unknown hash algorithm must fail closed
    assert_eq!(
        parse_ckt_uri(&format!("{CKT_URI_PREFIX}md5:AAAAAAAAAAAAAAAAAAAAAA")),
        Err(ThumbprintError::UnknownHashName)
    );

    // Base64url padding ('=') must be rejected (RFC 9679 requires no padding)
    let padded = format!("{valid_sha256}=");
    assert_eq!(
        parse_ckt_uri(&padded),
        Err(ThumbprintError::InvalidEncoding)
    );

    // Digest length mismatch (SHA-512 digest labelled as sha-256)
    let sha512_b64 = valid_sha512.rsplit_once(':').expect("has colon").1;
    let mismatched_len = format!("{CKT_URI_PREFIX}sha-256:{sha512_b64}");
    assert_eq!(
        parse_ckt_uri(&mismatched_len),
        Err(ThumbprintError::WrongLength)
    );
}
