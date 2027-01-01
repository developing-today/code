//! Property-based tests for [`id_worlds::creator_org_views`] request defaults,
//! section serialization, index-source tagging, and schema-version validation.
//!
//! Refs #20785.

use id_worlds::creator_org_views::{
    DEFAULT_RECENT_LIMIT, Grouping, IndexSource, ORG_VIEW_SCHEMA_VERSION, Section, ViewRequest,
    ViewUnavailable, check_schema_version,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn view_request_defaults_preserve_now_ms_and_world_grouping(now_ms in any::<u64>()) {
        let req = ViewRequest::new(now_ms);
        prop_assert_eq!(req.now_ms, now_ms);
        prop_assert_eq!(req.grouping, Grouping::World);
        prop_assert_eq!(req.recent_limit, DEFAULT_RECENT_LIMIT);
    }

    #[test]
    fn section_value_and_json_shape_match_known_and_unavailable(payload in any::<u64>()) {
        let known = Section::Known(payload);
        prop_assert_eq!(known.value(), Some(&payload));
        match serde_json::to_value(&known) {
            Ok(val) => {
                prop_assert_eq!(val["value"].as_u64(), Some(payload));
                prop_assert!(val.get("reason").is_none());
            }
            Err(err) => prop_assert!(false, "Section::Known serialize failed: {err}"),
        }

        let unavailable: Section<u64> = Section::Unavailable(ViewUnavailable::ScheduleNotLoaded);
        prop_assert_eq!(unavailable.value(), None);
        prop_assert!(!ViewUnavailable::ScheduleNotLoaded.describe().is_empty());
        match serde_json::to_value(&unavailable) {
            Ok(val) => {
                prop_assert!(val["value"].is_null());
                prop_assert_eq!(val["reason"].as_str(), Some("schedule_not_loaded"));
            }
            Err(err) => prop_assert!(false, "Section::Unavailable serialize failed: {err}"),
        }
    }

    #[test]
    fn check_schema_version_accepts_only_current_major_version(
        version in any::<u64>(),
        extra_field in "[a-z0-9_-]{0,24}",
    ) {
        let view = serde_json::json!({
            "schema_version": version,
            "extra": extra_field,
        });
        if version == u64::from(ORG_VIEW_SCHEMA_VERSION) {
            prop_assert_eq!(check_schema_version(&view), Ok(ORG_VIEW_SCHEMA_VERSION));
        } else {
            prop_assert_eq!(check_schema_version(&view), Err(Some(version)));
        }

        let missing = serde_json::json!({});
        prop_assert_eq!(check_schema_version(&missing), Err(None));

        let non_numeric = serde_json::json!({ "schema_version": "1" });
        prop_assert_eq!(check_schema_version(&non_numeric), Err(None));
    }

    #[test]
    fn index_source_serialization_omits_empty_changed_vec(
        changed in prop::collection::vec("[a-z0-9_-]{1,12}", 0..5),
    ) {
        match serde_json::to_value(IndexSource::Fresh) {
            Ok(val) => prop_assert_eq!(val["status"].as_str(), Some("fresh")),
            Err(err) => prop_assert!(false, "IndexSource::Fresh serialize failed: {err}"),
        }

        let rebuilt = IndexSource::Rebuilt {
            reason: "stale",
            changed: changed.clone(),
            added: Vec::new(),
            removed: Vec::new(),
        };
        match serde_json::to_value(&rebuilt) {
            Ok(val) => {
                prop_assert_eq!(val["status"].as_str(), Some("rebuilt"));
                prop_assert_eq!(val["reason"].as_str(), Some("stale"));
                if changed.is_empty() {
                    prop_assert!(val.get("changed").is_none());
                } else {
                    prop_assert_eq!(
                        val["changed"].as_array().map(Vec::len),
                        Some(changed.len())
                    );
                }
            }
            Err(err) => prop_assert!(false, "IndexSource::Rebuilt serialize failed: {err}"),
        }
    }
}
