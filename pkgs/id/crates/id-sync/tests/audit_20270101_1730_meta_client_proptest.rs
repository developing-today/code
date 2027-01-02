//! Property-based tests for `id_sync::meta_client` helpers and constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use iroh_blobs::Hash;
use proptest::prelude::*;

#[test]
fn meta_client_limits_are_sane_and_too_long_names_cap() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT.as_secs() >= 1);
    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
}

proptest! {
    #[test]
    fn expect_ok_turns_error_variant_into_err_preserving_message(message in ".*") {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        prop_assert!(res.is_err());
        if let Err(err) = res {
            prop_assert_eq!(err.to_string(), message);
        }
    }

    #[test]
    fn expect_ok_passes_through_non_error_responses(
        success in prop::bool::ANY,
        hash_opt in prop::option::of(any::<[u8; 32]>()),
    ) {
        let put = expect_ok(MetaResponse::Put { success });
        let put_ok = matches!(put, Ok(MetaResponse::Put { success: s }) if s == success);
        prop_assert!(put_ok);

        let del = expect_ok(MetaResponse::Delete { success });
        let del_ok = matches!(del, Ok(MetaResponse::Delete { success: s }) if s == success);
        prop_assert!(del_ok);

        let ren = expect_ok(MetaResponse::Rename { success });
        let ren_ok = matches!(ren, Ok(MetaResponse::Rename { success: s }) if s == success);
        prop_assert!(ren_ok);

        let hash = hash_opt.map(Hash::from_bytes);
        let get = expect_ok(MetaResponse::Get { hash });
        let get_ok = matches!(get, Ok(MetaResponse::Get { hash: h }) if h == hash);
        prop_assert!(get_ok);
    }
}
