//! Exact-byte identity for Atlas metadata artifacts.
//!
//! This module hashes only the bytes supplied by the caller. A metadata file
//! is passed as its original file bytes; a staged row is passed as the exact
//! UTF-8 bytes stored in its `meta` column. Parsing, PM marker extraction,
//! whitespace trimming, and reserialization belong to their respective
//! readers and must happen before calling this function when required by that
//! source's contract.

use sha2::{Digest, Sha256};

/// Return the stable identity of `exact_metadata_bytes`.
///
/// The input is hashed unchanged and the result is `sha256:` followed by the
/// lowercase hexadecimal SHA-256 digest. In particular, callers must not pass
/// a parsed-and-reserialized value in place of the source bytes.
pub fn metadata_artifact_id(exact_metadata_bytes: &[u8]) -> String {
    let digest = Sha256::digest(exact_metadata_bytes);
    let mut id = String::with_capacity("sha256:".len() + 64);
    id.push_str("sha256:");
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut id, "{byte:02x}").expect("writing to String cannot fail");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::metadata_artifact_id;
    use proptest::prelude::*;
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    // In-package copy of the design-doc fixture at
    // doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/fixtures/digest-vectors.json
    // (byte-identical; the doc/ path escapes the Nix package source tree — #20631).
    const DIGEST_VECTORS: &str = include_str!("../../../fixtures/digest-vectors.json");

    fn reference_id(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write as _;
            write!(&mut hex, "{byte:02x}").expect("writing to String cannot fail");
        }
        format!("sha256:{hex}")
    }

    #[test]
    fn reproduces_both_exact_byte_digest_vectors() {
        let fixtures: Value = serde_json::from_str(DIGEST_VECTORS).unwrap();
        let vectors = fixtures["vectors"].as_array().unwrap();
        assert_eq!(vectors.len(), 2);

        for vector in vectors {
            let exact_bytes = vector
                .get("extracted_bytes")
                .or_else(|| vector.get("file_bytes"))
                .and_then(Value::as_str)
                .expect("each vector supplies its exact input bytes");
            let expected = vector["artifact_id"].as_str().unwrap();
            assert_eq!(metadata_artifact_id(exact_bytes.as_bytes()), expected);
            assert_eq!(
                metadata_artifact_id(exact_bytes.as_bytes()),
                reference_id(exact_bytes.as_bytes())
            );
        }
    }

    #[test]
    fn formatting_changes_are_hashed_as_source_bytes() {
        let compact = br#"{"a":1,"b":2}"#;
        let spaced = br#"{ "a": 1, "b": 2 }"#;
        let key_order = br#"{"b":2,"a":1}"#;
        let line_ending = b"{\r\n  \"a\": 1,\r\n  \"b\": 2\r\n}";

        let semantic: Value = serde_json::from_slice(compact).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(spaced).unwrap(), semantic);
        assert_eq!(
            serde_json::from_slice::<Value>(key_order).unwrap(),
            semantic
        );
        assert_eq!(
            serde_json::from_slice::<Value>(line_ending).unwrap(),
            semantic
        );

        let compact_id = metadata_artifact_id(compact);
        for changed_bytes in [
            spaced.as_slice(),
            key_order.as_slice(),
            line_ending.as_slice(),
        ] {
            assert_eq!(
                metadata_artifact_id(changed_bytes),
                reference_id(changed_bytes)
            );
            assert_ne!(metadata_artifact_id(changed_bytes), compact_id);
        }
    }

    proptest! {
        #[test]
        fn arbitrary_bytes_match_independent_sha256_reference(bytes in prop::collection::vec(any::<u8>(), 0..4096)) {
            prop_assert_eq!(metadata_artifact_id(&bytes), reference_id(&bytes));
        }
    }
}
