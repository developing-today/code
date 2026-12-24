//! Property-based tests for [`id_sync::protocol`] wire codecs, match ranking,
//! and request classification invariants.
//!
//! Covers `match_kind` priority semantics, `decode_meta_exact` round-trips and
//! trailing-byte/truncation refusal across read and write `MetaRequest`
//! variants, `MetaRequest::is_write` classification, `WireTag::from_strs`,
//! and `MetaResponse::error_message`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::protocol::{
    MAX_META_STREAMS_PER_CONNECTION, MAX_REQUEST_BYTES, META_ALPN, MatchKind, MetaRequest,
    MetaResponse, WireTag, decode_meta_exact, match_kind,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_read_request() -> impl Strategy<Value = MetaRequest> {
    prop_oneof![
        any::<String>().prop_map(|filename| MetaRequest::Get { filename }),
        any::<()>().prop_map(|()| MetaRequest::List),
        (any::<String>(), any::<bool>())
            .prop_map(|(query, prefer_name)| MetaRequest::Find { query, prefer_name }),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..32))
            .prop_map(|subject| MetaRequest::GetTags { subject }),
        any::<String>().prop_map(|query| MetaRequest::SearchTags { query }),
        any::<()>().prop_map(|()| MetaRequest::ListPeers),
        any::<()>().prop_map(|()| MetaRequest::Whoami),
        any::<()>().prop_map(|()| MetaRequest::AbuseCounters),
    ]
}

fn arb_write_request() -> impl Strategy<Value = MetaRequest> {
    prop_oneof![
        (any::<String>(), any::<[u8; 32]>()).prop_map(|(filename, raw)| MetaRequest::Put {
            filename,
            hash: Hash::from_bytes(raw),
        }),
        any::<String>().prop_map(|filename| MetaRequest::Delete { filename }),
        (any::<String>(), any::<String>())
            .prop_map(|(from, to)| MetaRequest::Rename { from, to }),
        (any::<String>(), any::<String>()).prop_map(|(from, to)| MetaRequest::Copy { from, to }),
        (
            prop::collection::vec(any::<u8>(), 0..32),
            prop::collection::vec(any::<u8>(), 0..32),
            prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
        )
            .prop_map(|(subject, key, value)| MetaRequest::SetTag {
                subject,
                key,
                value,
            }),
        (
            prop::collection::vec(any::<u8>(), 0..32),
            prop::collection::vec(any::<u8>(), 0..32),
            prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
        )
            .prop_map(|(subject, key, value)| MetaRequest::DelTag {
                subject,
                key,
                value,
            }),
        any::<()>().prop_map(|()| MetaRequest::MigrateTags),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn match_kind_obeys_exact_prefix_contains_priority(
        haystack in "[a-z0-9._-]{0,24}",
        needle in "[a-z0-9._-]{0,24}",
    ) {
        let got = match_kind(&haystack, &needle);
        let expected = if haystack == needle {
            Some(MatchKind::Exact)
        } else if haystack.starts_with(&needle) {
            Some(MatchKind::Prefix)
        } else if haystack.contains(&needle) {
            Some(MatchKind::Contains)
        } else {
            None
        };
        prop_assert_eq!(got, expected);
    }

    #[test]
    fn meta_request_read_variants_roundtrip_and_classify_as_non_write(
        req in arb_read_request(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        prop_assert!(!req.is_write(), "read request must not classify as write");
        let encoded = postcard::to_allocvec(&req).expect("postcard encode succeeds");
        let decoded: MetaRequest =
            decode_meta_exact(&encoded).expect("decode_meta_exact succeeds on exact frame");
        // MetaRequest has no PartialEq; compare Debug form.
        prop_assert_eq!(format!("{decoded:?}"), format!("{req:?}"));

        // Appending any non-empty trailing bytes must be refused.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(
            decode_meta_exact::<MetaRequest>(&with_trailing).is_err(),
            "decode_meta_exact must reject trailing bytes"
        );
    }

    #[test]
    fn meta_request_write_variants_roundtrip_and_classify_as_write(
        req in arb_write_request(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        prop_assert!(req.is_write(), "write request must classify as write");
        let encoded = postcard::to_allocvec(&req).expect("postcard encode succeeds");
        let decoded: MetaRequest =
            decode_meta_exact(&encoded).expect("decode_meta_exact succeeds on exact frame");
        // MetaRequest has no PartialEq; compare Debug form.
        prop_assert_eq!(format!("{decoded:?}"), format!("{req:?}"));

        // Appending any non-empty trailing bytes must be refused.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(
            decode_meta_exact::<MetaRequest>(&with_trailing).is_err(),
            "decode_meta_exact must reject trailing bytes"
        );

        // Truncated non-empty frames must fail decoding.
        if encoded.len() > 1 {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(
                decode_meta_exact::<MetaRequest>(truncated).is_err(),
                "decode_meta_exact must reject truncated frames"
            );
        }
    }

    #[test]
    fn wire_tag_from_strs_preserves_utf8_bytes_and_error_message_matches(
        subject in any::<String>(),
        key in any::<String>(),
        value in prop::option::of(any::<String>()),
        err_msg in any::<String>(),
    ) {
        let tag = WireTag::from_strs(&subject, &key, value.as_deref());
        prop_assert_eq!(tag.subject.as_slice(), subject.as_bytes());
        prop_assert_eq!(tag.key.as_slice(), key.as_bytes());
        prop_assert_eq!(
            tag.value.as_deref(),
            value.as_deref().map(str::as_bytes)
        );

        let resp = MetaResponse::Error {
            message: err_msg.clone(),
        };
        prop_assert_eq!(resp.error_message(), Some(err_msg.as_str()));
        let encoded = postcard::to_allocvec(&resp).expect("encode error response");
        let decoded: MetaResponse = decode_meta_exact(&encoded).expect("decode error response");
        prop_assert_eq!(decoded.error_message(), Some(err_msg.as_str()));
    }
}

#[test]
fn protocol_wire_constants_stay_nonzero_and_anchored() {
    assert_eq!(META_ALPN, b"/iroh-meta/3");
    assert!(MAX_REQUEST_BYTES >= 64 * 1024);
    assert!(MAX_META_STREAMS_PER_CONNECTION >= 1);
}
