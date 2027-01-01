//! Property-based tests for pure helpers and constants in `id_sync::meta_client`
//! (Run 234, Refs #1617).

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[test]
fn response_limits_and_too_long_error_message_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = format!("{err}");
    assert!(rendered.contains("response too large"));
    assert!(rendered.contains(&format!("{MAX_RESPONSE_BYTES}")));
}

proptest! {
    #[test]
    fn expect_ok_turns_error_variant_into_err_with_exact_message(
        message in any::<String>(),
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let result = expect_ok(resp);
        prop_assert!(result.is_err());
        if let Err(err) = result {
            prop_assert_eq!(format!("{err}"), message);
        }
    }

    #[test]
    fn expect_ok_passes_through_non_error_variants(
        success in any::<bool>(),
        deleted in any::<u32>(),
        total in any::<u64>(),
        migrated in 0usize..=100_000,
        warning in proptest::option::of(any::<String>()),
    ) {
        let variants = vec![
            MetaResponse::Put { success },
            MetaResponse::Get { hash: None },
            MetaResponse::List { items: Vec::new() },
            MetaResponse::Delete { success },
            MetaResponse::Rename { success },
            MetaResponse::Copy { success },
            MetaResponse::Find { matches: Vec::new() },
            MetaResponse::SetTag { success },
            MetaResponse::DelTag { success, deleted },
            MetaResponse::GetTags { tags: Vec::new() },
            MetaResponse::SearchTags { tags: Vec::new() },
            MetaResponse::MigrateTags { migrated },
            MetaResponse::ListPeers { peers: Vec::new() },
            MetaResponse::Published { warning },
            MetaResponse::Unpublished { success },
            MetaResponse::Publications { items: Vec::new() },
            MetaResponse::FindWindow {
                total,
                matches: Vec::new(),
            },
        ];

        for variant in variants {
            let expected = variant.clone();
            let result = expect_ok(variant);
            prop_assert!(result.is_ok());
            if let Ok(actual) = result {
                prop_assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
            }
        }
    }
}
