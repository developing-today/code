//! Property-based audit suite for `id_sync::meta_client` (Run 176, Refs #4406, #1617).
//!
//! Covers:
//! - `expect_ok` exact error-message preservation on `MetaResponse::Error` and
//!   lossless pass-through across non-error `MetaResponse` variants,
//! - `capped_response_error` diagnostic mapping for `ReadToEndError::TooLong`,
//! - `MetaRequester` trait dispatch composed with `expect_ok`,
//! - `MAX_RESPONSE_BYTES` and `META_RESPONSE_TIMEOUT` boundary constants.

use std::future::Future;
use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaRequest, MetaResponse};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

struct MockRequester {
    reply: Option<MetaResponse>,
}

impl MetaRequester for MockRequester {
    fn request(&mut self, _req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        let resp = self.reply.take();
        async move { resp.ok_or_else(|| anyhow::anyhow!("mock requester had no queued response")) }
    }
}

fn run_async<F: Future>(fut: F) -> Result<F::Output, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| format!("build runtime failed: {err}"))?;
    Ok(rt.block_on(fut))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn expect_ok_turns_error_variant_into_err_preserving_exact_message(
        message in "[ -~]{0,128}",
    ) {
        let result = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match result {
            Err(err) => prop_assert_eq!(err.to_string(), message),
            Ok(_) => prop_assert!(false, "MetaResponse::Error must map to Err"),
        }
    }

    #[test]
    fn expect_ok_passes_through_non_error_variants_unchanged(
        flag in any::<bool>(),
        raw_hash in any::<Option<[u8; 32]>>(),
        kind in 0_u8..7_u8,
    ) {
        let expected_hash = raw_hash.map(Hash::from_bytes);
        let response = match kind {
            0 => MetaResponse::Put { success: flag },
            1 => MetaResponse::Get {
                hash: expected_hash,
            },
            2 => MetaResponse::Delete { success: flag },
            3 => MetaResponse::Rename { success: flag },
            4 => MetaResponse::Copy { success: flag },
            5 => MetaResponse::List { items: Vec::new() },
            _ => MetaResponse::Find {
                matches: Vec::new(),
            },
        };
        let passed = expect_ok(response)
            .map_err(|err| TestCaseError::fail(format!("non-error variant failed expect_ok: {err}")))?;
        let matches_expected = match (kind, passed) {
            (0, MetaResponse::Put { success }) => success == flag,
            (1, MetaResponse::Get { hash }) => hash == expected_hash,
            (2, MetaResponse::Delete { success }) => success == flag,
            (3, MetaResponse::Rename { success }) => success == flag,
            (4, MetaResponse::Copy { success }) => success == flag,
            (5, MetaResponse::List { items }) => items.is_empty(),
            (_, MetaResponse::Find { matches }) => matches.is_empty(),
            _ => false,
        };
        prop_assert!(matches_expected, "expect_ok altered response variant or payload");
    }

    #[test]
    fn mock_meta_requester_composes_cleanly_with_expect_ok(
        is_error in any::<bool>(),
        flag in any::<bool>(),
        msg in "[a-z0-9 _-]{1,48}",
    ) {
        let reply = if is_error {
            MetaResponse::Error {
                message: msg.clone(),
            }
        } else {
            MetaResponse::Put { success: flag }
        };
        let outcome = run_async(async move {
            let mut requester = MockRequester { reply: Some(reply) };
            let resp = requester.request(MetaRequest::List).await?;
            expect_ok(resp)
        });
        let inner = outcome.map_err(TestCaseError::fail)?;
        if is_error {
            match inner {
                Err(err) => prop_assert_eq!(err.to_string(), msg),
                Ok(_) => prop_assert!(false, "expected Err for MetaResponse::Error"),
            }
        } else {
            prop_assert!(matches!(inner, Ok(MetaResponse::Put { success }) if success == flag), "expected Put response with success == flag");
        }
    }
}

#[test]
fn capped_response_error_and_protocol_bounds_match_contract() -> Result<(), String> {
    if MAX_RESPONSE_BYTES != 64 * 1024 * 1024 {
        return Err(format!(
            "unexpected MAX_RESPONSE_BYTES: {MAX_RESPONSE_BYTES}"
        ));
    }
    if META_RESPONSE_TIMEOUT != Duration::from_secs(45) {
        return Err(format!(
            "unexpected META_RESPONSE_TIMEOUT: {META_RESPONSE_TIMEOUT:?}"
        ));
    }
    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    let expected_limit = MAX_RESPONSE_BYTES.to_string();
    if !rendered.contains("response too large") || !rendered.contains(&expected_limit) {
        return Err(format!(
            "capped_response_error(TooLong) missing diagnostic context: {rendered}"
        ));
    }
    Ok(())
}
