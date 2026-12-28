//! Property-based tests spanning `replay` and `meta_client`
//! (`id-sync`, Wave 2).

use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;
use id_sync::replay::Progress;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn replay_progress_completion_and_pinned_saturation(
        cursor in prop::option::of("[a-z0-9-]{1,16}"),
        copied in 0_usize..10_000,
        quarantined in 0_usize..10_000,
    ) {
        let p = Progress {
            next: cursor.clone(),
            copied,
            quarantined,
        };
        prop_assert_eq!(p.is_complete(), cursor.is_none());
        prop_assert_eq!(p.pinned(), copied.saturating_sub(quarantined));
        prop_assert!(p.pinned() <= copied);
    }

    #[test]
    fn meta_client_expect_ok_and_constants(
        msg in "[a-zA-Z0-9 _:-]{1,48}",
        flag in any::<bool>(),
    ) {
        prop_assert!(MAX_RESPONSE_BYTES >= 1024 * 1024);
        prop_assert!(META_RESPONSE_TIMEOUT.as_secs() > 0);

        let err = expect_ok(MetaResponse::Error {
            message: msg.clone(),
        });
        prop_assert!(err.is_err());
        let rendered = format!("{}", err.err().ok_or_else(|| TestCaseError::fail("error variant"))?);
        prop_assert!(rendered.contains(&msg));

        let put_ok = expect_ok(MetaResponse::Put { success: flag });
        prop_assert!(matches!(put_ok, Ok(MetaResponse::Put { success }) if success == flag), "expected Ok");

        let del_ok = expect_ok(MetaResponse::Delete { success: flag });
        prop_assert!(matches!(del_ok, Ok(MetaResponse::Delete { success }) if success == flag), "expected Ok");
    }
}
