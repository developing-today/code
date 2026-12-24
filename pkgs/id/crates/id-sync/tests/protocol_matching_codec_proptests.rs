//! Property-based tests for `id_sync::protocol` matching and postcard codecs.
//!
//! Covers `match_kind` priority (`Exact < Prefix < Contains`) and non-match
//! behavior, `WireTag::from_strs` byte preservation, `decode_meta_exact`
//! round-trips and trailing-byte/truncation rejection, and `MetaRequest`
//! postcard framing and `is_write` classification.

use id_sync::protocol::{MatchKind, MetaRequest, WireTag, decode_meta_exact, match_kind};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn match_kind_priority_and_ordering_invariants(
        lead in "[a-z]{1,8}",
        core in "[0-9]{1,8}",
        tail in "[a-z]{1,8}",
    ) {
        prop_assert!(MatchKind::Exact < MatchKind::Prefix);
        prop_assert!(MatchKind::Prefix < MatchKind::Contains);

        prop_assert_eq!(match_kind(&core, &core), Some(MatchKind::Exact));

        let prefixed = format!("{core}{tail}");
        prop_assert_eq!(match_kind(&prefixed, &core), Some(MatchKind::Prefix));

        let contained = format!("{lead}{core}{tail}");
        prop_assert_eq!(match_kind(&contained, &core), Some(MatchKind::Contains));

        // Disjoint alphabet strings never match.
        prop_assert_eq!(match_kind(&lead, &core), None);
    }

    #[test]
    fn wire_tag_postcard_roundtrips_and_decode_meta_exact_rejects_trailing_or_truncated(
        subject in "[a-zA-Z0-9._/-]{0,24}",
        key in "[a-zA-Z0-9._-]{0,24}",
        value in prop::option::of("[a-zA-Z0-9._ -]{0,24}"),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let tag = WireTag::from_strs(&subject, &key, value.as_deref());
        prop_assert_eq!(tag.subject.as_slice(), subject.as_bytes());
        prop_assert_eq!(tag.key.as_slice(), key.as_bytes());
        prop_assert_eq!(tag.value.as_deref(), value.as_deref().map(str::as_bytes));

        let Ok(encoded) = postcard::to_allocvec(&tag) else {
            return Err(TestCaseError::fail("postcard::to_allocvec failed"));
        };
        let decoded: anyhow::Result<WireTag> = decode_meta_exact(&encoded);
        prop_assert!(matches!(decoded, Ok(ref d) if d == &tag));

        // Trailing bytes must be rejected by decode_meta_exact.
        let mut padded = encoded.clone();
        padded.extend_from_slice(&extra);
        prop_assert!(decode_meta_exact::<WireTag>(&padded).is_err());

        // Truncated buffer must be rejected.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(decode_meta_exact::<WireTag>(truncated).is_err());
        }
    }

    #[test]
    fn meta_request_roundtrips_through_decode_meta_exact_and_classifies_writes(
        filename in "[a-zA-Z0-9._-]{1,20}",
        other in "[a-zA-Z0-9._-]{1,20}",
        prefer_name in any::<bool>(),
        trailing_byte in any::<u8>(),
    ) {
        let cases: [(MetaRequest, bool); 6] = [
            (MetaRequest::List, false),
            (
                MetaRequest::Find {
                    query: filename.clone(),
                    prefer_name,
                },
                false,
            ),
            (
                MetaRequest::Get {
                    filename: filename.clone(),
                },
                false,
            ),
            (
                MetaRequest::Delete {
                    filename: filename.clone(),
                },
                true,
            ),
            (
                MetaRequest::Rename {
                    from: filename.clone(),
                    to: other.clone(),
                },
                true,
            ),
            (
                MetaRequest::Copy {
                    from: filename,
                    to: other,
                },
                true,
            ),
        ];

        for (req, expected_write) in cases {
            prop_assert_eq!(req.is_write(), expected_write);
            let Ok(bytes) = postcard::to_allocvec(&req) else {
                return Err(TestCaseError::fail("postcard::to_allocvec failed"));
            };
            let Ok(decoded) = decode_meta_exact::<MetaRequest>(&bytes) else {
                return Err(TestCaseError::fail("decode_meta_exact failed on valid MetaRequest"));
            };
            prop_assert_eq!(decoded.is_write(), expected_write);
            let Ok(reencoded) = postcard::to_allocvec(&decoded) else {
                return Err(TestCaseError::fail("postcard re-encode failed"));
            };
            prop_assert_eq!(reencoded, bytes.clone());

            let mut padded = bytes;
            padded.push(trailing_byte);
            prop_assert!(decode_meta_exact::<MetaRequest>(&padded).is_err());
        }
    }
}
