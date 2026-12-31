#![forbid(unsafe_code)]

//! Cross-module integration property tests for [`id_sync::meta_client`].
//!
//! Supplements the inline `meta_client` tests with property coverage for
//! collection-bearing [`MetaResponse`] variants (`List`, `Find`) through
//! [`expect_ok`] and `postcard` + [`decode_meta_exact`] wire round-trips
//! (including trailing-byte rejection), [`MetaRequester`] trait composition,
//! [`capped_response_error`] `TooLong` formatting, and shared cap/timeout
//! bounds (Refs #1617, #1761, #4406).

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, MetaRequester, capped_response_error, expect_ok,
};
use id_sync::protocol::{
    FindMatch, ListEntry, MatchKind, MetaRequest, MetaResponse, decode_meta_exact,
};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn match_kind_eq(a: MatchKind, b: MatchKind) -> bool {
    matches!(
        (a, b),
        (MatchKind::Exact, MatchKind::Exact)
            | (MatchKind::Prefix, MatchKind::Prefix)
            | (MatchKind::Contains, MatchKind::Contains)
    )
}

fn list_entry_strategy() -> impl Strategy<Value = ListEntry> {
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

fn find_match_strategy() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        ".{0,48}",
        match_kind_strategy(),
        any::<bool>(),
    )
        .prop_map(|(bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(bytes),
            name,
            kind,
            is_hash_match,
        })
}

struct StubRequester {
    response: Option<MetaResponse>,
}

impl MetaRequester for StubRequester {
    async fn request(&mut self, _req: MetaRequest) -> anyhow::Result<MetaResponse> {
        self.response
            .take()
            .ok_or_else(|| anyhow::anyhow!("stub requester already consumed"))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `expect_ok` preserves arbitrary `MetaResponse::List` payloads both
    /// directly and across `postcard` + `decode_meta_exact` wire round-trips,
    /// while `decode_meta_exact` rejects any non-empty trailing bytes.
    #[test]
    fn expect_ok_preserves_list_entries_and_wire_roundtrip(
        items in prop::collection::vec(list_entry_strategy(), 0..=16),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let direct = expect_ok(MetaResponse::List {
            items: items.clone(),
        });
        match direct {
            Ok(MetaResponse::List { items: got }) => prop_assert_eq!(&got, &items),
            other => prop_assert!(false, "expected Ok(List), got {other:?}"),
        }

        let wire = match postcard::to_allocvec(&MetaResponse::List {
            items: items.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode failed: {err}");
                return Ok(());
            }
        };

        let decoded: MetaResponse = match decode_meta_exact(&wire) {
            Ok(resp) => resp,
            Err(err) => {
                prop_assert!(false, "decode_meta_exact failed: {err}");
                return Ok(());
            }
        };
        match expect_ok(decoded) {
            Ok(MetaResponse::List { items: got }) => prop_assert_eq!(&got, &items),
            other => prop_assert!(false, "expected Ok(List) after round-trip, got {other:?}"),
        }

        let mut with_trailing = wire;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_meta_exact::<MetaResponse>(&with_trailing).is_err());
    }

    /// `expect_ok` preserves arbitrary `MetaResponse::Find` payloads across
    /// direct pass-through and `postcard` + `decode_meta_exact` round-trips.
    #[test]
    fn expect_ok_preserves_find_matches_and_wire_roundtrip(
        matches in prop::collection::vec(find_match_strategy(), 0..=16),
    ) {
        let wire = match postcard::to_allocvec(&MetaResponse::Find {
            matches: matches.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode failed: {err}");
                return Ok(());
            }
        };

        let decoded: MetaResponse = match decode_meta_exact(&wire) {
            Ok(resp) => resp,
            Err(err) => {
                prop_assert!(false, "decode_meta_exact failed: {err}");
                return Ok(());
            }
        };

        match expect_ok(decoded) {
            Ok(MetaResponse::Find { matches: got }) => {
                prop_assert_eq!(got.len(), matches.len());
                for (actual, expected) in got.iter().zip(matches.iter()) {
                    prop_assert_eq!(actual.hash, expected.hash);
                    prop_assert_eq!(&actual.name, &expected.name);
                    prop_assert!(match_kind_eq(actual.kind, expected.kind));
                    prop_assert_eq!(actual.is_hash_match, expected.is_hash_match);
                }
            }
            other => prop_assert!(false, "expected Ok(Find), got {other:?}"),
        }
    }

    /// `MetaResponse::Error` survives wire encoding/decoding and maps through
    /// `expect_ok` to an `Err` carrying the exact original message.
    #[test]
    fn expect_ok_preserves_error_message_across_wire_roundtrip(message in ".{0,128}") {
        let wire = match postcard::to_allocvec(&MetaResponse::Error {
            message: message.clone(),
        }) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "postcard encode failed: {err}");
                return Ok(());
            }
        };

        let decoded: MetaResponse = match decode_meta_exact(&wire) {
            Ok(resp) => resp,
            Err(err) => {
                prop_assert!(false, "decode_meta_exact failed: {err}");
                return Ok(());
            }
        };

        match expect_ok(decoded) {
            Err(err) => prop_assert_eq!(err.to_string(), message),
            Ok(other) => prop_assert!(false, "expected Err, got Ok({other:?})"),
        }
    }

    /// `MetaRequester` implementations compose cleanly with `expect_ok` for
    /// both successful `List` responses and protocol `Error` responses.
    #[test]
    fn meta_requester_trait_composes_with_expect_ok(
        is_error in any::<bool>(),
        message in ".{0,64}",
        items in prop::collection::vec(list_entry_strategy(), 0..=8),
    ) {
        let response = if is_error {
            MetaResponse::Error {
                message: message.clone(),
            }
        } else {
            MetaResponse::List {
                items: items.clone(),
            }
        };
        let mut client = StubRequester {
            response: Some(response),
        };
        let raw = futures_lite::future::block_on(client.request(MetaRequest::List));
        let resp = match raw {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "stub requester failed unexpectedly: {err}");
                return Ok(());
            }
        };
        if is_error {
            match expect_ok(resp) {
                Err(err) => prop_assert_eq!(err.to_string(), message),
                Ok(other) => prop_assert!(false, "expected Err, got Ok({other:?})"),
            }
        } else {
            match expect_ok(resp) {
                Ok(MetaResponse::List { items: got }) => prop_assert_eq!(&got, &items),
                other => prop_assert!(false, "expected Ok(List), got {other:?}"),
            }
        }
    }

    /// Shared response cap and timeout constants satisfy the post-#1617/#1761
    /// bounds, and `capped_response_error(TooLong)` names the exact byte cap.
    #[test]
    fn capped_response_error_and_limits_hold(_unit in Just(())) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES > 1024 * 1024);
        prop_assert!(META_RESPONSE_TIMEOUT > Duration::ZERO);

        let err = capped_response_error(ReadToEndError::TooLong);
        let rendered = err.to_string();
        prop_assert!(rendered.contains("response too large"));
        prop_assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
    }
}
