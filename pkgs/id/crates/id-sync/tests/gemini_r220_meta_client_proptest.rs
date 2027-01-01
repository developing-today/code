//! Property-based integration tests for `id_sync::meta_client` (Refs #1617).

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

proptest! {
    #[test]
    fn expect_ok_converts_error_variant_preserving_exact_message(
        message in "[A-Za-z0-9 _.:/-]{1,80}",
    ) {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match res {
            Err(err) => prop_assert_eq!(err.to_string(), message),
            Ok(_) => return Err(TestCaseError::fail("expected Err for MetaResponse::Error")),
        }
    }

    #[test]
    fn expect_ok_passes_non_error_responses_through_unchanged(
        success in any::<bool>(),
        deleted in any::<u32>(),
        migrated in 0_usize..10_000,
    ) {
        let variants = [
            MetaResponse::Put { success },
            MetaResponse::Delete { success },
            MetaResponse::Rename { success },
            MetaResponse::Copy { success },
            MetaResponse::SetTag { success },
            MetaResponse::DelTag { success, deleted },
            MetaResponse::MigrateTags { migrated },
        ];
        for resp in variants {
            let expected_debug = format!("{resp:?}");
            let got = expect_ok(resp)
                .map_err(|err| TestCaseError::fail(format!("unexpected Err: {err}")))?;
            prop_assert_eq!(format!("{got:?}"), expected_debug);
        }
    }
}

#[test]
fn capped_response_error_names_response_limit_and_constants_hold() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT.as_secs(), 45);
    let err = capped_response_error(ReadToEndError::TooLong);
    let msg = err.to_string();
    assert!(msg.contains("response too large"));
    assert!(msg.contains(&MAX_RESPONSE_BYTES.to_string()));
}
