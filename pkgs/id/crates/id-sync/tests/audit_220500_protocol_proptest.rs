//! Property-based audit suite for `id_sync::protocol` (run 20261229-220500).
//!
//! Covers `match_kind` priority ordering (`Exact` > `Prefix` > `Contains`),
//! `MetaRequest` read vs. write classification (`is_write`), exact postcard
//! round-trips via `decode_meta_exact` with trailing-byte and truncation refusal,
//! `WireTag::from_strs`, `MetaResponse::error_message`, and protocol constants.

use id_sync::protocol::{
    MAX_META_STREAMS_PER_CONNECTION, MAX_REQUEST_BYTES, META_ALPN, META_PROTOCOL_DOMAIN, MatchKind,
    MetaRequest, MetaResponse, WireTag, decode_meta_exact, match_kind,
};
use iroh_blobs::Hash;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn arb_read_request() -> impl Strategy<Value = MetaRequest> {
    prop_oneof![
        "[a-zA-Z0-9._/-]{0,32}".prop_map(|filename| MetaRequest::Get { filename }),
        any::<()>().prop_map(|()| MetaRequest::List),
        ("[a-zA-Z0-9._-]{0,24}", any::<bool>())
            .prop_map(|(query, prefer_name)| MetaRequest::Find { query, prefer_name }),
        proptest::option::of(prop::collection::vec(any::<u8>(), 0..=32))
            .prop_map(|subject| MetaRequest::GetTags { subject }),
        "[a-zA-Z0-9._-]{0,24}".prop_map(|query| MetaRequest::SearchTags { query }),
        any::<()>().prop_map(|()| MetaRequest::ListPeers),
        any::<()>().prop_map(|()| MetaRequest::Whoami),
        any::<()>().prop_map(|()| MetaRequest::AbuseCounters),
    ]
}

fn arb_write_request() -> impl Strategy<Value = MetaRequest> {
    prop_oneof![
        ("[a-zA-Z0-9._/-]{1,32}", any::<[u8; 32]>()).prop_map(|(filename, raw)| {
            MetaRequest::Put {
                filename,
                hash: Hash::from_bytes(raw),
            }
        }),
        "[a-zA-Z0-9._/-]{1,32}".prop_map(|filename| MetaRequest::Delete { filename }),
        ("[a-zA-Z0-9._/-]{1,24}", "[a-zA-Z0-9._/-]{1,24}")
            .prop_map(|(from, to)| MetaRequest::Rename { from, to }),
        ("[a-zA-Z0-9._/-]{1,24}", "[a-zA-Z0-9._/-]{1,24}")
            .prop_map(|(from, to)| MetaRequest::Copy { from, to }),
        (
            prop::collection::vec(any::<u8>(), 0..=24),
            prop::collection::vec(any::<u8>(), 0..=24),
            proptest::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
        )
            .prop_map(|(subject, key, value)| MetaRequest::SetTag {
                subject,
                key,
                value,
            }),
        (
            prop::collection::vec(any::<u8>(), 0..=24),
            prop::collection::vec(any::<u8>(), 0..=24),
            proptest::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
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
    fn match_kind_priority_is_exact_then_prefix_then_contains(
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
    fn read_requests_are_not_writes_and_roundtrip_strictly(
        req in arb_read_request(),
        trailing in any::<u8>(),
    ) {
        prop_assert!(!req.is_write());
        let Ok(bytes) = postcard::to_allocvec(&req) else {
            return Err(TestCaseError::fail("postcard::to_allocvec failed"));
        };
        prop_assert!(bytes.len() <= MAX_REQUEST_BYTES);

        let Ok(decoded) = decode_meta_exact::<MetaRequest>(&bytes) else {
            return Err(TestCaseError::fail("decode_meta_exact failed"));
        };
        prop_assert_eq!(decoded.is_write(), req.is_write());
        let Ok(reencoded) = postcard::to_allocvec(&decoded) else {
            return Err(TestCaseError::fail("re-encode failed"));
        };
        prop_assert_eq!(&reencoded, &bytes);

        let mut extra = bytes;
        extra.push(trailing);
        prop_assert!(decode_meta_exact::<MetaRequest>(&extra).is_err());
    }

    #[test]
    fn write_requests_are_writes_and_roundtrip_strictly(
        req in arb_write_request(),
        trailing in any::<u8>(),
    ) {
        prop_assert!(req.is_write());
        let Ok(bytes) = postcard::to_allocvec(&req) else {
            return Err(TestCaseError::fail("postcard::to_allocvec failed"));
        };
        prop_assert!(bytes.len() <= MAX_REQUEST_BYTES);

        let Ok(decoded) = decode_meta_exact::<MetaRequest>(&bytes) else {
            return Err(TestCaseError::fail("decode_meta_exact failed"));
        };
        prop_assert!(decoded.is_write());
        let Ok(reencoded) = postcard::to_allocvec(&decoded) else {
            return Err(TestCaseError::fail("re-encode failed"));
        };
        prop_assert_eq!(&reencoded, &bytes);

        let mut extra = bytes;
        extra.push(trailing);
        prop_assert!(decode_meta_exact::<MetaRequest>(&extra).is_err());
    }

    #[test]
    fn wire_tag_and_error_response_preserve_exact_bytes(
        subject in "[a-zA-Z0-9._-]{1,24}",
        key in "[a-zA-Z0-9._-]{1,24}",
        val in proptest::option::of("[a-zA-Z0-9._-]{0,24}"),
        err_msg in "[a-zA-Z0-9 :._-]{1,48}",
    ) {
        let tag = WireTag::from_strs(&subject, &key, val.as_deref());
        prop_assert_eq!(tag.subject.as_slice(), subject.as_bytes());
        prop_assert_eq!(tag.key.as_slice(), key.as_bytes());
        prop_assert_eq!(
            tag.value.as_deref(),
            val.as_deref().map(str::as_bytes)
        );

        let resp = MetaResponse::Error {
            message: err_msg.clone(),
        };
        prop_assert_eq!(resp.error_message(), Some(err_msg.as_str()));
    }
}

#[test]
fn protocol_constants_and_empty_decode_rejection() {
    assert_eq!(META_ALPN, b"/iroh-meta/3");
    assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
    assert!(MAX_REQUEST_BYTES > 0);
    assert!(MAX_META_STREAMS_PER_CONNECTION > 0);
    assert!(decode_meta_exact::<MetaRequest>(&[]).is_err());
}
