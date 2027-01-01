//! Property-based invariant tests for [`id_worlds::creator_dashboard`].
//!
//! Covers [`DashboardBuilder::new`] author hex validation, empty dashboard
//! totals, `to_json`/`from_json` round-trip fidelity, and `world()` lookup on
//! absent world identifiers.

use std::fmt::Write as _;

use id_worlds::creator_dashboard::{
    AuthorDashboard, DASHBOARD_SCHEMA_VERSION, DashboardBuilder, DashboardError,
};
use proptest::prelude::*;

fn to_hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

proptest! {
    #[test]
    fn builder_rejects_short_or_non_hex_authors(
        bad in "[g-zG-Z_-]{1,32}|[0-9a-f]{0,63}",
        built_at_ms in any::<u64>(),
    ) {
        let result = DashboardBuilder::new(&bad, built_at_ms);
        prop_assert!(matches!(result, Err(DashboardError::Author)));
    }

    #[test]
    fn builder_rejects_uppercase_hex_author(
        bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
    ) {
        let lower = to_hex_lower(&bytes);
        let upper = lower.to_ascii_uppercase();
        if upper != lower {
            prop_assert!(matches!(
                DashboardBuilder::new(&upper, built_at_ms),
                Err(DashboardError::Author),
            ));
        }
    }

    #[test]
    fn empty_dashboard_round_trips_json_and_has_zero_totals(
        bytes in any::<[u8; 32]>(),
        built_at_ms in any::<u64>(),
        lookup_id in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let author = to_hex_lower(&bytes);
        let builder = DashboardBuilder::new(&author, built_at_ms);
        prop_assert!(builder.is_ok());
        if let Ok(builder) = builder {
            let dashboard = builder.finish(None);
            prop_assert_eq!(dashboard.schema_version, DASHBOARD_SCHEMA_VERSION);
            prop_assert_eq!(dashboard.totals.worlds, 0);
            prop_assert!(dashboard.world(&lookup_id).is_none());
            let encoded = dashboard.to_json();
            prop_assert!(encoded.is_ok());
            if let Ok(json) = encoded {
                let decoded = AuthorDashboard::from_json(&json);
                prop_assert_eq!(decoded, Some(dashboard));
            }
        }
    }

    #[test]
    fn from_json_rejects_malformed_inputs(
        garbage in r"[^\{\[]{1,48}",
    ) {
        prop_assert_eq!(AuthorDashboard::from_json(&garbage), None);
    }
}
