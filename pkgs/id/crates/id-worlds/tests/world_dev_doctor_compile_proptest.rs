//! Cross-module property-based tests for `world_dev`, `world_doctor`,
//! and `world_compile` (#20785).

use std::path::PathBuf;

use id_worlds::world::{ModuleProvenance, SourceBuildProvenance};
use id_worlds::world_compile::{
    ActivationRefusal, CompileSpec, FunctionArtifact, FunctionBinding, FunctionInterface,
    FunctionShape, MAX_COMPILE_FILES, check_activation, check_imports, validate_spec,
};
use id_worlds::world_doctor::{
    ABSURD_FUTURE_NOW_MS, DoctorInputs, DoctorReport, Finding, Severity, check_ceiling,
    check_clock, check_profile, run,
};
use id_worlds::world_limits::WorldExecutionProfile;
use proptest::prelude::*;

fn arb_safe_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{0,18}"
}

fn arb_severity() -> impl Strategy<Value = Severity> {
    prop_oneof![
        Just(Severity::Ok),
        Just(Severity::Warn),
        Just(Severity::Fail),
    ]
}

fn make_artifact(interface: FunctionInterface, interface_hash: String) -> FunctionArtifact {
    let function = interface.function().to_owned();
    FunctionArtifact {
        function,
        module: vec![0x00, 0x61, 0x73, 0x6d],
        diagnostics: String::new(),
        provenance: ModuleProvenance::SourceBuild(SourceBuildProvenance {
            schema_version: 1,
            compiler_blake3: "00".repeat(32),
            compiler_version: "roc-test".to_owned(),
            platform_blake3: "11".repeat(32),
            source_blake3: "22".repeat(32),
            arguments: Vec::new(),
            target: "wasm32".to_owned(),
        }),
        module_hash: "33".repeat(32),
        interface,
        interface_hash,
    }
}

proptest! {
    #[test]
    fn compile_validate_spec_and_check_imports_invariants(
        extra_names in prop::collection::btree_set("[a-z][a-z0-9_]{0,12}", 0..MAX_COMPILE_FILES),
        spaces in "[ \t]{1,6}",
        mod_name in "[A-Z][a-zA-Z0-9]{1,12}",
        grant_mode in 0_u8..3_u8,
    ) {
        let mut files = vec![("main.roc".to_owned(), "app [main] { pf: platform \"./platform.roc\" }\n".to_owned())];
        for name in &extra_names {
            files.push((format!("{name}.roc"), "module []\n".to_owned()));
        }
        let spec = CompileSpec {
            files: files.clone(),
            seed: 42,
            native: false,
        };
        if files.len() <= MAX_COMPILE_FILES {
            prop_assert!(validate_spec(&spec).is_ok());
        } else {
            prop_assert!(validate_spec(&spec).is_err());
        }

        // Empty files or wrong first file always rejected.
        let empty_spec = CompileSpec {
            files: Vec::new(),
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&empty_spec).is_err());

        let wrong_first = CompileSpec {
            files: vec![("other.roc".to_owned(), String::new())],
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&wrong_first).is_err());

        // Duplicate filename always rejected.
        let dup_spec = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), String::new()),
                ("main.roc".to_owned(), String::new()),
            ],
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&dup_spec).is_err());

        // Dot-prefixed filename always rejected.
        let hidden_spec = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), String::new()),
                (".secret.roc".to_owned(), String::new()),
            ],
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&hidden_spec).is_err());

        // Import check enforces whitespace-normalized platform module grants.
        let import_spec = CompileSpec {
            files: vec![(
                "main.roc".to_owned(),
                format!("import{spaces}pf.{mod_name} exposing [run]\n"),
            )],
            seed: 0,
            native: false,
        };
        let modules = vec![mod_name.clone()];
        let granted: Vec<String> = match grant_mode {
            0 => Vec::new(),
            1 => vec![mod_name],
            _ => vec!["*".to_owned()],
        };
        let res = check_imports(&import_spec, &modules, &granted);
        if grant_mode == 0 {
            prop_assert!(res.is_err());
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn function_interface_canonical_and_activation_gate(
        func_name in arb_safe_ident(),
        other_name in arb_safe_ident(),
        input_shape in arb_safe_ident(),
        output_shape in arb_safe_ident(),
        state_schema in arb_safe_ident(),
        grants in prop::collection::vec(arb_safe_ident(), 0..8),
    ) {
        prop_assume!(func_name != other_name);

        let shape = FunctionShape {
            input: input_shape.clone(),
            output: output_shape.clone(),
            state_schema: state_schema.clone(),
        };
        let mut rev_dup = grants.clone();
        rev_dup.reverse();
        rev_dup.extend(grants.iter().cloned());

        let iface_a = FunctionInterface::new(func_name.clone(), shape.clone(), grants.clone());
        let iface_b = FunctionInterface::new(func_name.clone(), shape.clone(), rev_dup);

        // Order and duplicate grants canonicalize identically.
        prop_assert_eq!(iface_a.granted(), iface_b.granted());
        prop_assert_eq!(iface_a.canonical_bytes(), iface_b.canonical_bytes());
        prop_assert_eq!(iface_a.interface_hash(), iface_b.interface_hash());
        prop_assert_eq!(iface_a.interface_hash().len(), 64);

        // Changing function name changes canonical bytes.
        let iface_other = FunctionInterface::new(other_name, shape, grants);
        prop_assert_ne!(iface_a.canonical_bytes(), iface_other.canonical_bytes());

        // Activation gate: exact match succeeds.
        let binding = FunctionBinding::expecting(&iface_a);
        let good_artifact = make_artifact(iface_a.clone(), iface_a.interface_hash());
        prop_assert_eq!(check_activation(&binding, &good_artifact), Ok(()));

        // Activation gate: wrong function name refused.
        let wrong_fn_artifact = make_artifact(iface_other.clone(), iface_other.interface_hash());
        prop_assert!(matches!(
            check_activation(&binding, &wrong_fn_artifact),
            Err(ActivationRefusal::WrongFunction { .. })
        ), "expected the asserted condition to hold");

        // Activation gate: recorded hash disagrees with descriptor refused.
        let bad_hash = "ff".repeat(32);
        let tampered_hash = if bad_hash == iface_a.interface_hash() {
            "00".repeat(32)
        } else {
            bad_hash
        };
        let inconsistent_artifact = make_artifact(iface_a.clone(), tampered_hash.clone());
        prop_assert!(matches!(
            check_activation(&binding, &inconsistent_artifact),
            Err(ActivationRefusal::InconsistentInterface { .. })
        ), "expected the asserted condition to hold");

        // Activation gate: mismatched binding expectation refused.
        let mismatched_binding = FunctionBinding {
            function: func_name,
            interface_hash: tampered_hash,
        };
        prop_assert!(matches!(
            check_activation(&mismatched_binding, &good_artifact),
            Err(ActivationRefusal::InterfaceMismatch { .. })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn world_doctor_clock_ceiling_profile_and_report_exit(
        now_ms in proptest::option::of(0_u64..=ABSURD_FUTURE_NOW_MS.saturating_add(10_000)),
        wasm_fuel in 0_u64..5_u64,
        wasm_mem in 0_u64..131_072_u64,
        native_mem in 0_u64..(32 * 1024 * 1024_u64),
        total_mem in 0_u64..5_u64,
        severities in prop::collection::vec(arb_severity(), 0..8),
    ) {
        // Clock bounds
        let clock_finding = check_clock(&DoctorInputs {
            now_ms,
            ..DoctorInputs::default()
        });
        let clock_ok = matches!(now_ms, Some(t) if t > 0 && t < ABSURD_FUTURE_NOW_MS);
        prop_assert_eq!(clock_finding.severity == Severity::Ok, clock_ok);
        prop_assert_eq!(clock_finding.fix.is_empty(), clock_ok);

        // Ceiling wildcard always fails
        let wildcard_finding = check_ceiling(&DoctorInputs {
            caps_ceiling: Some(vec!["*".to_owned()]),
            ..DoctorInputs::default()
        });
        prop_assert_eq!(wildcard_finding.severity, Severity::Fail);

        // Profile validation mirrors bound minimums
        let profile = WorldExecutionProfile {
            wasm_fuel: Some(wasm_fuel),
            wasm_memory_bytes: Some(wasm_mem),
            wasm_message_bytes: Some(1024),
            native_memory_bytes: Some(native_mem),
            native_cpu_seconds: Some(1),
            native_call_deadline_ms: Some(100),
            total_memory_bytes: Some(total_mem),
            ..WorldExecutionProfile::default()
        };
        let profile_finding = check_profile(&DoctorInputs {
            profile: Some(profile),
            ..DoctorInputs::default()
        });
        let expected_profile_ok = wasm_fuel > 0
            && wasm_mem >= 64 * 1024
            && native_mem >= 16 * 1024 * 1024
            && total_mem > 0;
        prop_assert_eq!(profile_finding.severity == Severity::Ok, expected_profile_ok);

        // DoctorReport exit semantics: Warn does not fail exit_result().
        let report = DoctorReport {
            findings: severities
                .iter()
                .enumerate()
                .map(|(i, &severity)| Finding {
                    check: format!("c{i}"),
                    severity,
                    detail: "detail".to_owned(),
                    fix: String::new(),
                })
                .collect(),
        };
        let fail_count = severities.iter().filter(|&&s| s == Severity::Fail).count();
        let all_ok = severities.iter().all(|&s| s == Severity::Ok);
        prop_assert_eq!(report.healthy(), all_ok);
        prop_assert_eq!(report.failure_count(), fail_count);
        prop_assert_eq!(report.has_failures(), fail_count > 0);
        prop_assert_eq!(report.exit_result().is_ok(), fail_count == 0);

        // Full run always returns all 6 checks in fixed order.
        let full = run(&DoctorInputs {
            roc_resolved: Some(Ok("/usr/bin/roc".to_owned())),
            now_ms: Some(1_795_000_000_000),
            ..DoctorInputs::default()
        });
        let check_ids: Vec<&str> = full.findings.iter().map(|f| f.check.as_str()).collect();
        prop_assert_eq!(
            check_ids,
            vec!["toolchain", "platform", "ceiling", "profile", "journal", "clock"]
        );
    }
}

#[cfg(feature = "sandbox-exec")]
mod world_dev_props {
    use super::*;
    use proptest::prelude::*;
    use id_worlds::world_dev::{
        Debouncer, DevSources, MAX_FUZZ_SEQUENCE, fuzz_case_inputs, parse_fuzz_decl,
    };

    proptest! {
        #[test]
        fn world_dev_debouncer_coalescing_and_max_wait(
            window_ms in 1_u64..1000_u64,
            max_wait_ms in 1_u64..5000_u64,
            start_ms in 0_u64..100_000_u64,
            deltas in prop::collection::vec(0_u64..200_u64, 1..15),
            probe_offset in 0_u64..6000_u64,
        ) {
            let mut debouncer = Debouncer::new(window_ms);
            prop_assert!(!debouncer.is_pending());
            prop_assert!(!debouncer.due(start_ms));
            prop_assert!(!debouncer.due_with_max_wait(start_ms, max_wait_ms));
            prop_assert_eq!(debouncer.total_coalesced(), 0);

            let mut now = start_ms;
            for (idx, delta) in deltas.iter().enumerate() {
                if idx > 0 {
                    now = now.saturating_add(*delta);
                }
                debouncer.note_event(now);
            }
            let last_ms = now;
            let count = deltas.len();

            prop_assert!(debouncer.is_pending());
            prop_assert_eq!(debouncer.total_coalesced(), count - 1);

            let probe_ms = last_ms.saturating_add(probe_offset);
            let expected_due = probe_ms.saturating_sub(last_ms) >= window_ms;
            let expected_max = expected_due || probe_ms.saturating_sub(start_ms) >= max_wait_ms;
            prop_assert_eq!(debouncer.due(probe_ms), expected_due);
            prop_assert_eq!(debouncer.due_with_max_wait(probe_ms, max_wait_ms), expected_max);

            let taken = debouncer.take();
            prop_assert_eq!(taken, count);
            prop_assert!(!debouncer.is_pending());
            prop_assert!(!debouncer.due(probe_ms));
            prop_assert_eq!(debouncer.total_coalesced(), count - 1);
        }

        #[test]
        fn world_dev_snapshot_id_and_fuzz_decl_determinism(
            content_a in "[a-z0-9 ]{1,60}",
            content_b in "[a-z0-9 ]{1,60}",
            inputs in prop::collection::vec("[a-z0-9_-]{1,16}", 1..8),
            seed in any::<u64>(),
            case_idx in 0_u32..500_u32,
            min_val in -1_000_i64..1_000_i64,
            span in 0_i64..1_000_i64,
        ) {
            prop_assume!(content_a != content_b);

            let s1 = DevSources {
                dir: PathBuf::from("app"),
                files: vec![
                    ("main.roc".to_owned(), content_a.clone()),
                    ("aux.roc".to_owned(), content_b.clone()),
                ],
            };
            let s1_again = s1.clone();
            let s_swapped = DevSources {
                dir: PathBuf::from("app"),
                files: vec![
                    ("aux.roc".to_owned(), content_b),
                    ("main.roc".to_owned(), content_a),
                ],
            };
            prop_assert_eq!(s1.snapshot_id(), s1_again.snapshot_id());
            prop_assert_eq!(s1.snapshot_id().len(), 64);
            prop_assert_ne!(s1.snapshot_id(), s_swapped.snapshot_id());

            let max_val = min_val.saturating_add(span);
            let valid_json = serde_json::json!({
                "version": 1,
                "inputs": inputs,
                "invariants": [
                    {"kind": "no_trap"},
                    {"kind": "numeric_bounds", "key": "count", "min": min_val, "max": max_val}
                ]
            })
            .to_string();
            let decl = parse_fuzz_decl(&valid_json)
                .map_err(|e| TestCaseError::fail(format!("parse_fuzz_decl failed: {e}")))?;

            let seq1 = fuzz_case_inputs(&decl, seed, case_idx);
            let seq2 = fuzz_case_inputs(&decl, seed, case_idx);
            prop_assert_eq!(&seq1, &seq2);
            prop_assert!(!seq1.is_empty());
            prop_assert!(seq1.len() <= MAX_FUZZ_SEQUENCE);
            for item in &seq1 {
                prop_assert!(decl.inputs.contains(item));
            }

            // Inverted numeric_bounds (min > max), including > 2^53 integers, must be rejected.
            let inverted_json = serde_json::json!({
                "version": 1,
                "inputs": ["step"],
                "invariants": [
                    {"kind": "numeric_bounds", "key": "big", "min": 9_007_199_254_740_993_i64, "max": 9_007_199_254_740_992_i64}
                ]
            })
            .to_string();
            prop_assert!(parse_fuzz_decl(&inverted_json).is_err());

            // Unsupported version rejected.
            let bad_ver = serde_json::json!({"version": 2, "inputs": ["step"]}).to_string();
            prop_assert!(parse_fuzz_decl(&bad_ver).is_err());
        }
    }
}
