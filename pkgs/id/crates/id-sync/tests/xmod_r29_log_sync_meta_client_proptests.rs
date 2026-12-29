//! Property-based tests for `log_sync` and `meta_client` (Run 29).

use std::time::Duration;

use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

fn sync_method_strategy() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![
        Just(SyncMethod::Range),
        Just(SyncMethod::Log),
        Just(SyncMethod::Range),
    ]
}

proptest! {
    #[test]
    fn expect_ok_maps_error_response_to_err_preserving_message(
        message in "[a-zA-Z0-9 _.:/-]{1,80}"
    ) {
        let resp = MetaResponse::Error {
            message: message.clone(),
        };
        let err = expect_ok(resp).err().ok_or_else(|| TestCaseError::fail("MetaResponse::Error must map to Err"))?;
        prop_assert_eq!(err.to_string(), message);
    }

    #[test]
    fn expect_ok_passes_non_error_responses_through(
        flag in any::<bool>(),
        migrated in any::<u64>(),
        warning in proptest::option::of("[a-z0-9 ]{1,32}")
    ) {
        let ok_put = expect_ok(MetaResponse::Put { success: flag }).map_err(failed("Put passes"))?;
        prop_assert!(matches!(ok_put, MetaResponse::Put { success } if success == flag), "expected Put");

        let ok_del = expect_ok(MetaResponse::Delete { success: flag }).map_err(failed("Delete passes"))?;
        prop_assert!(matches!(ok_del, MetaResponse::Delete { success } if success == flag), "expected Delete");

        let ok_ren = expect_ok(MetaResponse::Rename { success: flag }).map_err(failed("Rename passes"))?;
        prop_assert!(matches!(ok_ren, MetaResponse::Rename { success } if success == flag), "expected Rename");

        let ok_cp = expect_ok(MetaResponse::Copy { success: flag }).map_err(failed("Copy passes"))?;
        prop_assert!(matches!(ok_cp, MetaResponse::Copy { success } if success == flag), "expected Copy");

        let ok_mig = expect_ok(MetaResponse::MigrateTags { migrated: usize::try_from(migrated).unwrap_or(0) }).map_err(failed("MigrateTags passes"))?;
        prop_assert!(matches!(ok_mig, MetaResponse::MigrateTags { migrated: m } if m == usize::try_from(migrated).unwrap_or(0)), "expected MigrateTags");

        let ok_pub = expect_ok(MetaResponse::Published {
            warning: warning.clone(),
        })
        .map_err(failed("Published passes"))?;
        prop_assert!(matches!(ok_pub, MetaResponse::Published { warning: w } if w == warning), "expected Published");
    }

    #[test]
    fn capped_response_error_names_max_response_bytes_on_too_long(_dummy in 0u8..4) {
        let err = capped_response_error(ReadToEndError::TooLong);
        let text = err.to_string();
        prop_assert!(text.contains(&MAX_RESPONSE_BYTES.to_string()));
        prop_assert!(text.contains("response too large"));
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    }

    #[test]
    fn tally_fields_roundtrip_copy_and_equality(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>()
    ) {
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let copied = tally;
        prop_assert_eq!(tally, copied);
        prop_assert!(!format!("{tally:?}").is_empty(), "condition must hold");
    }

    #[test]
    fn sync_error_display_preserves_context_and_constants(
        secs in 1u64..3600,
        detail in "[a-zA-Z0-9 _.:-]{1,48}",
        requested in sync_method_strategy(),
        answered in sync_method_strategy()
    ) {
        let cases = [
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::Refused(requested),
            SyncError::PullRefused,
            SyncError::Mismatch { requested, answered },
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail.clone()),
        ];

        for err in &cases {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
        }
        prop_assert!(cases[1].to_string().contains(&detail));
        prop_assert!(cases[2].to_string().contains(&detail));
        prop_assert!(cases[3].to_string().contains(&detail));
        prop_assert!(cases[7].to_string().contains(&detail));
        prop_assert!(cases[8].to_string().contains(&detail));
        prop_assert!(cases[9].to_string().contains(&detail));

        prop_assert_eq!(SYNC_ALPN, b"/id-sync/1");
        prop_assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
    }
}
