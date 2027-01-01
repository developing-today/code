//! Property-based tests for `id_sync::meta_client` and `id_sync::protocol::decode_meta_exact`
//! (`expect_ok` error mapping, `capped_response_error` limit reporting, exact postcard
//! decoding rejecting trailing/truncated bytes, and protocol cap constants).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{META_ALPN, MetaRequest, MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

fn arb_meta_request() -> impl Strategy<Value = MetaRequest> {
    prop_oneof![
        any::<bool>().prop_map(|_| MetaRequest::List),
        "[a-zA-Z0-9._/-]{0,48}".prop_map(|filename| MetaRequest::Get { filename }),
        "[a-zA-Z0-9._/-]{0,48}".prop_map(|filename| MetaRequest::Delete { filename }),
        ("[a-zA-Z0-9._/-]{0,32}", "[a-zA-Z0-9._/-]{0,32}")
            .prop_map(|(from, to)| MetaRequest::Rename { from, to }),
        ("[a-zA-Z0-9._/-]{0,32}", "[a-zA-Z0-9._/-]{0,32}")
            .prop_map(|(from, to)| MetaRequest::Copy { from, to }),
    ]
}

fn arb_ok_meta_response() -> impl Strategy<Value = MetaResponse> {
    prop_oneof![
        any::<bool>().prop_map(|success| MetaResponse::Put { success }),
        any::<bool>().prop_map(|success| MetaResponse::Delete { success }),
        any::<bool>().prop_map(|success| MetaResponse::Rename { success }),
        any::<bool>().prop_map(|success| MetaResponse::Copy { success }),
        any::<bool>().prop_map(|success| MetaResponse::SetTag { success }),
        (any::<bool>(), any::<u32>())
            .prop_map(|(success, deleted)| MetaResponse::DelTag { success, deleted }),
        any::<bool>().prop_map(|_| MetaResponse::Get { hash: None }),
        any::<bool>().prop_map(|_| MetaResponse::List { items: Vec::new() }),
        any::<bool>().prop_map(|_| MetaResponse::Find {
            matches: Vec::new(),
        }),
    ]
}

proptest! {
    #[test]
    fn expect_ok_turns_error_into_err_preserving_message(message in "[ -~]{0,120}") {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .unwrap_err();
        prop_assert_eq!(err.to_string(), message);
    }

    #[test]
    fn expect_ok_passes_through_non_error_responses(resp in arb_ok_meta_response()) {
        let before = postcard::to_allocvec(&resp).unwrap();
        let passed = expect_ok(resp).unwrap();
        let after = postcard::to_allocvec(&passed).unwrap();
        prop_assert_eq!(before, after);
    }

    #[test]
    fn decode_meta_exact_roundtrips_requests_and_rejects_trailing_or_truncated(
        req in arb_meta_request(),
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let encoded = postcard::to_allocvec(&req).unwrap();
        let decoded: MetaRequest = decode_meta_exact(&encoded).unwrap();
        let reencoded = postcard::to_allocvec(&decoded).unwrap();
        prop_assert_eq!(&encoded, &reencoded);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let err = decode_meta_exact::<MetaRequest>(&with_trailing).unwrap_err();
        prop_assert!(err.to_string().contains("trailing bytes"));

        if encoded.len() > 1 {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(decode_meta_exact::<MetaRequest>(truncated).is_err());
        }
    }

    #[test]
    fn decode_meta_exact_roundtrips_responses_and_rejects_trailing(
        resp in arb_ok_meta_response(),
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let encoded = postcard::to_allocvec(&resp).unwrap();
        let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
        let reencoded = postcard::to_allocvec(&decoded).unwrap();
        prop_assert_eq!(&encoded, &reencoded);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        let err = decode_meta_exact::<MetaResponse>(&with_trailing).unwrap_err();
        prop_assert!(err.to_string().contains("trailing bytes"));
    }
}

#[test]
fn capped_response_error_and_protocol_constants() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    assert_eq!(META_ALPN, b"/iroh-meta/3");

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}
