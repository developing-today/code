//! Property-based tests for [`id_sync::meta_client`] response handling and
//! bounds (Run 217 audit, Refs #1617 #1761).
//!
//! Covers:
//! - [`expect_ok`] exact message propagation on [`MetaResponse::Error`] across
//!   arbitrary UTF-8 strings (including empty strings and punctuation);
//! - [`expect_ok`] lossless pass-through for non-error [`MetaResponse`]
//!   variants across arbitrary payloads;
//! - [`capped_response_error`] naming [`MAX_RESPONSE_BYTES`] on
//!   [`ReadToEndError::TooLong`];
//! - Shared constant bounds ([`MAX_RESPONSE_BYTES`] and
//!   [`META_RESPONSE_TIMEOUT`]).

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn shared_meta_client_bounds_match_documented_limits() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert_eq!(
        rendered,
        format!("response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit")
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `expect_ok` turns every `MetaResponse::Error` into an `Err` whose
    /// Display string equals the exact server message.
    #[test]
    fn expect_ok_maps_error_response_to_exact_message(message in ".*") {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match res {
            Err(err) => prop_assert_eq!(err.to_string(), message),
            Ok(_) => return Err(TestCaseError::fail("MetaResponse::Error must map to Err")),
        }
    }

    /// `expect_ok` passes non-error `MetaResponse` variants through unchanged
    /// across arbitrary booleans, hashes, counters, and warnings.
    #[test]
    fn expect_ok_preserves_non_error_variants(
        flag in any::<bool>(),
        hash_opt in prop::option::of(any::<[u8; 32]>()),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
        warning in prop::option::of(".*"),
    ) {
        let hash = hash_opt.map(Hash::from_bytes);

        match expect_ok(MetaResponse::Put { success: flag }) {
            Ok(MetaResponse::Put { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("Put variant did not pass through")),
        }
        match expect_ok(MetaResponse::Get { hash }) {
            Ok(MetaResponse::Get { hash: got }) => prop_assert_eq!(got, hash),
            _ => return Err(TestCaseError::fail("Get variant did not pass through")),
        }
        match expect_ok(MetaResponse::Delete { success: flag }) {
            Ok(MetaResponse::Delete { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("Delete variant did not pass through")),
        }
        match expect_ok(MetaResponse::Rename { success: flag }) {
            Ok(MetaResponse::Rename { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("Rename variant did not pass through")),
        }
        match expect_ok(MetaResponse::Copy { success: flag }) {
            Ok(MetaResponse::Copy { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("Copy variant did not pass through")),
        }
        match expect_ok(MetaResponse::SetTag { success: flag }) {
            Ok(MetaResponse::SetTag { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("SetTag variant did not pass through")),
        }
        match expect_ok(MetaResponse::DelTag { success: flag, deleted }) {
            Ok(MetaResponse::DelTag { success, deleted: d }) => {
                prop_assert_eq!(success, flag);
                prop_assert_eq!(d, deleted);
            }
            _ => return Err(TestCaseError::fail("DelTag variant did not pass through")),
        }
        match expect_ok(MetaResponse::MigrateTags { migrated }) {
            Ok(MetaResponse::MigrateTags { migrated: m }) => prop_assert_eq!(m, migrated),
            _ => return Err(TestCaseError::fail("MigrateTags variant did not pass through")),
        }
        match expect_ok(MetaResponse::Published { warning: warning.clone() }) {
            Ok(MetaResponse::Published { warning: w }) => prop_assert_eq!(w, warning),
            _ => return Err(TestCaseError::fail("Published variant did not pass through")),
        }
        match expect_ok(MetaResponse::Unpublished { success: flag }) {
            Ok(MetaResponse::Unpublished { success }) => prop_assert_eq!(success, flag),
            _ => return Err(TestCaseError::fail("Unpublished variant did not pass through")),
        }
    }
}
