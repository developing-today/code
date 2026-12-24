#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::ModuleProvenance;
use id_worlds::world_compile::{
    ADMIN_CACHE_AUTHOR, ActivationRefusal, COMPILE_TIMEOUT, CompileSpec, FUNCTION_INTERFACE_DOMAIN,
    FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape, MAX_COMPILE_FILE_BYTES,
    MAX_COMPILE_FILES, MAX_COMPILE_TOTAL_BYTES, MAX_FUNCTION_SHAPE_BYTES, check_activation,
    check_imports, is_platform_dir, validate_spec,
};

#[test]
fn compile_constants_and_platform_dir_check() {
    assert_eq!(MAX_COMPILE_FILES, 8);
    assert_eq!(MAX_COMPILE_FILE_BYTES, 128 * 1024);
    assert_eq!(MAX_COMPILE_TOTAL_BYTES, 256 * 1024);
    assert_eq!(COMPILE_TIMEOUT.as_secs(), 120);
    assert_eq!(ADMIN_CACHE_AUTHOR, "server-admin");
    assert_eq!(MAX_FUNCTION_SHAPE_BYTES, 256);
    assert_eq!(FUNCTION_INTERFACE_DOMAIN, b"id-function-interface-v1\0");

    let empty = tempfile::tempdir().unwrap();
    assert!(!is_platform_dir(empty.path()));
}

#[test]
fn validate_spec_and_check_imports_enforce_constraints() {
    let valid = CompileSpec {
        files: vec![(
            "main.roc".to_owned(),
            "app [main] { pf: platform \"../platform/main.roc\" }\n".to_owned(),
        )],
        seed: 7,
        native: false,
    };
    validate_spec(&valid).unwrap();

    let empty_spec = CompileSpec {
        files: Vec::new(),
        seed: 0,
        native: false,
    };
    assert!(validate_spec(&empty_spec).is_err());

    let too_many = CompileSpec {
        files: (0..=MAX_COMPILE_FILES)
            .map(|i| (format!("f{i}.roc"), "x = 1".to_owned()))
            .collect(),
        seed: 0,
        native: false,
    };
    assert!(validate_spec(&too_many).is_err());

    let importing = CompileSpec {
        files: vec![("main.roc".to_owned(), "import pf.Clock\n".to_owned())],
        seed: 1,
        native: false,
    };
    let modules = vec!["Clock".to_owned()];
    assert!(check_imports(&importing, &modules, &[]).is_err());
    check_imports(&importing, &modules, &["Clock".to_owned()]).unwrap();
}

#[test]
fn function_interface_hash_is_deterministic_and_check_activation_guards_binding() {
    let shape = FunctionShape {
        input: "Str".to_owned(),
        output: "Str".to_owned(),
        state_schema: "v1".to_owned(),
    };
    let iface_a = FunctionInterface::new(
        "echo".to_owned(),
        shape.clone(),
        vec!["Clock".to_owned(), "Rand".to_owned()],
    );
    let iface_b = FunctionInterface::new(
        "echo".to_owned(),
        shape,
        vec!["Rand".to_owned(), "Clock".to_owned()],
    );
    assert_eq!(iface_a.canonical_bytes(), iface_b.canonical_bytes());
    assert_eq!(iface_a.interface_hash(), iface_b.interface_hash());
    assert_eq!(iface_a.function(), "echo");
    assert_eq!(iface_a.granted().len(), 2);

    let binding = FunctionBinding::expecting(&iface_a);
    let artifact = FunctionArtifact {
        function: "echo".to_owned(),
        module: vec![0, 1, 2],
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        module_hash: "mod-hash".to_owned(),
        interface: iface_a.clone(),
        interface_hash: iface_a.interface_hash(),
    };
    check_activation(&binding, &artifact).unwrap();

    let mut wrong_fn = artifact.clone();
    wrong_fn.function = "other".to_owned();
    assert!(matches!(
        check_activation(&binding, &wrong_fn).unwrap_err(),
        ActivationRefusal::WrongFunction { .. }
    ));

    let mut tampered = artifact;
    tampered.interface_hash = "0".repeat(64);
    assert!(matches!(
        check_activation(&binding, &tampered).unwrap_err(),
        ActivationRefusal::InconsistentInterface { .. }
    ));
}
