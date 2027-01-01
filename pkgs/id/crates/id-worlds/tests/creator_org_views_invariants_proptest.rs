//! Property-based invariant tests for [`id_worlds::creator_org_views`].
//!
//! Covers [`ViewRequest::new`] defaults, [`Grouping`] default variant,
//! [`ViewUnavailable::describe`], and [`check_schema_version`] validation
//! across valid, mismatched, and missing JSON schema fields.

use id_worlds::creator_org_views::{
    DEFAULT_RECENT_LIMIT, Grouping, ORG_VIEW_SCHEMA_VERSION, UNTAGGED_GROUP, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #[test]
    fn view_request_new_preserves_clock_and_defaults(now_ms in any::<u64>()) {
        let req = ViewRequest::new(now_ms);
        prop_assert_eq!(req.now_ms, now_ms);
        prop_assert_eq!(req.grouping, Grouping::World);
        prop_assert_eq!(req.recent_limit, DEFAULT_RECENT_LIMIT);
        prop_assert!(DEFAULT_RECENT_LIMIT > 0);
        prop_assert!(!UNTAGGED_GROUP.is_empty());
        prop_assert!(!ViewUnavailable::ScheduleNotLoaded.describe().is_empty());
    }

    #[test]
    fn check_schema_version_accepts_only_current_version(
        version in any::<u64>(),
    ) {
        let payload = json!({ "schema_version": version });
        let result = check_schema_version(&payload);
        if version == u64::from(ORG_VIEW_SCHEMA_VERSION) {
            prop_assert_eq!(result, Ok(ORG_VIEW_SCHEMA_VERSION));
        } else {
            prop_assert_eq!(result, Err(Some(version)));
        }
    }

    #[test]
    fn check_schema_version_rejects_missing_or_non_numeric_fields(
        s in "[a-zA-Z0-9_-]{0,16}",
    ) {
        prop_assert_eq!(check_schema_version(&json!({})), Err(None));
        prop_assert_eq!(
            check_schema_version(&json!({ "schema_version": s })),
            Err(None),
        );
    }
}
