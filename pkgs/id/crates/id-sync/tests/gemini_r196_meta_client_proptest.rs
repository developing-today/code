//! Property-based tests for `id_sync::meta_client` response validation,
//! capped-read error formatting, and wire constants (Run 196, Refs #4406, Refs #5345).

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::SecretKey;
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn meta_client_constants_match_documented_limits() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
}

#[test]
fn capped_response_error_too_long_names_exact_byte_limit() {
    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}

proptest! {
    #[test]
    fn expect_ok_converts_error_variant_preserving_exact_message(
        message in "[^\r\n]{0,120}",
    ) {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match res {
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected Err for MetaResponse::Error, got Ok({other:?})"
                )));
            }
            Err(err) => {
                prop_assert_eq!(err.to_string(), message);
            }
        }
    }

    #[test]
    fn expect_ok_passes_boolean_and_count_variants_through_unchanged(
        success in any::<bool>(),
        deleted in any::<u32>(),
        migrated in 0usize..10_000usize,
        hash_bytes in any::<Option<[u8; 32]>>(),
    ) {
        let out_put = expect_ok(MetaResponse::Put { success })
            .map_err(|e| TestCaseError::fail(format!("Put rejected: {e:#}")))?;
        match out_put {
            MetaResponse::Put { success: got } => prop_assert_eq!(got, success),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let expected_hash = hash_bytes.map(Hash::from_bytes);
        let out_get = expect_ok(MetaResponse::Get { hash: expected_hash })
            .map_err(|e| TestCaseError::fail(format!("Get rejected: {e:#}")))?;
        match out_get {
            MetaResponse::Get { hash } => prop_assert_eq!(hash, expected_hash),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_del = expect_ok(MetaResponse::Delete { success })
            .map_err(|e| TestCaseError::fail(format!("Delete rejected: {e:#}")))?;
        match out_del {
            MetaResponse::Delete { success: got } => prop_assert_eq!(got, success),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_ren = expect_ok(MetaResponse::Rename { success })
            .map_err(|e| TestCaseError::fail(format!("Rename rejected: {e:#}")))?;
        match out_ren {
            MetaResponse::Rename { success: got } => prop_assert_eq!(got, success),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_copy = expect_ok(MetaResponse::Copy { success })
            .map_err(|e| TestCaseError::fail(format!("Copy rejected: {e:#}")))?;
        match out_copy {
            MetaResponse::Copy { success: got } => prop_assert_eq!(got, success),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_set = expect_ok(MetaResponse::SetTag { success })
            .map_err(|e| TestCaseError::fail(format!("SetTag rejected: {e:#}")))?;
        match out_set {
            MetaResponse::SetTag { success: got } => prop_assert_eq!(got, success),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_del_tag = expect_ok(MetaResponse::DelTag { success, deleted })
            .map_err(|e| TestCaseError::fail(format!("DelTag rejected: {e:#}")))?;
        match out_del_tag {
            MetaResponse::DelTag {
                success: got_s,
                deleted: got_d,
            } => {
                prop_assert_eq!(got_s, success);
                prop_assert_eq!(got_d, deleted);
            }
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }

        let out_mig = expect_ok(MetaResponse::MigrateTags { migrated })
            .map_err(|e| TestCaseError::fail(format!("MigrateTags rejected: {e:#}")))?;
        match out_mig {
            MetaResponse::MigrateTags { migrated: got } => prop_assert_eq!(got, migrated),
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }
    }

    #[test]
    fn expect_ok_preserves_whoami_and_postcard_wire_roundtrip(
        seed in any::<[u8; 32]>(),
        version in "[0-9a-zA-Z._-]{1,32}",
        can_write in any::<bool>(),
        open_writes in any::<bool>(),
    ) {
        let node_id = SecretKey::from_bytes(&seed).public();
        let passed = expect_ok(MetaResponse::Whoami {
            node_id,
            version: version.clone(),
            can_write,
            open_writes,
        })
        .map_err(|e| TestCaseError::fail(format!("Whoami rejected: {e:#}")))?;

        let wire = postcard::to_allocvec(&passed)
            .map_err(|e| TestCaseError::fail(format!("postcard encode failed: {e}")))?;
        let decoded: MetaResponse = postcard::from_bytes(&wire)
            .map_err(|e| TestCaseError::fail(format!("postcard decode failed: {e}")))?;
        match decoded {
            MetaResponse::Whoami {
                node_id: got_id,
                version: got_ver,
                can_write: got_cw,
                open_writes: got_ow,
            } => {
                prop_assert_eq!(got_id, node_id);
                prop_assert_eq!(got_ver, version);
                prop_assert_eq!(got_cw, can_write);
                prop_assert_eq!(got_ow, open_writes);
            }
            other => return Err(TestCaseError::fail(format!("unexpected variant: {other:?}"))),
        }
    }
}
