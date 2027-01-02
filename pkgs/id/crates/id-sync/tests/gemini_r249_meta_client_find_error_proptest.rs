//! Complementary `MetaResponse::Find` and `MetaResponse::Error` property-based
//! tests for `id_sync::meta_client`
//! (Run 249, `2027-01-02T02:34:56Z`; Refs #4406, Refs #1617).
//!
//! Covers `expect_ok` exact error-message preservation across arbitrary UTF-8
//! `MetaResponse::Error` payloads, `MetaResponse::Find` wire round-trips across
//! all `MatchKind` variants and match counts, and strict rejection of truncated
//! wire frames via `decode_meta_exact`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::meta_client::expect_ok;
use id_sync::protocol::{FindMatch, MatchKind, MetaResponse, decode_meta_exact};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn match_kind_strategy() -> impl Strategy<Value = MatchKind> {
    prop_oneof![
        Just(MatchKind::Exact),
        Just(MatchKind::Prefix),
        Just(MatchKind::Contains),
    ]
}

fn find_match_strategy() -> impl Strategy<Value = FindMatch> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9._/-]{0,24}",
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

#[test]
fn empty_find_response_passes_expect_ok_and_round_trips() {
    let passed = expect_ok(MetaResponse::Find {
        matches: Vec::new(),
    })
    .unwrap();
    let encoded = postcard::to_allocvec(&passed).unwrap();
    let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
    assert!(matches!(decoded, MetaResponse::Find { matches } if matches.is_empty()));
}

proptest! {
    /// `expect_ok` converts every `MetaResponse::Error { message }` into an
    /// `Err` whose displayed string equals `message` verbatim.
    #[test]
    fn expect_ok_preserves_error_message_verbatim(message in ".{0,128}") {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .unwrap_err();
        prop_assert_eq!(err.to_string(), message);
    }

    /// `MetaResponse::Find` passes through `expect_ok` and round-trips every
    /// `FindMatch` field losslessly through postcard + `decode_meta_exact`.
    #[test]
    fn find_response_passes_expect_ok_and_round_trips(
        matches in prop::collection::vec(find_match_strategy(), 0..=16),
    ) {
        let passed = expect_ok(MetaResponse::Find {
            matches: matches.clone(),
        })
        .unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
        match decoded {
            MetaResponse::Find { matches: out } => {
                prop_assert_eq!(out.len(), matches.len());
                for (got, want) in out.iter().zip(matches.iter()) {
                    prop_assert_eq!(got.hash, want.hash);
                    prop_assert_eq!(&got.name, &want.name);
                    prop_assert_eq!(got.kind, want.kind);
                    prop_assert_eq!(got.is_hash_match, want.is_hash_match);
                }
            }
            other => prop_assert!(false, "expected MetaResponse::Find, got {other:?}"),
        }
    }

    /// Any proper prefix of an encoded `MetaResponse::Find` with at least one
    /// match is rejected by `decode_meta_exact` without panicking.
    #[test]
    fn truncated_find_response_rejected_without_panic(
        matches in prop::collection::vec(find_match_strategy(), 1..=6),
        cut_ratio in 0usize..100usize,
    ) {
        let encoded = postcard::to_allocvec(&MetaResponse::Find { matches }).unwrap();
        let cut = (encoded.len() * cut_ratio) / 100;
        if cut < encoded.len() {
            prop_assert!(decode_meta_exact::<MetaResponse>(&encoded[..cut]).is_err());
        }
    }
}
