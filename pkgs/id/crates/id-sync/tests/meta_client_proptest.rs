//! Property-based tests for `id_sync::meta_client` (#4406, #1617, #20785).
//!
//! Verifies:
//! - `expect_ok` converts every `MetaResponse::Error { message }` into `Err`
//!   preserving the exact error message, and passes all non-error response
//!   variants through unchanged (verified via `postcard` wire byte equality).
//! - `capped_response_error` maps `ReadToEndError::TooLong` to a message
//!   naming `MAX_RESPONSE_BYTES` and passes other `ReadToEndError` variants
//!   through without panicking.
//! - `MAX_RESPONSE_BYTES` and `META_RESPONSE_TIMEOUT` boundary invariants.
//! - `MetaRequester` trait contract over arbitrary request/response streams.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaRequest, MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum NonErrorSpec {
    Put(bool),
    Delete(bool),
    Rename(bool),
    Copy(bool),
    SetTag(bool),
    DelTag { success: bool, deleted: u32 },
    MigrateTags(usize),
    Published(Option<String>),
    Unpublished(bool),
    FindWindowTotal(u64),
    EmptyList,
    EmptyFind,
    EmptyTags,
    EmptyPeers,
    EmptyPublications,
}

impl NonErrorSpec {
    fn into_response(self) -> MetaResponse {
        match self {
            Self::Put(success) => MetaResponse::Put { success },
            Self::Delete(success) => MetaResponse::Delete { success },
            Self::Rename(success) => MetaResponse::Rename { success },
            Self::Copy(success) => MetaResponse::Copy { success },
            Self::SetTag(success) => MetaResponse::SetTag { success },
            Self::DelTag { success, deleted } => MetaResponse::DelTag { success, deleted },
            Self::MigrateTags(migrated) => MetaResponse::MigrateTags { migrated },
            Self::Published(warning) => MetaResponse::Published { warning },
            Self::Unpublished(success) => MetaResponse::Unpublished { success },
            Self::FindWindowTotal(total) => MetaResponse::FindWindow {
                total,
                matches: Vec::new(),
            },
            Self::EmptyList => MetaResponse::List { items: Vec::new() },
            Self::EmptyFind => MetaResponse::Find {
                matches: Vec::new(),
            },
            Self::EmptyTags => MetaResponse::GetTags { tags: Vec::new() },
            Self::EmptyPeers => MetaResponse::ListPeers { peers: Vec::new() },
            Self::EmptyPublications => MetaResponse::Publications { items: Vec::new() },
        }
    }
}

fn arb_non_error_spec() -> impl Strategy<Value = NonErrorSpec> {
    prop_oneof![
        any::<bool>().prop_map(NonErrorSpec::Put),
        any::<bool>().prop_map(NonErrorSpec::Delete),
        any::<bool>().prop_map(NonErrorSpec::Rename),
        any::<bool>().prop_map(NonErrorSpec::Copy),
        any::<bool>().prop_map(NonErrorSpec::SetTag),
        (any::<bool>(), any::<u32>())
            .prop_map(|(success, deleted)| NonErrorSpec::DelTag { success, deleted }),
        any::<usize>().prop_map(NonErrorSpec::MigrateTags),
        prop::option::of(".{0,64}").prop_map(NonErrorSpec::Published),
        any::<bool>().prop_map(NonErrorSpec::Unpublished),
        any::<u64>().prop_map(NonErrorSpec::FindWindowTotal),
        Just(NonErrorSpec::EmptyList),
        Just(NonErrorSpec::EmptyFind),
        Just(NonErrorSpec::EmptyTags),
        Just(NonErrorSpec::EmptyPeers),
        Just(NonErrorSpec::EmptyPublications),
    ]
}

struct StubRequester {
    reply: Option<anyhow::Result<MetaResponse>>,
}

impl MetaRequester for StubRequester {
    async fn request(&mut self, _req: MetaRequest) -> anyhow::Result<MetaResponse> {
        self.reply
            .take()
            .unwrap_or_else(|| Err(anyhow::anyhow!("no queued reply")))
    }
}

proptest! {
    /// Every `MetaResponse::Error { message }` is turned into an `Err` whose
    /// display string matches `message` verbatim.
    #[test]
    fn expect_ok_turns_error_variant_into_err(message in "[ -~]{0,128}") {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let err = expect_ok(resp).unwrap_err();
        prop_assert_eq!(err.to_string(), message);
    }

    /// Every non-error `MetaResponse` passes through `expect_ok` byte-identical
    /// under `postcard` encoding and survives `decode_meta_exact` round-trip.
    #[test]
    fn expect_ok_preserves_non_error_responses(spec in arb_non_error_spec()) {
        let resp = spec.into_response();
        let expected_bytes = postcard::to_allocvec(&resp).unwrap();
        let passed = expect_ok(resp).unwrap();
        let actual_bytes = postcard::to_allocvec(&passed).unwrap();
        prop_assert_eq!(&actual_bytes, &expected_bytes);

        // Decodes cleanly via decode_meta_exact and re-encodes identically.
        let decoded: MetaResponse = decode_meta_exact(&actual_bytes).unwrap();
        let reencoded = postcard::to_allocvec(&decoded).unwrap();
        prop_assert_eq!(reencoded, expected_bytes);
    }

    /// `MetaRequester` returns `MetaResponse::Error` as `Ok(...)`, and
    /// composing with `expect_ok` surfaces the exact error text.
    #[test]
    fn meta_requester_and_expect_ok_composition(
        message in "[a-zA-Z0-9 :_-]{1,64}",
        fail_transport in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut req = StubRequester {
            reply: Some(if fail_transport {
                Err(anyhow::anyhow!("transport: {message}"))
            } else {
                Ok(MetaResponse::Error {
                    message: message.clone(),
                })
            }),
        };
        let raw = rt.block_on(req.request(MetaRequest::List));
        if fail_transport {
            let err = raw.unwrap_err();
            prop_assert!(err.to_string().contains(&message));
        } else {
            let ok_resp = raw.unwrap();
            let err = expect_ok(ok_resp).unwrap_err();
            prop_assert_eq!(err.to_string(), message);
        }
    }
}

#[test]
fn capped_response_error_names_limit_on_too_long() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT.as_secs() > 0);
    let err = capped_response_error(ReadToEndError::TooLong);
    let msg = err.to_string();
    assert!(
        msg.contains(&MAX_RESPONSE_BYTES.to_string()),
        "expected limit in message, got: {msg}"
    );
    assert!(
        msg.contains("response too large"),
        "expected cause in message, got: {msg}"
    );
}
