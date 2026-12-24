#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{ModuleProvenance, SourceBuildProvenance};
use id_worlds::world_compile::{
    ActivationRefusal, CompileSpec, FunctionArtifact, FunctionBinding, FunctionInterface,
    FunctionShape, MAX_COMPILE_FILES, check_activation, validate_spec,
};

#[test]
fn validate_spec_enforces_non_empty_and_file_count_bounds() {
    let empty = CompileSpec {
        files: Vec::new(),
        seed: 0,
        native: false,
    };
    assert!(validate_spec(&empty).is_err());

    let valid = CompileSpec {
        files: vec![("main.roc".to_owned(), "app [main] {}".to_owned())],
        seed: 42,
        native: false,
    };
    assert!(validate_spec(&valid).is_ok());

    let too_many = CompileSpec {
        files: (0..=MAX_COMPILE_FILES)
            .map(|i| (format!("f{i}.roc"), "x = 1".to_owned()))
            .collect(),
        seed: 0,
        native: false,
    };
    assert!(validate_spec(&too_many).is_err());
}

#[test]
fn function_interface_hash_and_check_activation_refusals() {
    let iface = FunctionInterface::new(
        "score".to_owned(),
        FunctionShape {
            input: "u64".to_owned(),
            output: "u64".to_owned(),
            state_schema: "v1".to_owned(),
        },
        vec!["b".to_owned(), "a".to_owned()],
    );
    assert_eq!(iface.function(), "score");
    assert_eq!(iface.interface_hash().len(), 64);

    let binding = FunctionBinding::expecting(&iface);
    let artifact = FunctionArtifact {
        function: "score".to_owned(),
        module: b"wasm".to_vec(),
        diagnostics: String::new(),
        provenance: ModuleProvenance::SourceBuild(SourceBuildProvenance {
            schema_version: 1,
            compiler_blake3: "22".repeat(32),
            compiler_version: "roc-0.0".to_owned(),
            platform_blake3: "00".repeat(32),
            source_blake3: "11".repeat(32),
            target: "wasm32".to_owned(),
            arguments: Vec::new(),
        }),
        module_hash: blake3::hash(b"wasm").to_hex().to_string(),
        interface_hash: iface.interface_hash(),
        interface: iface,
    };
    assert!(check_activation(&binding, &artifact).is_ok());

    let mut wrong_fn = artifact.clone();
    wrong_fn.function = "other".to_owned();
    assert!(matches!(
        check_activation(&binding, &wrong_fn),
        Err(ActivationRefusal::WrongFunction { .. })
    ));

    let mut tampered = artifact;
    tampered.interface_hash = "ff".repeat(32);
    assert!(matches!(
        check_activation(&binding, &tampered),
        Err(ActivationRefusal::InconsistentInterface { .. })
    ));
}
