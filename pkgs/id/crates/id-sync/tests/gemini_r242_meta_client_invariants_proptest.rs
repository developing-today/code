//! Complementary invariant property-based tests for `id_sync::meta_client`
//! (Run 242, `2027-01-01T19:34:51Z`; Refs #4406, Refs #1617).
//!
//! Focuses on `expect_ok` passthrough identity for `Get`, `Rename`, `Copy`,
//! `SetTag`, and `MigrateTags` responses, exact postcard wire round-trips,
//! and strict empty-buffer rejection via `decode_meta_exact`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn empty_wire_buffer_rejected_and_cap_is_sixty_four_mib() {
    assert!(decode_meta_exact::<MetaResponse>(&[]).is_err());
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT.as_secs() >= 45);
    let err = capped_response_error(ReadToEndError::TooLong);
    assert!(err.to_string().contains(&MAX_RESPONSE_BYTES.to_string()));
}

proptest! {
    /// `MetaResponse::Get` with `None` or arbitrary 32-byte `Hash` passes
    /// through `expect_ok` and round-trips losslessly through `decode_meta_exact`.
    #[test]
    fn get_response_round_trip(hash_bytes in proptest::option::of(any::<[u8; 32]>())) {
        let hash = hash_bytes.map(Hash::from_bytes);
        let passed = expect_ok(MetaResponse::Get { hash }).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
        let matched = matches!(decoded, MetaResponse::Get { hash: out } if out == hash);
        prop_assert!(matched);
    }

    /// `Rename`, `Copy`, and `SetTag` boolean outcomes pass through `expect_ok`
    /// and reject any appended trailing byte during exact wire decoding.
    #[test]
    fn bool_responses_round_trip_and_reject_trailing_byte(
        success in any::<bool>(),
        extra in any::<u8>(),
    ) {
        let variants = [
            MetaResponse::Rename { success },
            MetaResponse::Copy { success },
            MetaResponse::SetTag { success },
        ];
        for resp in variants {
            let passed = expect_ok(resp).unwrap();
            let mut encoded = postcard::to_allocvec(&passed).unwrap();
            let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
            let matched = match decoded {
                MetaResponse::Rename { success: s }
                | MetaResponse::Copy { success: s }
                | MetaResponse::SetTag { success: s } => s == success,
                _ => false,
            };
            prop_assert!(matched);
            encoded.push(extra);
            prop_assert!(decode_meta_exact::<MetaResponse>(&encoded).is_err());
        }
    }

    /// `MetaResponse::MigrateTags` preserves `usize` boundary counts through
    /// `expect_ok` and exact postcard decoding.
    #[test]
    fn migrate_tags_count_round_trip(
        migrated in prop_oneof![Just(0usize), Just(1usize), any::<usize>()],
    ) {
        let passed = expect_ok(MetaResponse::MigrateTags { migrated }).unwrap();
        let encoded = postcard::to_allocvec(&passed).unwrap();
        let decoded: MetaResponse = decode_meta_exact(&encoded).unwrap();
        let matched = matches!(decoded, MetaResponse::MigrateTags { migrated: m } if m == migrated);
        prop_assert!(matched);
    }
}
