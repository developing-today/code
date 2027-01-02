//! Complementary boundary property-based audit tests for `id_sync::meta_client`
//! (Run 238, `2027-01-01T15:38:00Z`; Refs #4406, Refs #1617).
//!
//! Focuses on contract constants, `expect_ok` error-vs-passthrough invariants,
//! `capped_response_error` diagnostic mapping for `ReadToEndError::TooLong`,
//! and exact postcard wire decoding boundaries via `decode_meta_exact`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{FindMatch, ListEntry, MatchKind, MetaResponse, decode_meta_exact};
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
        proptest::option::of(".{0,32}"),
        proptest::option::of(any::<u64>()),
    )
        .prop_map(|(hash_bytes, name, origin, uploaded_at)| ListEntry {
            hash: Hash::from_bytes(hash_bytes),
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
        .prop_map(|(hash_bytes, name, kind, is_hash_match)| FindMatch {
            hash: Hash::from_bytes(hash_bytes),
            name,
            kind,
            is_hash_match,
        })
}

#[test]
fn meta_client_constants_match_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
}

#[test]
fn capped_response_error_names_limit_for_too_long() {
    let err = capped_response_error(ReadToEndError::TooLong);
    let msg = err.to_string();
    assert!(
        msg.contains("response too large"),
        "unexpected message: {msg}"
    );
    assert!(
        msg.contains(&MAX_RESPONSE_BYTES.to_string()),
        "expected byte cap in message: {msg}"
    );
}

proptest! {
    /// `expect_ok` turns `MetaResponse::Error` into an `Err` preserving the exact
    /// message payload, while non-error variants pass through unchanged.
    #[test]
    fn expect_ok_error_message_preserved(message in ".{0,128}") {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("MetaResponse::Error must return Err");
        prop_assert_eq!(err.to_string(), message);
    }

    /// `MetaResponse::Put` and `MetaResponse::Delete` pass through `expect_ok`
    /// and round-trip through `decode_meta_exact` while rejecting trailing bytes.
    #[test]
    fn put_and_delete_round_trip_and_reject_trailing_bytes(
        success in any::<bool>(),
        trailer in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let resp = MetaResponse::Put { success };
        let passed = expect_ok(resp).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded = decode_meta_exact(&encoded).unwrap();
        let is_put = matches!(decoded, MetaResponse::Put { success: s } if s == success);
        prop_assert!(is_put);

        let delete = expect_ok(MetaResponse::Delete { success }).unwrap();
        let delete_encoded = postcard::to_allocvec(&delete).unwrap();
        let delete_decoded = decode_meta_exact(&delete_encoded).unwrap();
        let is_delete =
            matches!(delete_decoded, MetaResponse::Delete { success: s } if s == success);
        prop_assert!(is_delete);

        let mut with_tail = encoded;
        with_tail.extend_from_slice(&trailer);
        prop_assert!(decode_meta_exact::<MetaResponse>(&with_tail).is_err());
    }

    /// `MetaResponse::List` survives `expect_ok` and exact postcard round-trip
    /// with arbitrary `Hash`, name, origin, and `u64` timestamp boundaries.
    #[test]
    fn list_response_round_trip(
        items in prop::collection::vec(arb_list_entry(), 0..12),
    ) {
        let resp = MetaResponse::List {
            items: items.clone(),
        };
        let passed = expect_ok(resp).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded = decode_meta_exact(&encoded).unwrap();
        match decoded {
            MetaResponse::List { items: out } => {
                prop_assert_eq!(out.len(), items.len());
                for (a, b) in out.iter().zip(items.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(&a.origin, &b.origin);
                    prop_assert_eq!(a.uploaded_at, b.uploaded_at);
                }
            }
            other => prop_assert!(false, "unexpected variant: {other:?}"),
        }
    }

    /// `MetaResponse::Find` preserves match order, hash flags, and `MatchKind`.
    #[test]
    fn find_response_preserves_order_and_kind(
        matches in prop::collection::vec(arb_find_match(), 0..12),
    ) {
        let resp = MetaResponse::Find {
            matches: matches.clone(),
        };
        let passed = expect_ok(resp).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded = decode_meta_exact(&encoded).unwrap();
        match decoded {
            MetaResponse::Find { matches: out } => {
                prop_assert_eq!(out.len(), matches.len());
                for (a, b) in out.iter().zip(matches.iter()) {
                    prop_assert_eq!(a.hash, b.hash);
                    prop_assert_eq!(&a.name, &b.name);
                    prop_assert_eq!(a.kind, b.kind);
                    prop_assert_eq!(a.is_hash_match, b.is_hash_match);
                }
            }
            other => prop_assert!(false, "unexpected variant: {other:?}"),
        }
    }

    /// Truncating any encoded `MetaResponse::DelTag` frame must fail cleanly.
    #[test]
    fn del_tag_truncated_frame_rejected(
        success in any::<bool>(),
        deleted in any::<u32>(),
        cut in 0usize..8usize,
    ) {
        let encoded = postcard::to_allocvec(&MetaResponse::DelTag { success, deleted }).unwrap();
        if cut < encoded.len() {
            prop_assert!(decode_meta_exact::<MetaResponse>(&encoded[..cut]).is_err());
        }
    }
}
