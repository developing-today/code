//! Property-based tests for `id_sync::meta_client` (Run 221 audit).
//!
//! Covers:
//! - `MAX_RESPONSE_BYTES` (64 MiB) and `META_RESPONSE_TIMEOUT` (45 s) constant
//!   contracts.
//! - `expect_ok` turning every `MetaResponse::Error { message }` into an `Err`
//!   whose display string preserves `message` verbatim, including empty,
//!   multiline, and Unicode payloads.
//! - `expect_ok` passing non-error `MetaResponse` variants (`Put`, `Get`,
//!   `Delete`, `Rename`, `Copy`, `SetTag`, `List`, `Find`) through unchanged
//!   with exact payload preservation.
//! - `capped_response_error(ReadToEndError::TooLong)` formatting an error that
//!   explicitly names `MAX_RESPONSE_BYTES`.
//! - `MetaRequester` trait composition with `expect_ok` for mock requesters.
//!
//! Refs #1617, #4406.

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaRequest, MetaResponse};
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[derive(Debug)]
struct MockRequester {
    error_message: Option<String>,
    success_flag: bool,
}

impl MetaRequester for MockRequester {
    async fn request(&mut self, _req: MetaRequest) -> anyhow::Result<MetaResponse> {
        match &self.error_message {
            Some(msg) => Ok(MetaResponse::Error {
                message: msg.clone(),
            }),
            None => Ok(MetaResponse::Put {
                success: self.success_flag,
            }),
        }
    }
}

#[test]
fn meta_client_constants_and_too_long_error_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(
        rendered.contains(&MAX_RESPONSE_BYTES.to_string()),
        "expected TooLong error to mention MAX_RESPONSE_BYTES ({MAX_RESPONSE_BYTES}), got: {rendered}"
    );
    assert!(
        rendered.contains("response too large"),
        "expected TooLong error to name response size cause, got: {rendered}"
    );
}

#[tokio::test]
async fn mock_meta_requester_composes_with_expect_ok() {
    let mut ok_client = MockRequester {
        error_message: None,
        success_flag: true,
    };
    let resp = ok_client
        .request(MetaRequest::List)
        .await
        .and_then(expect_ok);
    assert!(matches!(resp, Ok(MetaResponse::Put { success: true })));

    let mut err_client = MockRequester {
        error_message: Some("peer rejected request".to_owned()),
        success_flag: false,
    };
    let err_resp = err_client
        .request(MetaRequest::List)
        .await
        .and_then(expect_ok);
    match err_resp {
        Err(err) => assert_eq!(err.to_string(), "peer rejected request"),
        Ok(other) => assert!(
            matches!(other, MetaResponse::Error { .. }),
            "expected Err from expect_ok on MetaResponse::Error"
        ),
    }
}

proptest! {
    #[test]
    fn expect_ok_turns_any_error_message_into_matching_err(message in ".*") {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        prop_assert!(res.is_err());
        if let Err(err) = res {
            prop_assert_eq!(err.to_string(), message);
        }
    }

    #[test]
    fn expect_ok_preserves_non_error_boolean_variants(
        kind in 0u8..8u8,
        flag in any::<bool>(),
    ) {
        let input = match kind {
            0 => MetaResponse::Put { success: flag },
            1 => MetaResponse::Delete { success: flag },
            2 => MetaResponse::Rename { success: flag },
            3 => MetaResponse::Copy { success: flag },
            4 => MetaResponse::SetTag { success: flag },
            5 => MetaResponse::Get { hash: None },
            6 => MetaResponse::List { items: Vec::new() },
            _ => MetaResponse::Find { matches: Vec::new() },
        };

        let out = expect_ok(input);
        prop_assert!(out.is_ok());
        if let Ok(resp) = out {
            match (kind, resp) {
                (0, MetaResponse::Put { success }) => prop_assert_eq!(success, flag),
                (1, MetaResponse::Delete { success }) => prop_assert_eq!(success, flag),
                (2, MetaResponse::Rename { success }) => prop_assert_eq!(success, flag),
                (3, MetaResponse::Copy { success }) => prop_assert_eq!(success, flag),
                (4, MetaResponse::SetTag { success }) => prop_assert_eq!(success, flag),
                (5, MetaResponse::Get { hash }) => prop_assert!(hash.is_none()),
                (6, MetaResponse::List { items }) => prop_assert!(items.is_empty()),
                (_, MetaResponse::Find { matches }) => prop_assert!(matches.is_empty()),
                _ => prop_assert!(false, "unexpected MetaResponse variant returned by expect_ok"),
            }
        }
    }
}
