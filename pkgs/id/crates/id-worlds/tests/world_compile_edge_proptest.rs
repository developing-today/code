//! Property-based edge-case tests for `id_worlds::world_compile`.
//!
//! Covers `validate_spec` bounds and filename safety, `check_imports` grant
//! enforcement across whitespace/exposing forms, `FunctionInterface`
//! canonicalization and hash sensitivity, `check_activation` refusal modes,
//! and `is_platform_dir` layout detection.

use id_worlds::world::ModuleProvenance;
use id_worlds::world_cache::artifact_hash;
use id_worlds::world_compile::{
    ActivationRefusal, CompileSpec, FUNCTION_INTERFACE_DOMAIN, FunctionArtifact, FunctionBinding,
    FunctionInterface, FunctionShape, MAX_COMPILE_FILE_BYTES, MAX_COMPILE_FILES, check_activation,
    check_imports, is_platform_dir, validate_spec,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn safe_filename_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9_-]{0,16}\\.roc"
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[A-Z][a-zA-Z0-9]{1,12}"
}

fn shape_part_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

fn make_candidate(interface: FunctionInterface) -> FunctionArtifact {
    let module = b"\0asm".to_vec();
    FunctionArtifact {
        function: interface.function().to_owned(),
        module_hash: artifact_hash(&module),
        module,
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        interface_hash: interface.interface_hash(),
        interface,
    }
}

proptest! {
    #[test]
    fn validate_spec_accepts_valid_multi_file_and_rejects_boundary_violations(
        extra_names in prop::collection::btree_set(safe_filename_strategy(), 0..5),
        seed in any::<u64>(),
        native in any::<bool>(),
        body in "[a-zA-Z0-9 \n_-]{0,64}",
    ) {
        let mut files = vec![("main.roc".to_owned(), body.clone())];
        for name in extra_names {
            if name != "main.roc" && files.len() < MAX_COMPILE_FILES {
                files.push((name, body.clone()));
            }
        }
        let valid = CompileSpec {
            files: files.clone(),
            seed,
            native,
        };
        prop_assert!(validate_spec(&valid).is_ok());

        let empty = CompileSpec {
            files: Vec::new(),
            seed,
            native,
        };
        prop_assert!(validate_spec(&empty).is_err());

        let wrong_first = CompileSpec {
            files: vec![("other.roc".to_owned(), body.clone())],
            seed,
            native,
        };
        prop_assert!(validate_spec(&wrong_first).is_err());

        let dup = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), body.clone()),
                ("main.roc".to_owned(), body.clone()),
            ],
            seed,
            native,
        };
        prop_assert!(validate_spec(&dup).is_err());

        let hidden = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), body.clone()),
                (".secret.roc".to_owned(), body.clone()),
            ],
            seed,
            native,
        };
        prop_assert!(validate_spec(&hidden).is_err());

        let slash = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), body.clone()),
                ("sub/mod.roc".to_owned(), body),
            ],
            seed,
            native,
        };
        prop_assert!(validate_spec(&slash).is_err());

        let too_many_files: Vec<(String, String)> = std::iter::once(("main.roc".to_owned(), String::new()))
            .chain((0..MAX_COMPILE_FILES).map(|i| (format!("m{i}.roc"), String::new())))
            .collect();
        let over_count = CompileSpec {
            files: too_many_files,
            seed,
            native,
        };
        prop_assert!(validate_spec(&over_count).is_err());

        let over_file = CompileSpec {
            files: vec![("main.roc".to_owned(), "a".repeat(MAX_COMPILE_FILE_BYTES + 1))],
            seed,
            native,
        };
        prop_assert!(validate_spec(&over_file).is_err());
    }

    #[test]
    fn check_imports_enforces_grants_and_wildcard_across_whitespace_forms(
        mod_a in ident_strategy(),
        mod_b in ident_strategy(),
        ws in prop_oneof![Just(" "), Just("   "), Just("\t"), Just(" \t ")],
        suffix in prop_oneof![Just(""), Just(" exposing [foo]"), Just(".Sub[bar]"), Just("{baz}")],
    ) {
        prop_assume!(mod_a != mod_b);
        let src = format!("app [main]\n  import{ws}pf.{mod_a}{suffix}\n");
        let spec = CompileSpec {
            files: vec![("main.roc".to_owned(), src)],
            seed: 0,
            native: false,
        };
        let modules = vec![mod_a.clone(), mod_b.clone()];

        prop_assert!(check_imports(&spec, &modules, &[]).is_err());
        prop_assert!(check_imports(&spec, &modules, std::slice::from_ref(&mod_b)).is_err());
        prop_assert!(check_imports(&spec, &modules, std::slice::from_ref(&mod_a)).is_ok());
        prop_assert!(check_imports(&spec, &modules, &["*".to_owned()]).is_ok());

        let unrelated_modules = vec![mod_b];
        prop_assert!(check_imports(&spec, &unrelated_modules, &[]).is_ok());
    }

    #[test]
    fn function_interface_canonical_bytes_invariant_to_grant_order_and_duplicates(
        func in shape_part_strategy(),
        input in shape_part_strategy(),
        output in shape_part_strategy(),
        state_schema in shape_part_strategy(),
        grants in prop::collection::vec(ident_strategy(), 0..8),
    ) {
        let shape = FunctionShape {
            input: input.clone(),
            output: output.clone(),
            state_schema: state_schema.clone(),
        };
        let mut reversed_and_duped = grants.clone();
        reversed_and_duped.reverse();
        reversed_and_duped.extend(grants.iter().cloned());

        let iface_a = FunctionInterface::new(func.clone(), shape.clone(), grants);
        let iface_b = FunctionInterface::new(func.clone(), shape, reversed_and_duped);

        prop_assert_eq!(&iface_a, &iface_b);
        prop_assert_eq!(iface_a.canonical_bytes(), iface_b.canonical_bytes());
        prop_assert_eq!(iface_a.interface_hash(), iface_b.interface_hash());
        prop_assert!(iface_a.canonical_bytes().starts_with(FUNCTION_INTERFACE_DOMAIN));

        let mutated = FunctionInterface::new(
            func,
            FunctionShape {
                input: format!("{input}-v2"),
                output,
                state_schema,
            },
            iface_a.granted().to_vec(),
        );
        prop_assert_ne!(iface_a.interface_hash(), mutated.interface_hash());
    }

    #[test]
    fn check_activation_distinguishes_ok_wrong_function_inconsistent_and_mismatch(
        func_a in shape_part_strategy(),
        func_b in shape_part_strategy(),
        input in shape_part_strategy(),
        output in shape_part_strategy(),
        state_schema in shape_part_strategy(),
        grants in prop::collection::vec(ident_strategy(), 0..4),
    ) {
        prop_assume!(func_a != func_b);
        let shape = FunctionShape {
            input: input.clone(),
            output: output.clone(),
            state_schema: state_schema.clone(),
        };
        let iface = FunctionInterface::new(func_a.clone(), shape, grants.clone());
        let binding = FunctionBinding::expecting(&iface);
        let valid = make_candidate(iface);
        prop_assert_eq!(check_activation(&binding, &valid), Ok(()));

        let mut wrong_fn = valid.clone();
        wrong_fn.function = func_b.clone();
        prop_assert_eq!(
            check_activation(&binding, &wrong_fn),
            Err(ActivationRefusal::WrongFunction {
                expected: func_a.clone(),
                candidate: func_b,
            })
        );

        let mut inconsistent = valid.clone();
        inconsistent.interface_hash = "00".repeat(32);
        let inconsistent_refused = matches!(
            check_activation(&binding, &inconsistent),
            Err(ActivationRefusal::InconsistentInterface { .. })
        );
        prop_assert!(inconsistent_refused);

        let other_iface = FunctionInterface::new(
            func_a,
            FunctionShape {
                input,
                output: format!("{output}-changed"),
                state_schema,
            },
            grants,
        );
        let mismatched = make_candidate(other_iface);
        let mismatch_refused = matches!(
            check_activation(&binding, &mismatched),
            Err(ActivationRefusal::InterfaceMismatch { .. })
        );
        prop_assert!(mismatch_refused);
    }

    #[test]
    fn is_platform_dir_requires_both_platform_roc_and_host_wasm(
        has_platform in any::<bool>(),
        has_host_wasm in any::<bool>(),
    ) {
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(err) => {
                prop_assert!(false, "tempdir failed: {err}");
                return Ok(());
            }
        };
        if has_platform && let Err(err) = std::fs::write(dir.path().join("platform.roc"), b"platform") {
            prop_assert!(false, "write platform.roc failed: {err}");
            return Ok(());
        }
        if has_host_wasm {
            let wasm_dir = dir.path().join("targets/wasm32");
            if let Err(err) = std::fs::create_dir_all(&wasm_dir) {
                prop_assert!(false, "create_dir_all failed: {err}");
                return Ok(());
            }
            if let Err(err) = std::fs::write(wasm_dir.join("host.wasm"), b"\0asm") {
                prop_assert!(false, "write host.wasm failed: {err}");
                return Ok(());
            }
        }
        prop_assert_eq!(is_platform_dir(dir.path()), has_platform && has_host_wasm);
    }
}
