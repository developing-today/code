//! Cross-module property tests for `platform_performance` x `fuel_budget`.
//!
//! Run telemetry: model=Gemini, utc=2026-12-25T15:50:34Z,
//! chicago=2026-12-25T09:50:34-06:00,
//! seed=Gemini|2026-12-25T15:50:34Z|2026-12-25T09:50:34-06:00.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::platform_declaration::SignedPlatformDeclaration;
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use id_caps::session_synth::platforms::BuiltinSurface;
use proptest::prelude::*;

const FIXTURE_DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn make_signed_decl(
    seed_byte: u8,
    surface: BuiltinSurface,
) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&[seed_byte; 32]);
    let identity = ProviderIdentity(key.verifying_key().to_bytes());
    let decl = surface.declaration(identity, 1, 1000);
    let signed = SignedPlatformDeclaration::sign(decl, &key);
    (key, signed)
}

fn make_evidence(
    base_digest: String,
    host_profile: &str,
    min_ups: u64,
    samples: u32,
    window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: base_digest,
        guest: "sample-world".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "wasmtime".to_owned(),
        runtime_version: "29.0.0".to_owned(),
        fixture: "ecs-step".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest: FIXTURE_DIGEST.to_owned(),
        entity_count: 1000,
        update_count: 500,
        query_profile: vec!["pos".to_owned(), "vel".to_owned()],
        component_access: vec!["pos:rw".to_owned(), "vel:r".to_owned()],
        host_profile: host_profile.to_owned(),
        cpu_model: "x86_64-generic".to_owned(),
        cpu_cores: 4,
        memory_bytes: 4 * 1024 * 1024 * 1024,
        os_release: "linux-6.12".to_owned(),
        minimum_updates_per_second: min_ups,
        sample_count: samples,
        measurement_window_ms: window_ms,
    }
}

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    prop::sample::select(BuiltinSurface::ALL.to_vec())
}

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

proptest! {
    #[test]
    fn prop_performance_budget_and_sampling_floor_classification(
        seed_byte in 1u8..=250,
        surface in arb_surface(),
        observed_ups in 1u64..100_000,
        required_ups in 1u64..100_000,
        observed_samples in 1u32..50,
        min_samples in 1u32..50,
        observed_window_ms in 10u64..5_000,
        min_window_ms in 10u64..5_000,
    ) {
        let (key, signed_decl) = make_signed_decl(seed_byte, surface);
        let ev = make_evidence(
            signed_decl.digest(),
            "ci-linux-4c",
            observed_ups,
            observed_samples,
            observed_window_ms,
        );
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);

        // Absent evidence is always Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&signed_decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            assess_update_budget(&signed_decl, None, "ci-linux-4c", required_ups),
            PerformanceBudgetStatus::Unknown
        );

        // Verified evidence classifies strictly by observed >= required.
        let status = assess_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "ci-linux-4c",
            FIXTURE_DIGEST,
            required_ups,
        );
        if observed_ups >= required_ups {
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status.clone(),
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status.clone(),
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }

        // Wrong host profile is refused cleanly.
        let wrong_host = assess_update_budget(&signed_decl, Some(&signed_ev), "other-host", required_ups);
        prop_assert!(
            matches!(
                wrong_host,
                PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch { .. })
            ),
            "expected HostProfileMismatch refusal"
        );

        // Sampling floor rejects undersampled verified sidecars.
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(min_samples).unwrap(),
            window_ms: NonZeroU64::new(min_window_ms).unwrap(),
        };
        let sampled = assess_sampled_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "ci-linux-4c",
            FIXTURE_DIGEST,
            required_ups,
            floor,
        );
        if observed_samples < min_samples || observed_window_ms < min_window_ms {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples,
                    observed_window_ms,
                })
            );
        } else {
            prop_assert_eq!(sampled, Ok(status));
        }
    }

    #[test]
    fn prop_performance_gated_fuel_ledger_conserves_units_across_outcomes(
        seed_byte in 1u8..=250,
        surface in arb_surface(),
        initial_units in 1_000u64..100_000,
        max_guest in 1u64..400,
        max_host in 0u64..400,
        trap_ratio in 0u64..=100,
        guest_ratio in 0u64..=100,
        host_ratio in 0u64..=100,
        outcome in arb_outcome(),
    ) {
        let (key, signed_decl) = make_signed_decl(seed_byte, surface);
        let ev = make_evidence(signed_decl.digest(), "ci-linux-4c", 10_000, 10, 1_000);
        let signed_ev = SignedPlatformPerformanceEvidence::sign(ev, &key);
        let perf = assess_fixture_update_budget(
            &signed_decl,
            Some(&signed_ev),
            "ci-linux-4c",
            FIXTURE_DIGEST,
            1_000,
        );
        prop_assert!(perf.meets_budget());

        let mut ledger = FuelLedger::new();
        let effects: BTreeSet<String> = ["kv.get".to_owned(), "time.now".to_owned()].into_iter().collect();
        let grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: Some(signed_decl.declaration.platform.clone()),
            effect_classes: effects.clone(),
            expires_at_ms: 10_000,
            revoked: false,
        };
        ledger.issue(grant, initial_units).unwrap();

        let trap_guest_charge = (max_guest * trap_ratio) / 100;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: signed_ev.evidence.digest(),
            executor: signed_decl.declaration.platform.clone(),
            payer: "acct-1".to_owned(),
            effect_classes: effects,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };

        ledger.reserve("inv-1", "g-root", &quote, 1_000).unwrap();
        prop_assert!(ledger.has_open_reservation("inv-1"));
        // Idempotent duplicate reserve succeeds.
        ledger.reserve("inv-1", "g-root", &quote, 1_000).unwrap();

        let bal_mid = ledger.balance("g-root").unwrap();
        prop_assert_eq!(bal_mid.total(), u128::from(initial_units));
        prop_assert_eq!(bal_mid.reserved, max_guest + max_host);

        let measured_guest = (max_guest * guest_ratio) / 100;
        let measured_host = (max_host * host_ratio) / 100;
        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec![signed_ev.evidence.digest()],
        };
        let receipt = ledger.settle("inv-1", &measurement).unwrap();
        prop_assert!(!ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.settled_count(), 1);
        prop_assert_eq!(ledger.receipt("inv-1"), Some(&receipt));

        // Idempotent settle returns identical receipt.
        let receipt2 = ledger.settle("inv-1", &measurement).unwrap();
        prop_assert_eq!(receipt2, receipt.clone());

        // Conservation: debited + released == reserved, and grant total == initial_units.
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );
        match outcome {
            ExecutionOutcome::Succeeded => {
                prop_assert_eq!(receipt.debited_guest, measured_guest);
                prop_assert_eq!(receipt.debited_host, measured_host);
            }
            ExecutionOutcome::Trapped => {
                prop_assert_eq!(receipt.debited_guest, trap_guest_charge);
                prop_assert_eq!(receipt.debited_host, measured_host);
            }
            ExecutionOutcome::NotStarted => {
                prop_assert_eq!(receipt.debited_guest, 0);
                prop_assert_eq!(receipt.debited_host, 0);
            }
        }
        let bal_end = ledger.balance("g-root").unwrap();
        prop_assert_eq!(bal_end.total(), u128::from(initial_units));
        prop_assert_eq!(bal_end.reserved, 0);
        prop_assert_eq!(u128::from(bal_end.consumed), receipt.debited_total());

        // Reusing settled invocation ID with a different quote or measurement conflicts.
        let mut alt_quote = quote;
        alt_quote.quote_id = "q-2".to_owned();
        prop_assert_eq!(
            ledger.reserve("inv-1", "g-root", &alt_quote, 1_000),
            Err(BudgetRefusal::Conflict("inv-1".to_owned()))
        );
    }

    #[test]
    fn prop_split_narrowing_and_parent_revocation_preserve_totals(
        parent_units in 500u64..50_000,
        split_ratio in 1u64..=100,
        parent_expiry in 5_000u64..50_000,
        child_offset in 0u64..4_000,
    ) {
        let mut ledger = FuelLedger::new();
        let all_effects: BTreeSet<String> = ["kv.get".to_owned(), "kv.set".to_owned()].into_iter().collect();
        let narrow_effects: BTreeSet<String> = ["kv.get".to_owned()].into_iter().collect();

        let root = BudgetGrant {
            grant_id: "root".to_owned(),
            parent: None,
            payer: "acct-a".to_owned(),
            executor: None,
            effect_classes: all_effects,
            expires_at_ms: parent_expiry,
            revoked: false,
        };
        ledger.issue(root, parent_units).unwrap();

        let split_amt = (parent_units * split_ratio) / 100;
        let child_expiry = parent_expiry.saturating_sub(child_offset).max(1_001);
        let child = BudgetGrant {
            grant_id: "child".to_owned(),
            parent: Some("root".to_owned()),
            payer: "acct-a".to_owned(),
            executor: Some("web_wasm".to_owned()),
            effect_classes: narrow_effects.clone(),
            expires_at_ms: child_expiry,
            revoked: false,
        };
        ledger.split(child, split_amt, 1_000).unwrap();

        let p_bal = ledger.balance("root").unwrap();
        let c_bal = ledger.balance("child").unwrap();
        prop_assert_eq!(p_bal.total() + c_bal.total(), u128::from(parent_units));
        prop_assert_eq!(c_bal.available, split_amt);

        // Revoking root blocks child reservation without mutating balances.
        ledger.revoke("root").unwrap();
        let quote = FuelQuote {
            quote_id: "q-child".to_owned(),
            app_digest: FIXTURE_DIGEST.to_owned(),
            executor: "web_wasm".to_owned(),
            payer: "acct-a".to_owned(),
            effect_classes: narrow_effects,
            max_guest_units: split_amt.min(10),
            max_host_units: 0,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: child_expiry,
        };
        prop_assert_eq!(
            ledger.reserve("inv-child", "child", &quote, 1_000),
            Err(BudgetRefusal::Revoked("root".to_owned()))
        );
        prop_assert_eq!(ledger.balance("child"), Some(c_bal));
    }
}
