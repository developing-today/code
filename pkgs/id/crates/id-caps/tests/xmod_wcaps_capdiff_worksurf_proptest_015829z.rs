//! Cross-module property-based tests for `world_caps`, `cap_diff`, and
//! `work_surfaces` (run `2026-12-25T01:58:29Z`, `Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::cap_class::CAP_CLASSES;
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::{
    MIN_LOC_WATCH_INTERVAL_MS, catalog_names, default_ceiling_names, is_known,
    parse_loc_watch_interval_ms, validate_blob_hash, validate_kv_key, validate_schedule_id,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_caps_validators_and_catalog_subset_invariants(
        key in "[a-zA-Z0-9_\\-.:/]{1,32}",
        hex64 in "[0-9a-f]{64}",
        bad_hex in "[0-9a-f]{1,30}",
        interval_ms in 0u64..20_000u64,
    ) {
        let catalog = catalog_names();
        let ceiling = default_ceiling_names();
        prop_assert!(ceiling.is_subset(&catalog));
        for name in &ceiling {
            prop_assert!(is_known(name));
        }

        prop_assert!(validate_kv_key(&key).is_ok());
        prop_assert!(validate_kv_key("").is_err());
        prop_assert!(validate_schedule_id(&key).is_ok());
        prop_assert!(validate_schedule_id("").is_err());

        prop_assert!(validate_blob_hash(&hex64).is_ok());
        prop_assert!(validate_blob_hash(&bad_hex).is_err());

        let spec = format!("loc.watch:{interval_ms}");
        let parsed = parse_loc_watch_interval_ms(&spec);
        if interval_ms >= MIN_LOC_WATCH_INTERVAL_MS {
            prop_assert_eq!(parsed, Ok(interval_ms));
        } else {
            prop_assert!(parsed.is_err());
        }
    }

    #[test]
    fn cap_diff_reflexivity_monotonicity_and_uncomputable_trigger(
        idx_a in 0usize..CAP_CLASSES.len(),
        idx_b in 0usize..CAP_CLASSES.len(),
    ) {
        let a = CAP_CLASSES[idx_a].id;
        let b = CAP_CLASSES[idx_b].id;

        // Reflexivity of subsumes and silent self-comparison.
        prop_assert!(subsumes(a, a));
        let base: BTreeSet<&str> = [a].into_iter().collect();
        prop_assert!(covered_by(&base, a));
        let self_diff = compare(&base, &base);
        prop_assert!(self_diff.is_silent());
        prop_assert!(!self_diff.triggers());
        prop_assert_eq!(self_diff.len(), 0);

        // Comparing base against {a, b} triggers iff b is not already covered by {a}.
        let expanded: BTreeSet<&str> = [a, b].into_iter().collect();
        let diff = compare(&base, &expanded);
        let b_covered = covered_by(&base, b);
        prop_assert_eq!(diff.triggers(), !b_covered);
        prop_assert_eq!(diff.is_silent(), b_covered);

        // maximal_classes is idempotent.
        let max1 = maximal_classes(&expanded);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(max1, max2);

        // uncomputable_diff always triggers and reports unknown.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn work_surfaces_starter_board_validation_and_zero_lease_rejection(
        board_name in "board_[a-z0-9]{1,8}",
        lease_secs in 0u64..7200u64,
        now in 1_800_000_000u64..1_900_000_000u64,
    ) {
        let world = "ops";
        let mut registry = RoleRegistry::new(world);
        registry.install_starters("owner", now);
        let owner = SurfaceActor::owner("owner");

        let mut surfaces = WorkSurfaces::new(world);
        let mut def = BoardDefinition::starter(&board_name);
        def.claim_lease_secs = lease_secs;
        let res = surfaces.define_board(&registry, &owner, def, now);
        if lease_secs == 0 {
            prop_assert!(res.is_err());
        } else {
            prop_assert!(res.is_ok());
        }
    }
}
