//! Cross-module property-based tests for `fuel_budget` and `library_gate`.
//!
//! Run telemetry:
//! - Active Model: `Gemini` (the executing runtime exposes only the generic name `Gemini`)
//! - Run Timestamp (UTC): `2026-12-29T09:47:20Z`
//! - Run Timestamp (`America/Chicago`): `2026-12-29T03:47:20-06:00`
//! - Randomization Seed: `Gemini|2026-12-29T09:47:20Z|2026-12-29T03:47:20-06:00`

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const CATALOG_CAPS: [&str; 5] = [
    "RocCap",
    "records.read",
    "chat.say",
    "schedule.at",
    "time.now",
];

fn cap_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(b0, b1, b2, b3, b4)| {
            let flags = [b0, b1, b2, b3, b4];
            CATALOG_CAPS
                .iter()
                .zip(flags)
                .filter_map(|(name, keep)| keep.then(|| (*name).to_owned()))
                .collect()
        })
}

fn outcome_strategy() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn make_root_grant(
    grant_id: &str,
    payer: &str,
    executor: Option<&str>,
    effect_classes: BTreeSet<String>,
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes,
        expires_at_ms,
        revoked: false,
    }
}

fn make_quote(
    quote_id: &str,
    executor: &str,
    payer: &str,
    effect_classes: BTreeSet<String>,
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "blake3:app-digest".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes,
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

fn make_resolution_record(
    reqs: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "world-alpha".to_owned(),
        library_name: "lib-alpha".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:deadbeef".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/standard".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn fuel_ledger_reserve_settle_conserves_total_across_outcomes(
        max_guest in 1_u64..=10_000_u64,
        max_host in 0_u64..=10_000_u64,
        trap_raw in 0_u64..=10_000_u64,
        measured_guest_raw in 0_u64..=10_000_u64,
        measured_host_raw in 0_u64..=10_000_u64,
        slack in 0_u64..=5_000_u64,
        outcome in outcome_strategy(),
    ) {
        let trap_charge = trap_raw.min(max_guest);
        let measured_guest = measured_guest_raw.min(max_guest);
        let measured_host = measured_host_raw.min(max_host);
        let reserve_total = max_guest.saturating_add(max_host);
        let initial_amount = reserve_total.saturating_add(slack);

        let effects = BTreeSet::from(["records.read".to_owned()]);
        let grant = make_root_grant("g-root", "alice", Some("exec-1"), effects.clone(), 50_000);
        let quote = make_quote(
            "q-1",
            "exec-1",
            "alice",
            effects,
            max_guest,
            max_host,
            trap_charge,
            40_000,
        );

        let mut ledger = FuelLedger::new();
        prop_assert_eq!(ledger.issue(grant, initial_amount), Ok(()));
        prop_assert_eq!(ledger.grant_count(), 1);

        // Reserve and verify idempotent repeat.
        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, 1_000), Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, 1_000), Ok(()));

        // Conflicting reuse of open invocation ID must fail without mutating balances.
        let mut alt_quote = quote.clone();
        alt_quote.quote_id = "q-different".to_owned();
        prop_assert_eq!(
            ledger.reserve("inv-1", "g-root", &alt_quote, 1_000),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );

        if let Some(bal) = ledger.balance("g-root") {
            prop_assert_eq!(bal.total(), u128::from(initial_amount));
            prop_assert_eq!(bal.reserved, reserve_total);
            prop_assert_eq!(bal.available, slack);
        } else {
            return Err(TestCaseError::fail("missing g-root balance"));
        }

        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec!["rcpt-1".to_owned()],
        };
        let Ok(receipt) = ledger.settle("inv-1", &measurement) else {
            return Err(TestCaseError::fail("settle failed on valid measurement"));
        };
        prop_assert!(!ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.settled_count(), 1);
        prop_assert_eq!(ledger.receipt("inv-1"), Some(&receipt));

        let (expected_guest, expected_host) = match outcome {
            ExecutionOutcome::Succeeded => (measured_guest, measured_host),
            ExecutionOutcome::Trapped => (trap_charge, measured_host),
            ExecutionOutcome::NotStarted => (0, 0),
        };
        prop_assert_eq!(receipt.debited_guest, expected_guest);
        prop_assert_eq!(receipt.debited_host, expected_host);
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );

        if let Some(bal) = ledger.balance("g-root") {
            prop_assert_eq!(bal.total(), u128::from(initial_amount));
            prop_assert_eq!(bal.reserved, 0);
            prop_assert_eq!(u128::from(bal.consumed), receipt.debited_total());
        } else {
            return Err(TestCaseError::fail("missing g-root balance after settle"));
        }

        // Idempotent repeat settle returns identical receipt; altered measurement conflicts.
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));
        let mut altered = measurement;
        altered.effect_receipts.push("rcpt-2".to_owned());
        prop_assert_eq!(
            ledger.settle("inv-1", &altered),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );
    }

    #[test]
    fn fuel_ledger_invalid_quotes_and_over_reserve_refuse_without_mutation(
        max_guest in 10_u64..=1_000_u64,
        max_host in 10_u64..=1_000_u64,
        excess in 1_u64..=500_u64,
        exceed_guest in any::<bool>(),
    ) {
        let effects = BTreeSet::from(["chat.say".to_owned()]);
        let grant = make_root_grant("g-1", "bob", None, effects.clone(), 10_000);
        let mut ledger = FuelLedger::new();
        prop_assert_eq!(ledger.issue(grant, 10_000), Ok(()));

        // Trap charge above max_guest_units -> InvalidQuote.
        let bad_trap = make_quote(
            "q-bad-trap",
            "exec-a",
            "bob",
            effects.clone(),
            max_guest,
            max_host,
            max_guest.saturating_add(excess),
            9_000,
        );
        prop_assert_eq!(
            ledger.reserve("inv-bad", "g-1", &bad_trap, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );

        // Overflowing reserve_total -> InvalidQuote.
        let overflow_quote = make_quote(
            "q-overflow",
            "exec-a",
            "bob",
            effects.clone(),
            u64::MAX,
            1,
            0,
            9_000,
        );
        prop_assert_eq!(
            ledger.reserve("inv-ovf", "g-1", &overflow_quote, 1_000),
            Err(BudgetRefusal::InvalidQuote)
        );

        // Expired quote -> Expired.
        let expired_quote = make_quote(
            "q-exp",
            "exec-a",
            "bob",
            effects.clone(),
            max_guest,
            max_host,
            0,
            1_000,
        );
        prop_assert_eq!(
            ledger.reserve("inv-exp", "g-1", &expired_quote, 1_000),
            Err(BudgetRefusal::Expired)
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);

        // Valid reserve followed by OverReserve settle must leave reservation open and balances untouched.
        let ok_quote = make_quote(
            "q-ok",
            "exec-a",
            "bob",
            effects,
            max_guest,
            max_host,
            max_guest / 2,
            9_000,
        );
        prop_assert_eq!(ledger.reserve("inv-ok", "g-1", &ok_quote, 1_000), Ok(()));
        let before_bal = ledger.balance("g-1");
        let over_meas = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: if exceed_guest {
                max_guest.saturating_add(excess)
            } else {
                max_guest
            },
            host_units: if exceed_guest {
                max_host
            } else {
                max_host.saturating_add(excess)
            },
            effect_receipts: Vec::new(),
        };
        prop_assert_eq!(ledger.settle("inv-ok", &over_meas), Err(BudgetRefusal::OverReserve));
        prop_assert!(ledger.has_open_reservation("inv-ok"));
        prop_assert_eq!(ledger.balance("g-1"), before_bal);
    }

    #[test]
    fn fuel_ledger_split_narrowing_and_ancestor_revocation_cascade(
        root_amount in 100_u64..=10_000_u64,
        child_share in 20_u64..=100_u64,
        grand_share in 1_u64..=20_u64,
    ) {
        let child_amt = child_share.min(root_amount);
        let grand_amt = grand_share.min(child_amt);

        let root_effects = BTreeSet::from(["chat.say".to_owned(), "records.read".to_owned()]);
        let child_effects = BTreeSet::from(["records.read".to_owned()]);

        let mut ledger = FuelLedger::new();
        let root = make_root_grant("root", "alice", None, root_effects, 20_000);
        prop_assert_eq!(ledger.issue(root, root_amount), Ok(()));

        // Child attempting to widen expiry is refused.
        let wide_expiry = BudgetGrant {
            grant_id: "child-wide-exp".to_owned(),
            parent: Some("root".to_owned()),
            payer: "alice".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: child_effects.clone(),
            expires_at_ms: 25_000,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(wide_expiry, child_amt, 1_000), Err(BudgetRefusal::Widening));

        // Child with unpermitted effect class is refused.
        let wide_effect = BudgetGrant {
            grant_id: "child-wide-eff".to_owned(),
            parent: Some("root".to_owned()),
            payer: "alice".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["time.now".to_owned()]),
            expires_at_ms: 15_000,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(wide_effect, child_amt, 1_000),
            Err(BudgetRefusal::EffectNotAllowed("time.now".to_owned()))
        );

        // Valid child split, then valid grandchild split.
        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "alice".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: child_effects.clone(),
            expires_at_ms: 15_000,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(child, child_amt, 1_000), Ok(()));

        // Grandchild attempting to widen executor back to None is refused.
        let wide_exec = BudgetGrant {
            grant_id: "grand-wide-exec".to_owned(),
            parent: Some("child".to_owned()),
            payer: "alice".to_owned(),
            executor: None,
            effect_classes: child_effects.clone(),
            expires_at_ms: 12_000,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(wide_exec, grand_amt, 1_000), Err(BudgetRefusal::Widening));

        let grand = BudgetGrant {
            grant_id: "grand".to_owned(),
            parent: Some("child".to_owned()),
            payer: "alice".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: child_effects.clone(),
            expires_at_ms: 12_000,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(grand, grand_amt, 1_000), Ok(()));

        // Total balance across root + child + grand equals original root_amount.
        let sum_total = ledger.balance("root").map_or(0, |b| b.total())
            + ledger.balance("child").map_or(0, |b| b.total())
            + ledger.balance("grand").map_or(0, |b| b.total());
        prop_assert_eq!(sum_total, u128::from(root_amount));

        // Revoking root cascades to block reserves on grandchild naming "root".
        prop_assert_eq!(ledger.revoke("root"), Ok(()));
        let q = make_quote("q-g", "exec-1", "alice", child_effects, grand_amt, 0, 0, 10_000);
        prop_assert_eq!(
            ledger.reserve("inv-g", "grand", &q, 1_500),
            Err(BudgetRefusal::Revoked("root".to_owned()))
        );
    }

    #[test]
    fn fuel_ledger_json_round_trip_preserves_state_and_settlement(
        max_guest in 10_u64..=500_u64,
        max_host in 0_u64..=500_u64,
    ) {
        let effects = BTreeSet::from(["records.read".to_owned()]);
        let mut ledger = FuelLedger::new();
        let root = make_root_grant("r1", "carol", Some("ex"), effects.clone(), 50_000);
        let amount = max_guest.saturating_add(max_host).saturating_mul(2);
        prop_assert_eq!(ledger.issue(root, amount), Ok(()));

        let q1 = make_quote("q1", "ex", "carol", effects.clone(), max_guest, max_host, 0, 40_000);
        let q2 = make_quote("q2", "ex", "carol", effects, max_guest, max_host, 0, 40_000);
        prop_assert_eq!(ledger.reserve("i1", "r1", &q1, 1_000), Ok(()));
        let m1 = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest / 2,
            host_units: max_host / 2,
            effect_receipts: vec!["h1".to_owned()],
        };
        let Ok(rcpt1) = ledger.settle("i1", &m1) else {
            return Err(TestCaseError::fail("settle i1 failed"));
        };
        prop_assert_eq!(ledger.reserve("i2", "r1", &q2, 1_100), Ok(()));

        let Ok(json) = serde_json::to_string(&ledger) else {
            return Err(TestCaseError::fail("to_string failed"));
        };
        let Ok(mut restored) = serde_json::from_str::<FuelLedger>(&json) else {
            return Err(TestCaseError::fail("from_str failed"));
        };
        prop_assert_eq!(&restored, &ledger);
        prop_assert_eq!(restored.settle("i1", &m1), Ok(rcpt1));
        prop_assert!(restored.settle("i2", &m1).is_ok());
        prop_assert_eq!(restored.settled_count(), 2);
        prop_assert_eq!(restored.open_reservation_count(), 0);
    }

    #[test]
    fn library_gate_accepts_iff_subsets_and_certified_hold(
        declared in cap_subset_strategy(),
        discovered_mask in cap_subset_strategy(),
        certified in any::<bool>(),
    ) {
        let discovered: BTreeSet<String> = declared.intersection(&discovered_mask).cloned().collect();
        let reqs: Vec<PlatformRequirement> = declared
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let rec = make_resolution_record(reqs, false, ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: declared.clone(),
            world_requested: declared,
            discovered_used: discovered,
            discovered_used_certified: certified,
            require_checked: true,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        if certified {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert_eq!(verdict.diagnostic, None);
        } else {
            let GateOutcome::Refused(failures) = &verdict.outcome else {
                return Err(TestCaseError::fail("uncertified used set must be refused"));
            };
            prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UncertifiedUsedSet));
            if let Some(diag) = &verdict.diagnostic {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
                prop_assert!(diag.to_string().contains("uncertified_used_set"));
            } else {
                return Err(TestCaseError::fail("refused verdict must carry diagnostic"));
            }
        }
    }

    #[test]
    fn library_gate_reports_exhaustive_sorted_excess_across_subreasons(
        declared in cap_subset_strategy(),
        extra_discovered in cap_subset_strategy(),
    ) {
        // Add one unknown requirement and one pinned version mismatch alongside declared catalog caps.
        let mut reqs: Vec<PlatformRequirement> = declared
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        reqs.push(PlatformRequirement {
            name: "bogus.unknown_cap".to_owned(),
            version_pin: None,
        });
        reqs.push(PlatformRequirement {
            name: "RocCap".to_owned(),
            version_pin: Some(999_999),
        });

        let rec = make_resolution_record(reqs, true, ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: extra_discovered.clone(),
            discovered_used_certified: true,
            require_checked: true,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let GateOutcome::Refused(failures) = &verdict.outcome else {
            return Err(TestCaseError::fail("expected Refused outcome"));
        };
        prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UnknownRequirement));
        prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::VersionMismatch));
        prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::UnverifiedProvenance));

        // Every reported excess list must be sorted ascending by name.
        for f in failures {
            let names: Vec<&str> = f.excess.iter().map(|e| e.name.as_str()).collect();
            let mut sorted = names.clone();
            sorted.sort_unstable();
            prop_assert_eq!(names, sorted);
        }

        // Check DeclarationMismatch covers exact discovered \ (declared U {"RocCap", "bogus.unknown_cap"}).
        let mut all_declared = declared.clone();
        all_declared.insert("RocCap".to_owned());
        all_declared.insert("bogus.unknown_cap".to_owned());
        let expected_undeclared: Vec<String> =
            extra_discovered.difference(&all_declared).cloned().collect();
        let decl_failure = failures
            .iter()
            .find(|f| f.subreason == GateSubreason::DeclarationMismatch);
        if expected_undeclared.is_empty() {
            prop_assert!(decl_failure.is_none());
        } else if let Some(df) = decl_failure {
            let actual: Vec<String> = df.excess.iter().map(|e| e.name.clone()).collect();
            prop_assert_eq!(actual, expected_undeclared);
        } else {
            return Err(TestCaseError::fail("missing DeclarationMismatch failure"));
        }
    }

    #[test]
    fn library_gate_forwards_resolution_refusal_without_diagnostic(
        variant in 0_u8..3_u8,
        certified in any::<bool>(),
    ) {
        let refusal = match variant {
            0 => ResolutionRefusal::Cycle {
                cycle: vec!["a (h1)".to_owned(), "a (h1)".to_owned()],
            },
            1 => ResolutionRefusal::UnknownManifest {
                hash: "blake3:missing".to_owned(),
            },
            _ => ResolutionRefusal::PinConflict {
                name: "records.read".to_owned(),
                pins: vec![1, 2],
            },
        };
        let rec = make_resolution_record(
            Vec::new(),
            true,
            ResolutionOutcome::Refused(refusal.clone()),
        );
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: certified,
            require_checked: true,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert_eq!(verdict.outcome, GateOutcome::ResolutionRefused(refusal));
        prop_assert_eq!(verdict.diagnostic, None);
    }

    #[test]
    fn xmod_library_gate_world_ceiling_aligns_with_fuel_ledger_effect_classes(
        world_requested in cap_subset_strategy(),
        lib_required in cap_subset_strategy(),
        guest_units in 10_u64..=500_u64,
    ) {
        let reqs: Vec<PlatformRequirement> = lib_required
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let rec = make_resolution_record(reqs, false, ResolutionOutcome::Resolved);
        let all_caps: BTreeSet<String> = CATALOG_CAPS.iter().map(|s| (*s).to_owned()).collect();
        let inputs = GateInputs {
            platform_surface: all_caps,
            world_requested: world_requested.clone(),
            discovered_used: lib_required.clone(),
            discovered_used_certified: true,
            require_checked: true,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);

        // Mirror the world's requested set as the FuelLedger grant's allowed effect_classes.
        let mut ledger = FuelLedger::new();
        let grant = make_root_grant(
            "world-grant",
            "world-owner",
            Some("exec-1"),
            world_requested.clone(),
            100_000,
        );
        prop_assert_eq!(ledger.issue(grant, 10_000), Ok(()));
        let quote = make_quote(
            "q-import",
            "exec-1",
            "world-owner",
            lib_required.clone(),
            guest_units,
            0,
            0,
            50_000,
        );
        let reserve_res = ledger.reserve("inv-import", "world-grant", &quote, 1_000);

        if lib_required.is_subset(&world_requested) {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert_eq!(reserve_res, Ok(()));
        } else {
            let GateOutcome::Refused(failures) = &verdict.outcome else {
                return Err(TestCaseError::fail("unrequested cap must fail gate"));
            };
            prop_assert!(failures.iter().any(|f| f.subreason == GateSubreason::NotRequested));
            prop_assert!(matches!(reserve_res, Err(BudgetRefusal::EffectNotAllowed(_))));
        }
    }
}
