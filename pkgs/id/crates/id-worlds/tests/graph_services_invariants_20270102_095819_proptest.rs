//! Property-based integration invariants for `id_worlds::world_native::graph_services`.
//!
//! Verifies `WorldNamespaceReadPolicy` namespace isolation and fail-closed
//! admission, `GraphHostServices::handle_hints_suggest` deduplication, policy
//! filtering, and limit bounding, `handle_activity_recent` filtering and
//! descending timestamp ordering, and `handle_search_atlas` degradation when
//! no Atlas backend is attached.

use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use id_store::app_graph_sync::{FlagshipApp, app_graph_id, legacy_obsidian_graph_id};
use id_worlds::world_native::graph_services::{
    ActivityEntry, CachedHintEntry, GraphHostServices, MAX_HOST_LIMIT, OwnedGraphHostServices,
    WorldNamespaceReadPolicy,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_ns() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #[test]
    fn prop_world_namespace_read_policy_admits_own_namespace_and_denies_foreign(
        ns_a in arb_ns(),
        ns_b in arb_ns(),
        random_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(ns_a != ns_b);
        let policy = WorldNamespaceReadPolicy::new(&ns_a);
        prop_assert_eq!(policy.namespace(), ns_a.as_str());

        for app in FlagshipApp::ALL {
            let own_gid = app_graph_id(app, &ns_a);
            let foreign_gid = app_graph_id(app, &ns_b);
            prop_assert!(policy.may_read(&own_gid));
            prop_assert!(!policy.may_read(&foreign_gid));
        }

        prop_assert!(policy.may_read(&legacy_obsidian_graph_id(&ns_a)));
        prop_assert!(!policy.may_read(&legacy_obsidian_graph_id(&ns_b)));

        let random_gid = LogicalGraphId::from_bytes(random_bytes);
        let matches_known = FlagshipApp::ALL
            .into_iter()
            .any(|app| app_graph_id(app, &ns_a) == random_gid)
            || legacy_obsidian_graph_id(&ns_a) == random_gid;
        prop_assert_eq!(policy.may_read(&random_gid), matches_known);
    }

    #[test]
    fn prop_hints_suggest_enforces_policy_dedup_and_limit_bounds(
        ns in arb_ns(),
        foreign_ns in arb_ns(),
        timestamps in proptest::collection::vec(1u64..=10_000_000u64, 1..=10),
        req_limit in 1u64..=128u64,
    ) {
        prop_assume!(ns != foreign_ns);
        let Ok(owned) = OwnedGraphHostServices::for_ephemeral_world(&ns) else {
            return Err(TestCaseError::fail("for_ephemeral_world failed"));
        };
        let allowed_gid = app_graph_id(FlagshipApp::Issues, &ns);
        let foreign_gid = app_graph_id(FlagshipApp::Issues, &foreign_ns);

        let mut cached = Vec::new();
        for (idx, ts) in timestamps.iter().enumerate() {
            cached.push(CachedHintEntry {
                ref_id: format!("issue:ID-{idx}"),
                label: format!("Allowed issue {idx}"),
                detail: Some("open".to_owned()),
                accessed_ms: *ts,
                graph: Some(allowed_gid),
            });
            // Duplicate ref_id in cache should be deduplicated.
            cached.push(CachedHintEntry {
                ref_id: format!("issue:ID-{idx}"),
                label: format!("Duplicate issue {idx}"),
                detail: None,
                accessed_ms: ts.saturating_sub(1),
                graph: Some(allowed_gid),
            });
        }
        // Foreign and unclassified entries must be denied fail-closed.
        cached.push(CachedHintEntry {
            ref_id: "issue:FOREIGN-1".to_owned(),
            label: "Foreign secret".to_owned(),
            detail: None,
            accessed_ms: u64::MAX,
            graph: Some(foreign_gid),
        });
        cached.push(CachedHintEntry {
            ref_id: "issue:NONE-1".to_owned(),
            label: "Unclassified secret".to_owned(),
            detail: None,
            accessed_ms: u64::MAX,
            graph: None,
        });

        let svc = GraphHostServices {
            index: &owned.index,
            policy: owned.policy.as_ref(),
            namespace: &owned.namespace,
            cached: &cached,
            activity: &[],
            atlas: None,
        };

        let Ok(res) = svc.handle_hints_suggest(&json!({ "limit": req_limit })) else {
            return Err(TestCaseError::fail("handle_hints_suggest failed"));
        };
        let Some(hints) = res.get("hints").and_then(serde_json::Value::as_array) else {
            return Err(TestCaseError::fail("missing hints array"));
        };
        let expected_cap = usize::try_from(req_limit)
            .unwrap_or(MAX_HOST_LIMIT)
            .clamp(1, MAX_HOST_LIMIT)
            .min(timestamps.len());
        prop_assert_eq!(hints.len(), expected_cap);

        let mut seen = std::collections::BTreeSet::new();
        for item in hints {
            let Some(r) = item.get("ref").and_then(serde_json::Value::as_str) else {
                return Err(TestCaseError::fail("hint missing ref"));
            };
            prop_assert!(r != "issue:FOREIGN-1" && r != "issue:NONE-1");
            prop_assert!(seen.insert(r.to_owned()));
        }
    }

    #[test]
    fn prop_activity_recent_filters_by_since_ms_app_policy_and_sorts_desc(
        ns in arb_ns(),
        foreign_ns in arb_ns(),
        timestamps in proptest::collection::vec(0u64..=10_000u64, 1..=12),
        since_ms in 0u64..=10_000u64,
        req_limit in 1u64..=20u64,
    ) {
        prop_assume!(ns != foreign_ns);
        let Ok(owned) = OwnedGraphHostServices::for_ephemeral_world(&ns) else {
            return Err(TestCaseError::fail("for_ephemeral_world failed"));
        };
        let allowed_gid = app_graph_id(FlagshipApp::Vault, &ns);
        let foreign_gid = app_graph_id(FlagshipApp::Vault, &foreign_ns);

        let mut activity = Vec::new();
        for (idx, ts) in timestamps.iter().enumerate() {
            let app = if idx % 2 == 0 { "vault" } else { "issue-board" };
            activity.push(ActivityEntry {
                ts_ms: *ts,
                app: app.to_owned(),
                ref_id: format!("note:n-{idx}"),
                device: Some("laptop".to_owned()),
                summary: format!("Edited {idx}"),
                graph: Some(allowed_gid),
            });
        }
        activity.push(ActivityEntry {
            ts_ms: 10_000,
            app: "vault".to_owned(),
            ref_id: "note:foreign".to_owned(),
            device: None,
            summary: "Foreign edit".to_owned(),
            graph: Some(foreign_gid),
        });
        activity.push(ActivityEntry {
            ts_ms: 10_000,
            app: "vault".to_owned(),
            ref_id: "note:unclassified".to_owned(),
            device: None,
            summary: "Unclassified edit".to_owned(),
            graph: None,
        });

        let svc = GraphHostServices {
            index: &owned.index,
            policy: owned.policy.as_ref(),
            namespace: &owned.namespace,
            cached: &[],
            activity: &activity,
            atlas: None,
        };

        let Ok(res) = svc.handle_activity_recent(&json!({
            "since_ms": since_ms,
            "app": "vault",
            "limit": req_limit,
        })) else {
            return Err(TestCaseError::fail("handle_activity_recent failed"));
        };
        let Some(events) = res.get("events").and_then(serde_json::Value::as_array) else {
            return Err(TestCaseError::fail("missing events array"));
        };

        let mut prev_ts = u64::MAX;
        for ev in events {
            let Some(ts) = ev.get("ts_ms").and_then(serde_json::Value::as_u64) else {
                return Err(TestCaseError::fail("event missing ts_ms"));
            };
            let Some(app) = ev.get("app").and_then(serde_json::Value::as_str) else {
                return Err(TestCaseError::fail("event missing app"));
            };
            let Some(r) = ev.get("ref").and_then(serde_json::Value::as_str) else {
                return Err(TestCaseError::fail("event missing ref"));
            };
            prop_assert!(ts >= since_ms);
            prop_assert!(ts <= prev_ts);
            prop_assert_eq!(app, "vault");
            prop_assert!(r != "note:foreign" && r != "note:unclassified");
            prev_ts = ts;
        }
        let max_len = usize::try_from(req_limit).unwrap_or(MAX_HOST_LIMIT).clamp(1, MAX_HOST_LIMIT);
        prop_assert!(events.len() <= max_len);
    }

    #[test]
    fn prop_search_atlas_without_backend_degrades_to_empty_and_rejects_non_object(
        ns in arb_ns(),
        query in "[a-zA-Z0-9 ]{0,32}",
    ) {
        let Ok(owned) = OwnedGraphHostServices::for_ephemeral_world(&ns) else {
            return Err(TestCaseError::fail("for_ephemeral_world failed"));
        };
        let svc = GraphHostServices {
            index: &owned.index,
            policy: owned.policy.as_ref(),
            namespace: &owned.namespace,
            cached: &[],
            activity: &[],
            atlas: None,
        };

        let Ok(res) = svc.handle_search_atlas(&json!({ "query": query })) else {
            return Err(TestCaseError::fail("handle_search_atlas failed"));
        };
        prop_assert_eq!(res.get("available").and_then(serde_json::Value::as_bool), Some(false));
        let Some(hits) = res.get("hits").and_then(serde_json::Value::as_array) else {
            return Err(TestCaseError::fail("missing hits array"));
        };
        prop_assert!(hits.is_empty());

        prop_assert!(svc.handle_search_atlas(&json!("not-an-object")).is_err());
        prop_assert!(svc.handle_hints_suggest(&json!(123)).is_err());
        prop_assert!(svc.handle_activity_recent(&json!([])).is_err());
    }
}
