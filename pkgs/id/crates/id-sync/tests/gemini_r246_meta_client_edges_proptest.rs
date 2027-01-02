//! Complementary edge-case property-based tests for `id_sync::meta_client`
//! (Run 246, `2027-01-01T23:44:03Z`; Refs #4406, Refs #1617).
//!
//! Focuses on `MetaResponse::Error` round-trips including unicode and empty
//! strings, `expect_ok` error preservation, and `decode_meta_exact` rejection
//! of truncated `Error` wire frames.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::meta_client::{MAX_RESPONSE_BYTES, capped_response_error, expect_ok};
use id_sync::protocol::{ListEntry, MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn too_long_error_mentions_limit_and_cause() {
    let msg = capped_response_error(ReadToEndError::TooLong).to_string();
    assert!(msg.contains("response too large"), "unexpected: {msg}");
    assert!(
        msg.contains(&MAX_RESPONSE_BYTES.to_string()),
        "missing byte cap: {msg}"
    );
}

proptest! {
    /// `MetaResponse::Error` round-trips through `decode_meta_exact` and is
    /// always turned into an `Err` preserving the exact message by `expect_ok`.
    #[test]
    fn error_variant_wire_round_trip_and_expect_ok_refusal(
        message in "[\\s\\S]{0,128}",
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let encoded = postcard::to_allocvec(&resp).unwrap();
        let decoded = decode_meta_exact(&encoded).unwrap();
        prop_assert!(
            matches!(&decoded, MetaResponse::Error { message: m } if m == &message),
            "assertion failed"
        );

        let err = expect_ok(decoded).expect_err("Error variant must return Err");
        prop_assert_eq!(err.to_string(), message);
    }

    /// Truncating any non-empty encoded `MetaResponse::Error` frame fails cleanly.
    #[test]
    fn truncated_error_frame_rejected(
        message in ".{1,64}",
        cut_ratio in 0usize..99usize,
    ) {
        let encoded = postcard::to_allocvec(&MetaResponse::Error { message }).unwrap();
        let cut = (encoded.len() * cut_ratio) / 100;
        if cut < encoded.len() {
            prop_assert!(decode_meta_exact::<MetaResponse>(&encoded[..cut]).is_err());
        }
    }

    /// `MetaResponse::List` with a single-entry boundary payload
    /// preserves `uploaded_at` `u64::MIN`/`u64::MAX` boundaries and `origin`.
    #[test]
    fn list_single_entry_timestamp_boundaries(
        hash_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9._/-]{0,40}",
        origin in proptest::option::of("[a-zA-Z0-9]{0,24}"),
        uploaded_at in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            Just(Some(u64::MAX)),
            any::<u64>().prop_map(Some),
        ],
    ) {
        let entry = ListEntry {
            hash: Hash::from_bytes(hash_bytes),
            name: name.clone(),
            origin: origin.clone(),
            uploaded_at,
        };
        let resp = MetaResponse::List { items: vec![entry] };
        let passed = expect_ok(resp).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded = decode_meta_exact(&encoded).unwrap();
        match decoded {
            MetaResponse::List { items } => {
                prop_assert_eq!(items.len(), 1);
                prop_assert_eq!(items[0].hash, Hash::from_bytes(hash_bytes));
                prop_assert_eq!(&items[0].name, &name);
                prop_assert_eq!(&items[0].origin, &origin);
                prop_assert_eq!(items[0].uploaded_at, uploaded_at);
            }
            other => prop_assert!(false, "unexpected variant: {other:?}"),
        }
    }
}
