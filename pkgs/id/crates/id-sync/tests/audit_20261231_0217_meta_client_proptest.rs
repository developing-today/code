//! Property-based tests for `id_sync::meta_client`: `expect_ok` error/pass-through
//! semantics, `capped_response_error` `TooLong` mapping, and protocol response
//! size/timeout constants.

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn meta_client_constants_and_capped_response_error_match_spec() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn expect_ok_turns_meta_error_into_err_preserving_message(
        message in "[a-zA-Z0-9 _:/.,\-]{0,128}",
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        match expect_ok(resp) {
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Err for MetaResponse::Error, got {other:?}"
                )));
            }
            Err(err) => {
                prop_assert_eq!(err.to_string(), message);
            }
        }
    }

    #[test]
    fn expect_ok_passes_through_boolean_and_get_responses(
        flag in any::<bool>(),
        hash_bytes in prop::option::of(any::<[u8; 32]>()),
    ) {
        match expect_ok(MetaResponse::Put { success: flag }) {
            Ok(MetaResponse::Put { success }) => prop_assert_eq!(success, flag),
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected Put result: {other:?}"
                )));
            }
        }

        match expect_ok(MetaResponse::Delete { success: flag }) {
            Ok(MetaResponse::Delete { success }) => prop_assert_eq!(success, flag),
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected Delete result: {other:?}"
                )));
            }
        }

        match expect_ok(MetaResponse::Rename { success: flag }) {
            Ok(MetaResponse::Rename { success }) => prop_assert_eq!(success, flag),
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected Rename result: {other:?}"
                )));
            }
        }

        match expect_ok(MetaResponse::Copy { success: flag }) {
            Ok(MetaResponse::Copy { success }) => prop_assert_eq!(success, flag),
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected Copy result: {other:?}"
                )));
            }
        }

        let expected_hash = hash_bytes.map(Hash::from_bytes);
        match expect_ok(MetaResponse::Get { hash: expected_hash }) {
            Ok(MetaResponse::Get { hash }) => prop_assert_eq!(hash, expected_hash),
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected Get result: {other:?}"
                )));
            }
        }
    }
}
