//! Property-based integration tests for [`id_sync::meta_client`].
//!
//! Covers the public wire-client surface of `pkgs/id/crates/id-sync/src/meta_client.rs`
//! from the external crate boundary:
//! - Response-cap and timeout constants (`MAX_RESPONSE_BYTES`, `META_RESPONSE_TIMEOUT`)
//!   and `capped_response_error(ReadToEndError::TooLong)` diagnostics (Refs #1617, #1761).
//! - `expect_ok` pass-through for collection-bearing `MetaResponse` variants (`List`,
//!   `Find`, `GetTags`, `SearchTags`, `ListPeers`, `AbuseCounters`) and verbatim error
//!   propagation for arbitrary UTF-8 messages including format-like `{braces}`.
//! - `MetaRequester` trait contract (`MetaResponse::Error` returned as `Ok` from
//!   `request` and converted to `Err` only via `expect_ok`).
//! - `postcard` + `decode_meta_exact` lossless round-trip and trailing-byte rejection
//!   for `MetaResponse::List` and `MetaResponse::Find` payloads (Refs #4406).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use std::future::Future;
use std::time::Duration;

use anyhow::Result;
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn arb_match_kind() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn arb_list_entry() -> impl Strategy<Value = ListEntry> {
    (
        any::<[u8; 32]>(),
        ".{0,48}",
        prop::option::of(".{0,32}"),
        prop::option::of(any::<u64>()),
    )
        .prop_map(|(bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(bytes),
            name,
            origin,
            uploaded_at,
        })
}

fn arb_find_match() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        ".{0,48}",
        arb_match_kind(),
        any::<bool>(),
    )
        .prop_map(|(bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(bytes),
            name,
            kind,
            is_hash_match,
        })
}

fn find_matches_equal(lhs: &[FindMatch], rhs: &[FindMatch]) -> bool {
    lhs.len() == rhs.len()
        && lhs.iter().zip(rhs.iter()).all(|(a, b)| {
            a.hash == b.hash
                && a.name == b.name
                && a.kind == b.kind
                && a.is_hash_match == b.is_hash_match
        })
}

#[derive(Debug)]
struct MockMetaRequester {
    next_response: Option<MetaResponse>,
    recorded: Vec<MetaRequest>,
}

impl MockMetaRequester {
    const fn new(response: MetaResponse) -> Self {
        Self {
            next_response: Some(response),
            recorded: Vec::new(),
        }
    }
}

impl MetaRequester for MockMetaRequester {
    fn request(&mut self, req: MetaRequest) -> impl Future<Output = Result<MetaResponse>> {
        self.recorded.push(req);
        let resp = self.next_response.take().unwrap_or(MetaResponse::Error {
            message: String::from("mock requester exhausted"),
        });
        async move { Ok(resp) }
    }
}

#[test]
fn response_cap_and_timeout_constants_and_too_long_diagnostic() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(MAX_RESPONSE_BYTES > 64 * 1024);
    assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    assert!(!META_RESPONSE_TIMEOUT.is_zero());

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert_eq!(
        rendered,
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
    assert!(rendered.contains("67108864"));
}

#[test]
fn expect_ok_passes_empty_collection_variants_unchanged() {
    assert!(matches!(
        expect_ok(MetaResponse::GetTags { tags: Vec::new() }).unwrap(),
        MetaResponse::GetTags { tags } if tags.is_empty()
    ));
    assert!(matches!(
        expect_ok(MetaResponse::SearchTags { tags: Vec::new() }).unwrap(),
        MetaResponse::SearchTags { tags } if tags.is_empty()
    ));
    assert!(matches!(
        expect_ok(MetaResponse::ListPeers { peers: Vec::new() }).unwrap(),
        MetaResponse::ListPeers { peers } if peers.is_empty()
    ));
    assert!(matches!(
        expect_ok(MetaResponse::AbuseCounters {
            rows: Vec::new(),
            policy: None,
        })
        .unwrap(),
        MetaResponse::AbuseCounters { rows, policy } if rows.is_empty() && policy.is_none()
    ));
}

proptest! {
    #[test]
    fn expect_ok_passes_list_variant_intact(
        items in prop::collection::vec(arb_list_entry(), 0..16),
    ) {
        let expected = items.clone();
        let out = expect_ok(MetaResponse::List { items })
            .expect("MetaResponse::List must pass through expect_ok");
        match out {
            MetaResponse::List { items: got } => prop_assert_eq!(got, expected),
            other => prop_assert!(false, "expected List variant, got {other:?}"),
        }
    }

    #[test]
    fn expect_ok_passes_find_variant_intact(
        matches in prop::collection::vec(arb_find_match(), 0..16),
    ) {
        let expected = matches.clone();
        let out = expect_ok(MetaResponse::Find { matches })
            .expect("MetaResponse::Find must pass through expect_ok");
        match out {
            MetaResponse::Find { matches: got } => {
                prop_assert!(
                    find_matches_equal(&got, &expected),
                    "Find matches drifted across expect_ok"
                );
            }
            other => prop_assert!(false, "expected Find variant, got {other:?}"),
        }
    }

    #[test]
    fn expect_ok_preserves_error_message_with_braces_verbatim(
        prefix in ".*",
        inner in ".*",
        suffix in ".*",
    ) {
        let message = format!("{prefix}{{{inner}}}{suffix}");
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("MetaResponse::Error must map to Err");
        prop_assert_eq!(err.to_string(), message);
    }

    #[test]
    fn meta_requester_trait_composes_with_expect_ok(
        filename in ".{0,48}",
        hash_bytes in any::<[u8; 32]>(),
        is_error in any::<bool>(),
        err_msg in ".{0,64}",
        put_ok in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("current-thread tokio runtime");
        let hash = Hash::from_bytes(hash_bytes);
        let req = MetaRequest::Put {
            filename: filename.clone(),
            hash,
        };
        let planned = if is_error {
            MetaResponse::Error {
                message: err_msg.clone(),
            }
        } else {
            MetaResponse::Put { success: put_ok }
        };
        let mut client = MockMetaRequester::new(planned);

        let raw = rt
            .block_on(client.request(req))
            .expect("MetaRequester::request must return Ok even for MetaResponse::Error");

        prop_assert_eq!(client.recorded.len(), 1);
        match &client.recorded[0] {
            MetaRequest::Put {
                filename: sent_name,
                hash: sent_hash,
            } => {
                prop_assert_eq!(sent_name, &filename);
                prop_assert_eq!(*sent_hash, hash);
            }
            other => prop_assert!(false, "recorded unexpected request: {other:?}"),
        }

        if is_error {
            let err = expect_ok(raw).expect_err("expect_ok must turn MetaResponse::Error into Err");
            prop_assert_eq!(err.to_string(), err_msg);
        } else {
            let ok = expect_ok(raw).expect("expect_ok must preserve non-error response");
            match ok {
                MetaResponse::Put { success } => prop_assert_eq!(success, put_ok),
                other => prop_assert!(false, "expected Put variant, got {other:?}"),
            }
        }
    }

    #[test]
    fn list_response_postcard_roundtrip_and_trailing_byte_rejection(
        items in prop::collection::vec(arb_list_entry(), 0..12),
        trailing in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let expected = items.clone();
        let wire = postcard::to_allocvec(&MetaResponse::List { items })
            .expect("postcard encode of MetaResponse::List");
        prop_assert!(wire.len() <= MAX_RESPONSE_BYTES);

        let decoded: MetaResponse = decode_meta_exact(&wire)
            .expect("decode_meta_exact must decode exact MetaResponse::List bytes");
        match decoded {
            MetaResponse::List { items: got } => prop_assert_eq!(got, expected),
            other => prop_assert!(false, "expected List variant, got {other:?}"),
        }

        let mut extended = wire;
        extended.extend_from_slice(&trailing);
        let err = decode_meta_exact::<MetaResponse>(&extended)
            .expect_err("decode_meta_exact must reject trailing bytes");
        prop_assert!(err.to_string().contains("trailing bytes"));
    }

    #[test]
    fn find_response_postcard_roundtrip_and_trailing_byte_rejection(
        matches in prop::collection::vec(arb_find_match(), 0..12),
        trailing in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let expected = matches.clone();
        let wire = postcard::to_allocvec(&MetaResponse::Find { matches })
            .expect("postcard encode of MetaResponse::Find");
        prop_assert!(wire.len() <= MAX_RESPONSE_BYTES);

        let decoded: MetaResponse = decode_meta_exact(&wire)
            .expect("decode_meta_exact must decode exact MetaResponse::Find bytes");
        match decoded {
            MetaResponse::Find { matches: got } => {
                prop_assert!(
                    find_matches_equal(&got, &expected),
                    "Find matches drifted across postcard roundtrip"
                );
            }
            other => prop_assert!(false, "expected Find variant, got {other:?}"),
        }

        let mut extended = wire;
        extended.extend_from_slice(&trailing);
        let err = decode_meta_exact::<MetaResponse>(&extended)
            .expect_err("decode_meta_exact must reject trailing bytes");
        prop_assert!(err.to_string().contains("trailing bytes"));
    }
}
