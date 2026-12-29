//! Cross-module property-based tests for `session_synth::platforms` and
//! `world_limits` (`id-caps`, Run 162 / `024625z`).
//!
//! Covers `BuiltinSurface` canonical/alias parsing, serde round-trip,
//! deterministic Ed25519 identity derivation, `platform_aliases_match`
//! symmetry and transport non-conflation, core conformance kit validation
//! across all 6 surfaces, `journal_entry_charge` monotonicity/saturation,
//! `WorldMemoryBudget` charge/release/lowered-limit invariants,
//! `WorldExecutionProfile` validation floors and `resolve` clamping beneath
//! hard ceilings, and cross-module surface-declaration memory accounting.

use std::time::Duration;

use id_caps::conformance_kit::run_core_conformance_kit;
use id_caps::platform_declaration::validate_platform_declaration;
use id_caps::session_synth::{
    BuiltinSurface, all_builtin_surface_declarations, default_surface_identity,
    platform_aliases_match, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WORLD_MEMORY_BASE_BYTES, WorldExecutionProfile,
    WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

const WASM_PAGE_BYTES: u64 = 64 * 1024;
const NATIVE_MEM_FLOOR_BYTES: u64 = 16 * 1024 * 1024;

const ALL_PLATFORM_TOKENS: [&str; 14] = [
    "web_html",
    "roc-html",
    "web_wasm",
    "roc-web-wasm",
    "cli_terminal",
    "roc-stdio",
    "roc-ssh",
    "roc-telnet",
    "gemini",
    "roc-gemini",
    "gopher",
    "roc-gopher",
    "world_session",
    "roc-world",
];

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0usize..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

proptest! {
    #[test]
    fn builtin_surface_parse_roundtrip_serde_and_distinct_identities(
        surface in arb_surface(),
        other in arb_surface(),
        unknown_suffix in "[a-z0-9_]{1,12}",
    ) {
        prop_assert_eq!(BuiltinSurface::parse(surface.canonical_name()), Some(surface));
        prop_assert_eq!(BuiltinSurface::parse(surface.app_manifest_alias()), Some(surface));
        prop_assert!(platform_aliases_match(
            surface.canonical_name(),
            surface.app_manifest_alias()
        ));
        prop_assert!(platform_aliases_match(
            surface.app_manifest_alias(),
            surface.canonical_name()
        ));

        let unknown = format!("unknown_surface_{unknown_suffix}");
        prop_assert_eq!(BuiltinSurface::parse(&unknown), None);

        // Deterministic, collision-free Ed25519 surface identities.
        let id_a = default_surface_identity(surface);
        let id_a_again = default_surface_identity(surface);
        let id_b = default_surface_identity(other);
        prop_assert_eq!(id_a, id_a_again);
        prop_assert_eq!(id_a == id_b, surface == other);

        // Serde JSON wire representation matches canonical snake_case name.
        let json = serde_json::to_string(&surface)
            .map_err(|err| TestCaseError::fail(format!("serialize BuiltinSurface failed: {err}")))?;
        prop_assert_eq!(json.as_str(), format!("\"{}\"", surface.canonical_name()));
        let decoded: BuiltinSurface = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize BuiltinSurface failed: {err}")))?;
        prop_assert_eq!(decoded, surface);
    }

    #[test]
    fn platform_aliases_match_symmetry_and_transport_non_conflation(
        idx_a in 0usize..ALL_PLATFORM_TOKENS.len(),
        idx_b in 0usize..ALL_PLATFORM_TOKENS.len(),
    ) {
        let a = ALL_PLATFORM_TOKENS[idx_a];
        let b = ALL_PLATFORM_TOKENS[idx_b];

        // Reflexivity and symmetry.
        prop_assert!(platform_aliases_match(a, a));
        prop_assert_eq!(platform_aliases_match(a, b), platform_aliases_match(b, a));

        // Distinct CLI transport aliases must never conflate with each other.
        prop_assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
        prop_assert!(platform_aliases_match("cli_terminal", "roc-stdio"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
        prop_assert!(!platform_aliases_match("roc-ssh", "roc-stdio"));
        prop_assert!(!platform_aliases_match("roc-telnet", "roc-stdio"));
    }

    #[test]
    fn builtin_surface_declarations_valid_and_core_conformance_passes(
        surface in arb_surface(),
        epoch in 1u64..10_000,
        issued_at in 1u64..10_000_000,
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);

        // Declaration platform strings are the canonical name for every
        // surface except Gemini, whose declaration is bridged from
        // id-platform-gemini and carries its app-manifest alias
        // "roc-gemini" (platforms.rs `gemini_surface_platform_declaration`;
        // cf. wants_protocol_session_synth_platforms_contract.rs).
        let expected_platform = if surface == BuiltinSurface::Gemini {
            surface.app_manifest_alias()
        } else {
            surface.canonical_name()
        };
        prop_assert_eq!(decl.platform.as_str(), expected_platform);
        prop_assert_eq!(BuiltinSurface::parse(decl.platform.as_str()), Some(surface));
        prop_assert_eq!(decl.identity, identity);
        prop_assert_eq!(decl.epoch, epoch);
        prop_assert_eq!(decl.issued_at, issued_at);
        prop_assert!(validate_platform_declaration(&decl, None).is_ok());

        let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        prop_assert_eq!(report.failed, 0);
        prop_assert!(report.all_passed());
        prop_assert_eq!(report.total, report.passed);

        let all_decls = all_builtin_surface_declarations(identity, epoch, issued_at);
        prop_assert_eq!(all_decls.len(), BuiltinSurface::ALL.len());

        let reports = verify_all_builtin_surfaces_conformance(
            identity,
            epoch,
            issued_at,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(reports.len(), BuiltinSurface::ALL.len());
        for rep in reports {
            prop_assert_eq!(rep.failed, 0);
            prop_assert!(rep.all_passed());
        }
    }

    #[test]
    fn journal_entry_charge_monotonic_and_saturating(
        len_a in any::<usize>(),
        len_b in any::<usize>(),
    ) {
        prop_assert_eq!(journal_entry_charge(0), JOURNAL_ENTRY_OVERHEAD_BYTES);
        let (lo, hi) = if len_a <= len_b {
            (len_a, len_b)
        } else {
            (len_b, len_a)
        };
        prop_assert!(journal_entry_charge(lo) <= journal_entry_charge(hi));
        prop_assert!(journal_entry_charge(usize::MAX) >= JOURNAL_ENTRY_OVERHEAD_BYTES);
    }

    #[test]
    fn world_memory_budget_charge_release_and_atomic_refusal(
        limit_bytes in 0u64..1_000_000,
        ops in proptest::collection::vec((any::<bool>(), 0u64..200_000), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit_bytes);
        prop_assert_eq!(budget.limit_bytes(), limit_bytes);
        prop_assert_eq!(budget.charged_bytes(), 0);
        prop_assert_eq!(budget.high_water_bytes(), 0);
        prop_assert_eq!(budget.refusal_count(), 0);
        prop_assert!(!budget.has_refusals());

        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let res = budget.try_charge(amount);
                match expected_charged.checked_add(amount) {
                    Some(total) if total <= limit_bytes => {
                        prop_assert!(res.is_ok());
                        expected_charged = total;
                        expected_high_water = expected_high_water.max(total);
                    }
                    _ => {
                        expected_refusals = expected_refusals.saturating_add(1);
                        let err = match res {
                            Err(refusal) => refusal,
                            Ok(()) => {
                                return Err(TestCaseError::fail(
                                    "expected budget refusal but charge succeeded",
                                ));
                            }
                        };
                        prop_assert_eq!(err.limit_bytes, limit_bytes);
                        prop_assert_eq!(err.charged_bytes, expected_charged);
                        prop_assert_eq!(err.requested_bytes, amount);
                        prop_assert_eq!(
                            err.deficit_bytes(),
                            expected_charged
                                .saturating_add(amount)
                                .saturating_sub(limit_bytes)
                        );
                        prop_assert!(!err.to_string().is_empty());
                    }
                }
            } else {
                budget.release(amount);
                expected_charged = expected_charged.saturating_sub(amount);
            }

            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.has_refusals(), expected_refusals > 0);
            prop_assert!(budget.charged_bytes() <= limit_bytes);
            prop_assert!(budget.high_water_bytes() <= limit_bytes);
            prop_assert_eq!(
                budget.remaining_bytes(),
                limit_bytes.saturating_sub(expected_charged)
            );
            prop_assert_eq!(budget.is_at_limit(), expected_charged >= limit_bytes);
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
            prop_assert!(budget.utilization_bps() <= budget.high_water_bps());
        }
    }

    #[test]
    fn world_memory_budget_lowered_limit_refuses_zero_and_caps_bps(
        initial_limit in 1_000u64..100_000,
        charge in 500u64..1_000,
        drop_below in 1u64..500,
    ) {
        let mut budget = WorldMemoryBudget::new(initial_limit);
        budget
            .try_charge(charge)
            .map_err(|err| TestCaseError::fail(format!("initial charge failed: {err}")))?;

        let lowered_limit = charge - drop_below;
        budget.set_limit_bytes(lowered_limit);

        prop_assert_eq!(budget.limit_bytes(), lowered_limit);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_at_limit());
        prop_assert_eq!(budget.utilization_bps(), 10_000);
        prop_assert_eq!(budget.high_water_bps(), 10_000);

        // Even a 0-byte charge is refused while charged > lowered_limit.
        prop_assert!(budget.try_charge(0).is_err());

        // Releasing the excess restores charged == lowered_limit, admitting 0-byte charge.
        budget.release(drop_below);
        prop_assert_eq!(budget.charged_bytes(), lowered_limit);
        prop_assert!(budget.try_charge(0).is_ok());
    }

    #[test]
    fn world_execution_profile_validation_floors_and_serde_deny_unknown(
        wasm_fuel in prop_oneof![Just(None), Just(Some(0u64)), (1u64..100_000).prop_map(Some)],
        wasm_memory_bytes in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            Just(Some(WASM_PAGE_BYTES - 1)),
            (WASM_PAGE_BYTES..WASM_PAGE_BYTES * 64).prop_map(Some),
        ],
        wasm_message_bytes in prop_oneof![Just(None), Just(Some(0u64)), (1u64..100_000).prop_map(Some)],
        native_memory_bytes in prop_oneof![
            Just(None),
            Just(Some(0u64)),
            Just(Some(NATIVE_MEM_FLOOR_BYTES - 1)),
            (NATIVE_MEM_FLOOR_BYTES..NATIVE_MEM_FLOOR_BYTES * 8).prop_map(Some),
        ],
        native_cpu_seconds in prop_oneof![Just(None), Just(Some(0u64)), (1u64..300).prop_map(Some)],
        native_call_deadline_ms in prop_oneof![Just(None), Just(Some(0u64)), (1u64..60_000).prop_map(Some)],
        total_memory_bytes in prop_oneof![Just(None), Just(Some(0u64)), (1u64..100_000_000).prop_map(Some)],
    ) {
        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes,
            wasm_message_bytes,
            native_memory_bytes,
            native_cpu_seconds,
            native_call_deadline_ms,
            total_memory_bytes,
        };

        let expected_valid = wasm_fuel != Some(0)
            && wasm_memory_bytes.is_none_or(|b| b >= WASM_PAGE_BYTES)
            && wasm_message_bytes != Some(0)
            && native_memory_bytes.is_none_or(|b| b >= NATIVE_MEM_FLOOR_BYTES)
            && native_cpu_seconds != Some(0)
            && native_call_deadline_ms != Some(0)
            && total_memory_bytes != Some(0);

        prop_assert_eq!(profile.validate().is_ok(), expected_valid);

        let json = serde_json::to_string(&profile)
            .map_err(|err| TestCaseError::fail(format!("serialize profile failed: {err}")))?;
        let decoded: WorldExecutionProfile = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize profile failed: {err}")))?;
        prop_assert_eq!(decoded, profile);

        // Unknown fields must be rejected due to deny_unknown_fields.
        let mut value: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("json value parse failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("unknown_profile_field".to_owned(), serde_json::json!(42));
        }
        let bad_json = serde_json::to_string(&value)
            .map_err(|err| TestCaseError::fail(format!("json value serialize failed: {err}")))?;
        prop_assert!(serde_json::from_str::<WorldExecutionProfile>(&bad_json).is_err());
    }

    #[test]
    fn world_execution_profile_resolve_clamps_beneath_hard_ceilings(
        wasm_fuel in prop::option::of(1u64..100_000_000),
        wasm_memory_bytes in prop::option::of(WASM_PAGE_BYTES..128 * 1024 * 1024),
        wasm_message_bytes in prop::option::of(1u64..128 * 1024 * 1024),
        native_memory_bytes in prop::option::of(NATIVE_MEM_FLOOR_BYTES..2 * 1024 * 1024 * 1024),
        native_cpu_seconds in prop::option::of(1u64..10_000),
        native_call_deadline_ms in prop::option::of(1u64..10_000_000),
        total_memory_bytes in prop::option::of(1u64..256 * 1024 * 1024),
        burn_conc in 0usize..64,
        per_acct_conc in 0usize..16,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.guest_burn_concurrency = burn_conc;
        hard.guest_burn_per_account_concurrency = per_acct_conc;

        let profile = WorldExecutionProfile {
            wasm_fuel,
            wasm_memory_bytes,
            wasm_message_bytes,
            native_memory_bytes,
            native_cpu_seconds,
            native_call_deadline_ms,
            total_memory_bytes,
        };

        let resolved = profile
            .resolve(hard)
            .map_err(|err| TestCaseError::fail(format!("valid profile resolve failed: {err}")))?;

        // Never raises above server hard ceilings.
        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);

        if let Some(req_total) = total_memory_bytes {
            prop_assert_eq!(resolved.total_memory_bytes, req_total.min(hard.total_memory_bytes));
        } else {
            prop_assert_eq!(resolved.total_memory_bytes, hard.total_memory_bytes);
        }

        if let Some(req_ms) = native_call_deadline_ms {
            prop_assert_eq!(
                resolved.native.call_deadline,
                Duration::from_millis(req_ms).min(hard.native.call_deadline)
            );
        } else {
            prop_assert_eq!(resolved.native.call_deadline, hard.native.call_deadline);
        }

        // Server-wide burn bounds pass through unchanged.
        prop_assert_eq!(resolved.guest_burn_concurrency, burn_conc);
        prop_assert_eq!(resolved.guest_burn_per_account_concurrency, per_acct_conc);

        #[cfg(feature = "sandbox")]
        {
            prop_assert_eq!(resolved.sandbox.module_bytes, hard.sandbox.module_bytes);
            prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
            prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
            prop_assert!(resolved.sandbox.message_bytes <= hard.sandbox.message_bytes);
        }
    }

    #[test]
    fn xmod_builtin_surface_declaration_memory_accounting_and_profile_resolution(
        surface in arb_surface(),
        epoch in 1u64..1_000,
        issued_at in 1u64..1_000_000,
        requested_total_bytes in 1u64..200_000,
    ) {
        let identity = default_surface_identity(surface);
        let decl = surface.declaration(identity, epoch, issued_at);
        let repr_len = format!("{decl:?}").len();
        let entry_charge = journal_entry_charge(repr_len);
        let total_needed = WORLD_MEMORY_BASE_BYTES.saturating_add(entry_charge);

        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            total_memory_bytes: Some(requested_total_bytes),
            ..WorldExecutionProfile::default()
        };
        let resolved = profile
            .resolve(hard)
            .map_err(|err| TestCaseError::fail(format!("profile resolve failed: {err}")))?;

        let mut budget = WorldMemoryBudget::new(resolved.total_memory_bytes);
        let base_res = budget.try_charge(WORLD_MEMORY_BASE_BYTES);
        if resolved.total_memory_bytes < WORLD_MEMORY_BASE_BYTES {
            prop_assert!(base_res.is_err());
            prop_assert_eq!(budget.charged_bytes(), 0);
        } else {
            prop_assert!(base_res.is_ok());
            let entry_res = budget.try_charge(entry_charge);
            if resolved.total_memory_bytes >= total_needed {
                prop_assert!(entry_res.is_ok());
                prop_assert_eq!(budget.charged_bytes(), total_needed);
            } else {
                let refusal = match entry_res {
                    Err(r) => r,
                    Ok(()) => {
                        return Err(TestCaseError::fail(
                            "expected refusal when declaration charge exceeds resolved budget",
                        ));
                    }
                };
                prop_assert_eq!(
                    refusal.deficit_bytes(),
                    total_needed.saturating_sub(resolved.total_memory_bytes)
                );
                prop_assert_eq!(budget.charged_bytes(), WORLD_MEMORY_BASE_BYTES);
            }
        }
    }
}
