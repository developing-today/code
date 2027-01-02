//! Property-based invariant tests for [`id_worlds::safety_report`].
//!
//! Covers [`ReportReason`] `Display`/`FromStr`/`as_str` round-trips, unknown
//! reason refusal, [`HostedScope`] host/unhost tracking, and [`ReportLog`]
//! empty-state invariants.

use std::str::FromStr;

use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, MAX_REPORT_BYTES, MAX_WORLD_ID_BYTES,
    ReportError, ReportLog, ReportReason,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

proptest! {
    #[test]
    fn report_constants_are_positive(_unit in any::<u8>()) {
        prop_assert!(MAX_DETAIL_BYTES > 0);
        prop_assert!(MAX_WORLD_ID_BYTES > 0);
        prop_assert!(MAX_REPORT_BYTES > MAX_DETAIL_BYTES);
        prop_assert!(MAX_FUTURE_SKEW_MS > 0);
    }

    #[test]
    fn report_reason_round_trips_str_and_display(reason in arb_reason()) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        prop_assert_eq!(ReportReason::from_str(wire), Ok(reason));
    }

    #[test]
    fn report_reason_rejects_unknown_strings(
        s in "[A-Z0-9_-]{1,16}",
    ) {
        let err = ReportReason::from_str(&s).err();
        prop_assert!(matches!(err, Some(ReportError::Malformed(_))));
    }

    #[test]
    fn empty_hosted_scope_and_report_log_have_no_entries(
        world_id in "[a-zA-Z0-9_-]{1,24}",
        report_id in "[0-9a-f]{8,24}",
    ) {
        let mut scope = HostedScope::new();
        prop_assert_eq!(scope.worlds().count(), 0);
        scope.unhost(&world_id);
        prop_assert_eq!(scope.worlds().count(), 0);

        let log = ReportLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);
        prop_assert!(log.facts().is_empty());
        prop_assert!(log.get(&report_id).is_none());
    }
}
