#![allow(missing_docs)]

use id_worlds::world_compile::{
    CompileSpec, FUNCTION_INTERFACE_DOMAIN, FunctionBinding, FunctionInterface, FunctionShape,
    MAX_COMPILE_FILES, MAX_COMPILE_FILE_BYTES, MAX_COMPILE_TOTAL_BYTES, check_imports,
    validate_spec,
};
use proptest::prelude::*;

fn safe_ident_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z][A-Za-z0-9_-]{0,15}".prop_map(|s| s)
}

fn safe_filename_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9._-]{0,20}\\.roc".prop_map(|s| s)
}

proptest! {
    #[test]
    fn validate_spec_accepts_valid_multi_file_specs_within_bounds(
        extra_names in prop::collection::btree_set(safe_filename_strategy(), 0..(MAX_COMPILE_FILES - 1)),
        body in "[A-Za-z0-9 \n_=-]{0,128}",
        seed in any::<u64>(),
        native in any::<bool>(),
    ) {
        let mut files = Vec::with_capacity(extra_names.len() + 1);
        files.push(("main.roc".to_owned(), body.clone()));
        for name in extra_names {
            if name != "main.roc" {
                files.push((name, body.clone()));
            }
        }
        let spec = CompileSpec { files, seed, native };
        prop_assert!(validate_spec(&spec).is_ok());
    }

    #[test]
    fn validate_spec_rejects_missing_or_misplaced_main_roc(
        first_name in "[A-Za-z][A-Za-z0-9_-]{0,12}\\.roc",
        seed in any::<u64>(),
    ) {
        prop_assume!(first_name != "main.roc");
        let empty = CompileSpec {
            files: Vec::new(),
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&empty).is_err());

        let misplaced = CompileSpec {
            files: vec![
                (first_name, "app [main] {}".to_owned()),
                ("main.roc".to_owned(), "app [main] {}".to_owned()),
            ],
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&misplaced).is_err());
    }

    #[test]
    fn validate_spec_rejects_duplicate_and_unsafe_filenames(
        dup_name in safe_filename_strategy(),
        bad_prefix in prop_oneof![Just("."), Just("/"), Just("../")],
        tail in "[a-z]{1,8}\\.roc",
    ) {
        prop_assume!(dup_name != "main.roc");
        let dup_spec = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), String::new()),
                (dup_name.clone(), String::new()),
                (dup_name, String::new()),
            ],
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&dup_spec).is_err());

        let unsafe_name = format!("{bad_prefix}{tail}");
        let unsafe_spec = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), String::new()),
                (unsafe_name, String::new()),
            ],
            seed: 0,
            native: false,
        };
        prop_assert!(validate_spec(&unsafe_spec).is_err());
    }

    #[test]
    fn validate_spec_enforces_file_count_and_byte_limits(
        extra_over_limit in 1usize..=4usize,
    ) {
        let mut too_many = Vec::with_capacity(MAX_COMPILE_FILES + extra_over_limit);
        too_many.push(("main.roc".to_owned(), String::new()));
        for i in 1..(MAX_COMPILE_FILES + extra_over_limit) {
            too_many.push((format!("m{i}.roc"), String::new()));
        }
        let spec_count = CompileSpec {
            files: too_many,
            seed: 1,
            native: false,
        };
        prop_assert!(validate_spec(&spec_count).is_err());

        let spec_single = CompileSpec {
            files: vec![("main.roc".to_owned(), "a".repeat(MAX_COMPILE_FILE_BYTES + 1))],
            seed: 1,
            native: false,
        };
        prop_assert!(validate_spec(&spec_single).is_err());

        let chunk = "b".repeat(MAX_COMPILE_FILE_BYTES);
        let spec_total = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), chunk.clone()),
                ("a.roc".to_owned(), chunk),
                ("b.roc".to_owned(), "c".repeat(MAX_COMPILE_TOTAL_BYTES - 2 * MAX_COMPILE_FILE_BYTES + 1)),
            ],
            seed: 1,
            native: false,
        };
        prop_assert!(validate_spec(&spec_total).is_err());
    }

    #[test]
    fn check_imports_enforces_module_grants_and_wildcard(
        mod_name in "[A-Z][a-z]{2,10}",
        other_mod in "[A-Z][a-z]{2,10}",
        ws in prop_oneof![Just(" "), Just("\t"), Just("  \t ")],
        suffix in prop_oneof![Just(""), Just("[foo]"), Just("{bar}")],
    ) {
        prop_assume!(mod_name != other_mod);
        let source = format!("import{ws}pf.{mod_name}{suffix}\nmain = 1\n");
        let spec = CompileSpec {
            files: vec![("main.roc".to_owned(), source)],
            seed: 42,
            native: false,
        };
        let modules = vec![mod_name.clone(), other_mod.clone()];

        prop_assert!(check_imports(&spec, &modules, &[]).is_err());
        prop_assert!(check_imports(&spec, &modules, std::slice::from_ref(&other_mod)).is_err());
        prop_assert!(check_imports(&spec, &modules, std::slice::from_ref(&mod_name)).is_ok());
        prop_assert!(check_imports(&spec, &modules, &["*".to_owned()]).is_ok());
    }

    #[test]
    fn function_interface_hash_is_order_and_duplicate_invariant(
        func_name in safe_ident_strategy(),
        input in "[A-Za-z0-9_ :]{0,32}",
        output in "[A-Za-z0-9_ :]{0,32}",
        state_schema in "[A-Za-z0-9_.-]{0,32}",
        grants in prop::collection::vec(safe_ident_strategy(), 0..8),
    ) {
        let shape = FunctionShape {
            input,
            output,
            state_schema,
        };
        let mut rev_with_dups = grants.clone();
        rev_with_dups.reverse();
        rev_with_dups.extend(grants.iter().cloned());

        let a = FunctionInterface::new(func_name.clone(), shape.clone(), grants);
        let b = FunctionInterface::new(func_name, shape, rev_with_dups);

        prop_assert_eq!(a.granted(), b.granted());
        prop_assert_eq!(a.canonical_bytes(), b.canonical_bytes());
        prop_assert!(a.canonical_bytes().starts_with(FUNCTION_INTERFACE_DOMAIN));
        prop_assert_eq!(a.interface_hash(), b.interface_hash());
        prop_assert_eq!(a.interface_hash().len(), 64);

        let binding = FunctionBinding::expecting(&a);
        prop_assert_eq!(binding.function.as_str(), a.function());
        prop_assert_eq!(binding.interface_hash, a.interface_hash());
    }

    #[test]
    fn function_interface_hash_distinguishes_changed_grants_or_shape(
        func_name in safe_ident_strategy(),
        input in "[A-Za-z0-9]{1,12}",
        output in "[A-Za-z0-9]{1,12}",
        state_schema in "[A-Za-z0-9]{1,12}",
        extra_grant in "[a-z]{3,10}",
    ) {
        let base_shape = FunctionShape {
            input: input.clone(),
            output: output.clone(),
            state_schema: state_schema.clone(),
        };
        let alt_shape = FunctionShape {
            input: format!("{input}_v2"),
            output,
            state_schema,
        };
        let base = FunctionInterface::new(func_name.clone(), base_shape.clone(), Vec::new());
        let with_grant = FunctionInterface::new(func_name.clone(), base_shape, vec![extra_grant]);
        let with_alt_shape = FunctionInterface::new(func_name, alt_shape, Vec::new());

        prop_assert_ne!(base.interface_hash(), with_grant.interface_hash());
        prop_assert_ne!(base.interface_hash(), with_alt_shape.interface_hash());
    }
}
