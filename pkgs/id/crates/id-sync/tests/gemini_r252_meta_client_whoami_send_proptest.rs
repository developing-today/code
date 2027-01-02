#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::meta_client` response handling and caps.
//!
//! Covers `expect_ok` passthrough invariants for `Whoami`, `Send`, `Published`,
//! `Unpublished`, and `DelTag` responses, exact error-message preservation for
//! `MetaResponse::Error`, and `capped_response_error` limit reporting.
//! Refs #1617.

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn expect_ok_preserves_whoami_fields_verbatim(
        key_bytes in any::<[u8; 32]>(),
        version in ".*",
        can_write in any::<bool>(),
        open_writes in any::<bool>(),
    ) {
        let node_id = SecretKey::from_bytes(&key_bytes).public();
        let resp = MetaResponse::Whoami {
            node_id,
            version: version.clone(),
            can_write,
            open_writes,
        };
        let out = expect_ok(resp).expect("Whoami must pass through expect_ok");
        match out {
            MetaResponse::Whoami {
                node_id: got_id,
                version: got_version,
                can_write: got_can_write,
                open_writes: got_open_writes,
            } => {
                prop_assert_eq!(got_id, node_id);
                prop_assert_eq!(got_version, version);
                prop_assert_eq!(got_can_write, can_write);
                prop_assert_eq!(got_open_writes, open_writes);
            }
            _ => prop_assert!(false, "expected MetaResponse::Whoami"),
        }
    }

    #[test]
    fn expect_ok_preserves_send_receipt_fields_verbatim(
        payload in prop::collection::vec(any::<u8>(), 0..128),
        name in ".*",
        dest_bytes in any::<[u8; 32]>(),
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::new(&payload);
        let dest = SecretKey::from_bytes(&dest_bytes).public();
        let resp = MetaResponse::Send {
            hash,
            name: name.clone(),
            dest,
            already_present,
            replaced,
        };
        let out = expect_ok(resp).expect("Send must pass through expect_ok");
        match out {
            MetaResponse::Send {
                hash: got_hash,
                name: got_name,
                dest: got_dest,
                already_present: got_already_present,
                replaced: got_replaced,
            } => {
                prop_assert_eq!(got_hash, hash);
                prop_assert_eq!(got_name, name);
                prop_assert_eq!(got_dest, dest);
                prop_assert_eq!(got_already_present, already_present);
                prop_assert_eq!(got_replaced, replaced);
            }
            _ => prop_assert!(false, "expected MetaResponse::Send"),
        }
    }

    #[test]
    fn expect_ok_preserves_publish_and_del_tag_variants(
        warning in prop::option::of(".*"),
        unpub_success in any::<bool>(),
        del_success in any::<bool>(),
        deleted in any::<u32>(),
    ) {
        let pub_out = expect_ok(MetaResponse::Published {
            warning: warning.clone(),
        })
        .expect("Published must pass through expect_ok");
        match pub_out {
            MetaResponse::Published { warning: got } => prop_assert_eq!(got, warning),
            _ => prop_assert!(false, "expected MetaResponse::Published"),
        }

        let unpub_out = expect_ok(MetaResponse::Unpublished {
            success: unpub_success,
        })
        .expect("Unpublished must pass through expect_ok");
        match unpub_out {
            MetaResponse::Unpublished { success: got } => prop_assert_eq!(got, unpub_success),
            _ => prop_assert!(false, "expected MetaResponse::Unpublished"),
        }

        let del_out = expect_ok(MetaResponse::DelTag {
            success: del_success,
            deleted,
        })
        .expect("DelTag must pass through expect_ok");
        match del_out {
            MetaResponse::DelTag {
                success: got_success,
                deleted: got_deleted,
            } => {
                prop_assert_eq!(got_success, del_success);
                prop_assert_eq!(got_deleted, deleted);
            }
            _ => prop_assert!(false, "expected MetaResponse::DelTag"),
        }
    }

    #[test]
    fn expect_ok_turns_error_variant_into_exact_err_message(
        message in ".*",
    ) {
        let err = expect_ok(MetaResponse::Error {
            message: message.clone(),
        })
        .expect_err("Error variant must become Err");
        prop_assert_eq!(err.to_string(), message);
    }
}

#[test]
fn capped_response_too_long_names_byte_limit_and_constants_are_nonzero() {
    assert!(MAX_RESPONSE_BYTES >= 64 * 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT.as_secs() > 0);
    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}
