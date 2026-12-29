//! Cross-module property-based tests for `world_limits` and `cap_profile`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T09:46:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T03:46:57-06:00
//! - Randomization seed: Gemini|2026-12-27T09:46:57Z|2026-12-27T03:46:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_memory_budget_atomic_charges_releases_and_bps_bounds(
        limit in 1_u64..10_000_000_u64,
        c1 in 0_u64..5_000_000_u64,
        c2 in 0_u64..5_000_000_u64,
        rel in 0_u64..5_000_000_u64,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.limit_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert_eq!(budget.refusal_count(), 0);

        let r1 = budget.try_charge(c1);
        if c1 <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_bytes(), c1);
            prop_assert_eq!(budget.high_water_bytes(), c1);
        } else {
            prop_assert!(r1.is_err());
            if let Err(refusal) = r1 {
                prop_assert_eq!(refusal.deficit_bytes(), c1 - limit);
            }
            prop_assert_eq!(budget.charged_bytes(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        let before = budget.charged_bytes();
        let refusals_before = budget.refusal_count();
        let r2 = budget.try_charge(c2);
        match before.checked_add(c2) {
            Some(total) if total <= limit => {
                prop_assert!(r2.is_ok());
                prop_assert_eq!(budget.charged_bytes(), total);
            }
            _ => {
                prop_assert!(r2.is_err());
                prop_assert_eq!(budget.charged_bytes(), before);
                prop_assert_eq!(budget.refusal_count(), refusals_before + 1);
            }
        }

        // Utilization bps is always in 0..=10_000 and never exceeds high_water_bps.
        prop_assert!(budget.utilization_bps() <= 10_000);
        prop_assert!(budget.high_water_bps() <= 10_000);
        prop_assert!(budget.utilization_bps() <= budget.high_water_bps());

        // Release saturates at 0 without underflow.
        let after_charge = budget.charged_bytes();
        let peak = budget.high_water_bytes();
        budget.release(rel);
        prop_assert_eq!(budget.charged_bytes(), after_charge.saturating_sub(rel));
        prop_assert_eq!(budget.high_water_bytes(), peak);
    }

    #[test]
    fn cap_profile_roundtrip_subset_algebra_and_unknown_rejection(
        include_time in any::<bool>(),
        include_http in any::<bool>(),
        include_optional_records in any::<bool>(),
        bad_suffix in "[a-z]{3,10}",
    ) {
        let bad_name = format!("nonexistent.{bad_suffix}");
        prop_assert_eq!(
            CapName::parse(&bad_name),
            Err(CapProfileError::UnknownCapability {
                name: bad_name.clone(),
            })
        );

        let mut req_atoms = vec![CapExpr::atom("Screen")];
        if include_time {
            req_atoms.push(CapExpr::atom("time.now"));
        }
        if include_http {
            req_atoms.push(CapExpr::atom("http.fetch"));
        }
        let optional = if include_optional_records {
            vec![OptionalClause {
                id: "opt-records".to_owned(),
                expr: CapExpr::atom("records.read"),
                degrade_note: Some("optional read".to_owned()),
            }]
        } else {
            Vec::new()
        };

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(req_atoms),
            optional,
        };
        let profile = TypedCapProfile::from_doc(&doc);
        prop_assert!(profile.is_ok());
        if let Ok(p) = profile {
            let roundtrip = TypedCapProfile::from_doc(&p.to_doc()).unwrap();
            prop_assert_eq!(p.names(), roundtrip.names());
            prop_assert_eq!(p.required_names(), roundtrip.required_names());
            prop_assert_eq!(p.optional_names(), roundtrip.optional_names());
            prop_assert_eq!(p.has_optional(), include_optional_records);

            // Base Screen-only profile is always a subset of `p`.
            let base_doc = CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::atom("Screen"),
                optional: Vec::new(),
            };
            let base = TypedCapProfile::from_doc(&base_doc).unwrap();
            prop_assert!(base.is_subset_of(&p));
            prop_assert!(base.names_not_in(&p).is_empty());
        }
    }

    #[test]
    fn cross_module_profile_journal_charge_monotonicity(
        payload_len in 0_usize..65_536_usize,
        include_time in any::<bool>(),
    ) {
        let charge = journal_entry_charge(payload_len);
        prop_assert!(charge >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert_eq!(charge, JOURNAL_ENTRY_OVERHEAD_BYTES.saturating_add(payload_len as u64));

        let mut atoms = vec![CapExpr::atom("Screen")];
        if include_time {
            atoms.push(CapExpr::atom("time.now"));
        }
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AllOf(atoms),
            optional: Vec::new(),
        };
        let profile = TypedCapProfile::from_doc(&doc).unwrap();
        let cap_count = profile.names().len() as u64;

        let mut budget = WorldMemoryBudget::new(charge.saturating_mul(cap_count));
        for _ in 0..cap_count {
            prop_assert!(budget.try_charge(charge).is_ok());
        }
        prop_assert!(budget.is_at_limit());
        prop_assert!(budget.try_charge(1).is_err());
    }
}
