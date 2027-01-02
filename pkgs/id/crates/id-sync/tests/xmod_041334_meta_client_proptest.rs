#![forbid(unsafe_code)]
//! Integration property-based tests for `id_sync::meta_client`
//! (run `041334`, `expect_ok`, cap constants, and `capped_response_error`).

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

proptest! {
    #[test]
    fn expect_ok_turns_any_error_message_into_err_preserving_text(
        message in "[^\x00]{0,128}",
    ) {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        match res {
            Ok(_) => prop_assert!(false, "MetaResponse::Error must map to Err"),
            Err(err) => prop_assert_eq!(format!("{err}"), message),
        }
    }

    #[test]
    fn expect_ok_passes_through_boolean_and_count_variants(
        success in any::<bool>(),
        deleted in any::<u32>(),
        migrated in any::<usize>(),
    ) {
        let matched = matches!(
            expect_ok(MetaResponse::Put { success }),
            Ok(MetaResponse::Put { success: s }) if s == success
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::Delete { success }),
            Ok(MetaResponse::Delete { success: s }) if s == success
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::Rename { success }),
            Ok(MetaResponse::Rename { success: s }) if s == success
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::Copy { success }),
            Ok(MetaResponse::Copy { success: s }) if s == success
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::SetTag { success }),
            Ok(MetaResponse::SetTag { success: s }) if s == success
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::DelTag { success, deleted }),
            Ok(MetaResponse::DelTag { success: s, deleted: d }) if s == success && d == deleted
        );
        prop_assert!(matched);
        let matched = matches!(
            expect_ok(MetaResponse::MigrateTags { migrated }),
            Ok(MetaResponse::MigrateTags { migrated: m }) if m == migrated
        );
        prop_assert!(matched);
    }

    #[test]
    fn expect_ok_passes_through_empty_collection_variants(variant in 0u8..7u8) {
        let resp = match variant {
            0 => MetaResponse::Get { hash: None },
            1 => MetaResponse::List { items: Vec::new() },
            2 => MetaResponse::Find { matches: Vec::new() },
            3 => MetaResponse::GetTags { tags: Vec::new() },
            4 => MetaResponse::SearchTags { tags: Vec::new() },
            5 => MetaResponse::ListPeers { peers: Vec::new() },
            _ => MetaResponse::AbuseCounters {
                rows: Vec::new(),
                policy: None,
            },
        };
        prop_assert!(expect_ok(resp).is_ok());
    }

    #[test]
    fn capped_response_error_too_long_names_exact_byte_limit(
        sample_excess in 1usize..=4096usize,
    ) {
        let err = capped_response_error(ReadToEndError::TooLong);
        let rendered = format!("{err}");
        let limit_text = format!("{MAX_RESPONSE_BYTES}");
        prop_assert!(rendered.contains("response too large"));
        prop_assert!(rendered.contains(limit_text.as_str()));
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES > 64 * 1024);
        prop_assert!(MAX_RESPONSE_BYTES.checked_add(sample_excess).is_some());
    }

    #[test]
    fn meta_response_timeout_and_cap_bounds_are_positive_and_exact(
        delta_ms in 1u64..=1000u64,
    ) {
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
        prop_assert!(META_RESPONSE_TIMEOUT > Duration::from_millis(delta_ms));
        prop_assert!(META_RESPONSE_TIMEOUT.checked_add(Duration::from_millis(delta_ms)).is_some());
    }
}
