//! Cross-module property-based tests for `cap_baseline` and `performance_rank`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T07:07:29Z
//! - Timestamp (America/Chicago): 2026-12-25T01:07:29-06:00
//! - Seed: `Gemini|2026-12-25T07:07:29Z|2026-12-25T01:07:29-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use proptest::prelude::*;

fn cap_msg() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "network.http".to_owned(),
        "storage.local".to_owned(),
        "audio.output".to_owned(),
        "clipboard.read".to_owned(),
        "fs.read".to_owned(),
        "sensor.motion".to_owned(),
    ])
}

fn trust_level() -> impl Strategy<Value = PetnameTrust> {
    prop::sample::select(vec![
        PetnameTrust::Trusted,
        PetnameTrust::Known,
        PetnameTrust::Stranger,
        PetnameTrust::Untrusted,
    ])
}

fn perf_rank() -> impl Strategy<Value = PerformanceRank> {
    prop::sample::select(PerformanceRank::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn cap_baseline_connect_narrow_revoke_and_store_invariants(
        world_id in "world-[a-z0-9]{3,12}",
        rel_v1 in "rel-[a-f0-9]{8}",
        rel_v2 in "rel-[a-f0-9]{8}",
        initial_caps in prop::collection::btree_set(cap_msg(), 1..5),
        extra_cap in cap_msg(),
        table_ver in 1u32..10u32,
    ) {
        let initial_refs: BTreeSet<&str> = initial_caps.iter().map(String::as_str).collect();

        // First connect with no baseline always yields FirstConnect.
        let first = evaluate_connect(None, &rel_v1, Some(&initial_refs));
        prop_assert!(matches!(first, ConnectVerdict::FirstConnect { .. }), "expected FirstConnect");

        let mut baseline = CapBaseline::establish(
            &world_id,
            &rel_v1,
            initial_caps.clone(),
            table_ver,
            BaselineHistoryKind::Accept,
            "2026-12-25T07:07:29Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.message_set(), initial_refs.clone());
        prop_assert_eq!(baseline.history.len(), 1);

        // Reconnecting with the exact same release and unchanged set => SameReleaseAndTable or Proceed(narrowed=false).
        let same = evaluate_connect(Some(&baseline), &rel_v1, Some(&initial_refs));
        prop_assert!(matches!(
            same,
            ConnectVerdict::SameReleaseAndTable | ConnectVerdict::Proceed { narrowed: false, .. }
        ), "expected SameReleaseAndTable or Proceed");

        // Adding a genuinely new capability must trigger Hold.
        if !initial_caps.contains(&extra_cap) {
            let mut expanded = initial_caps.clone();
            expanded.insert(extra_cap.clone());
            let exp_refs: BTreeSet<&str> = expanded.iter().map(String::as_str).collect();
            let hold = evaluate_connect(Some(&baseline), &rel_v2, Some(&exp_refs));
            prop_assert!(matches!(hold, ConnectVerdict::Hold(_)));
        }

        // Revoking a present capability shrinks the set and appends history.
        if let Some(first_cap) = initial_caps.iter().next().cloned() {
            let prev_len = baseline.history.len();
            prop_assert!(baseline.revoke_class(&first_cap, "2026-12-25T07:08:00Z"));
            prop_assert!(!baseline.message_set().contains(first_cap.as_str()));
            prop_assert_eq!(baseline.history.len(), prev_len + 1);
            // Revoking the same capability a second time is a no-op returning false.
            prop_assert!(!baseline.revoke_class(&first_cap, "2026-12-25T07:08:01Z"));
        }

        // Store insert & lookup round-trip.
        let mut store = BaselineStore::new();
        store.insert(baseline);
        prop_assert!(store.get(&world_id).is_some());
        prop_assert!(store.evaluate(&world_id, &initial_refs).is_some());
    }

    #[test]
    fn performance_rank_is_monotone_in_resource_usage(
        w1 in 0u64..512_000_000u64,
        dw in 0u64..512_000_000u64,
        f1 in 0u64..50_000_000u64,
        df in 0u64..50_000_000u64,
        b1 in 0u64..100_000_000u64,
        db in 0u64..100_000_000u64,
        m1 in 0u64..10_000u64,
        dm in 0u64..10_000u64,
    ) {
        let low = PerformanceMeasurement {
            wasm_memory_bytes: w1,
            per_tick_fuel: f1,
            blob_download_bytes: b1,
            media_complexity: m1,
        };
        let high = PerformanceMeasurement {
            wasm_memory_bytes: w1.saturating_add(dw),
            per_tick_fuel: f1.saturating_add(df),
            blob_download_bytes: b1.saturating_add(db),
            media_complexity: m1.saturating_add(dm),
        };
        let r_low = classify(&low);
        let r_high = classify(&high);
        // PerformanceRank::ALL is ordered Excellent (0) .. VeryPoor (4).
        let idx_low = PerformanceRank::ALL.iter().position(|&r| r == r_low);
        let idx_high = PerformanceRank::ALL.iter().position(|&r| r == r_high);
        prop_assert!(idx_low <= idx_high);
        prop_assert_eq!(r_low.to_string(), r_low.as_str());
        prop_assert_eq!(r_high.to_string(), r_high.as_str());
    }

    #[test]
    fn shield_decision_matches_classify_and_shield_action(
        w in 0u64..1_000_000_000u64,
        f in 0u64..100_000_000u64,
        b in 0u64..200_000_000u64,
        m in 0u64..20_000u64,
        min_rank in perf_rank(),
        trust in trust_level(),
    ) {
        let meas = PerformanceMeasurement {
            wasm_memory_bytes: w,
            per_tick_fuel: f,
            blob_download_bytes: b,
            media_complexity: m,
        };
        let dec = shield_decision(&meas, min_rank, trust);
        let rank = classify(&meas);
        prop_assert_eq!(dec.rank, rank);
        prop_assert_eq!(dec.minimum, min_rank);
        prop_assert_eq!(dec.trust, trust);
        prop_assert_eq!(dec.action, shield_action(rank, min_rank, trust));

        // Meeting or exceeding the minimum rank (index <= minimum index) should always Show.
        let r_idx = PerformanceRank::ALL.iter().position(|&r| r == rank);
        let m_idx = PerformanceRank::ALL.iter().position(|&r| r == min_rank);
        if r_idx <= m_idx {
            prop_assert_eq!(dec.action, ShieldAction::Show);
        }
    }
}
