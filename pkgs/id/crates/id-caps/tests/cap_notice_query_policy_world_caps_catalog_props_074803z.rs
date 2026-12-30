#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `cap_notice`, `query_policy`, and `world_caps::catalog`
//! (`id-caps` audit batch `20261223-074803z`, Refs #4403, Refs #25105).

use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, honesty_line_for_policy, uncomputable_notice,
};
use id_caps::query_policy::{QueryOrigin, QuerySensitivity};
use id_caps::world_caps::{CATALOG, CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn arb_sensitivity() -> impl Strategy<Value = QuerySensitivity> {
    prop_oneof![
        Just(QuerySensitivity::S0),
        Just(QuerySensitivity::S1),
        Just(QuerySensitivity::S2),
        Just(QuerySensitivity::S3),
    ]
}

proptest! {
    #[test]
    fn cap_notice_honesty_line_only_for_grant_on_use(
        policy in "[a-z_-]{1,24}".prop_filter("exclude grant-on-use", |p| p != "grant-on-use"),
    ) {
        prop_assert_eq!(
            honesty_line_for_policy("grant-on-use"),
            Some(GRANT_ON_USE_HONESTY_LINE)
        );
        prop_assert_eq!(honesty_line_for_policy(&policy), None);
    }

    #[test]
    fn cap_notice_uncomputable_always_prompts_and_is_deniable(
        world_name in "[a-zA-Z0-9_-]{1,24}",
        grant_on_use in any::<bool>(),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "upfront" };
        let notice = uncomputable_notice(&world_name, policy);
        prop_assert_eq!(notice.world_name.as_str(), world_name.as_str());
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
        prop_assert!(notice.fetch_source_lines().is_empty());
        prop_assert!(!notice.deniable_classes().is_empty());
    }

    #[test]
    fn query_policy_sensitivity_total_order_and_fail_closed_default(
        a in arb_sensitivity(),
        b in arb_sensitivity(),
    ) {
        prop_assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
        prop_assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
        prop_assert!(QuerySensitivity::S2 < QuerySensitivity::S3);
        prop_assert_eq!(a <= b || b <= a, true);
        prop_assert_ne!(QueryOrigin::Local, QueryOrigin::Remote);
    }

    #[test]
    fn world_caps_catalog_entries_unique_and_non_empty(
        idx in 0..PRODUCTION_CATALOG_ENTRIES.len(),
    ) {
        prop_assert!(!CATALOG.is_empty());
        prop_assert!(CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len());
        let entry = &PRODUCTION_CATALOG_ENTRIES[idx];
        prop_assert!(!entry.name.is_empty());

        let unique_names: BTreeSet<&str> = CATALOG.iter().copied().collect();
        prop_assert_eq!(unique_names.len(), CATALOG.len());
    }
}
