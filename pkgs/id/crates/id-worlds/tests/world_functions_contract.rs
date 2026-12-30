#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{ModuleProvenance, SourceBuildProvenance};
use id_worlds::world_compile::{
    FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
};
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome,
};

fn sample_artifact(function: &str, bytes: &[u8]) -> (FunctionBinding, FunctionArtifact) {
    let iface = FunctionInterface::new(
        function.to_owned(),
        FunctionShape {
            input: "bytes".to_owned(),
            output: "bytes".to_owned(),
            state_schema: "v1".to_owned(),
        },
        Vec::new(),
    );
    let binding = FunctionBinding::expecting(&iface);
    let module_hash = blake3::hash(bytes).to_hex().to_string();
    let artifact = FunctionArtifact {
        function: function.to_owned(),
        module: bytes.to_vec(),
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
        module_hash,
        interface_hash: iface.interface_hash(),
        interface: iface,
    };
    (binding, artifact)
}

#[test]
fn function_registry_requires_expectation_and_activates_on_tick_boundary() {
    let mut reg = FunctionRegistry::new();
    let (binding, artifact) = sample_artifact("tick_fn", b"wasm-v1");

    let no_exp = reg
        .publish("alice", "tick_fn", &artifact, InstantiateOutcome::Ready)
        .unwrap_err();
    assert!(matches!(no_exp, RejectionReason::NoExpectation { .. }));
    assert_eq!(reg.rejections("alice", "tick_fn").len(), 1);

    let exp_ver = reg.set_expectation("alice", binding);
    assert_eq!(exp_ver, 1);
    assert_eq!(reg.expectations("alice", "tick_fn").len(), 1);

    let accepted = reg
        .publish("alice", "tick_fn", &artifact, InstantiateOutcome::Ready)
        .unwrap();
    assert_eq!(accepted.version, 1);
    assert_eq!(accepted.superseded, None);
    assert!(reg.pending("alice", "tick_fn").is_some());
    assert!(reg.resolve("alice", "tick_fn").is_none());

    let boundary = reg.tick_boundary("alice", "tick_fn", |_swap| RestoreOutcome::Restored);
    assert_eq!(
        boundary,
        BoundaryOutcome::Activated {
            version: 1,
            previous: None
        }
    );
    assert_eq!(reg.resolve("alice", "tick_fn").unwrap().version, 1);
    assert_eq!(
        reg.tick_boundary("alice", "tick_fn", |_swap| RestoreOutcome::Restored),
        BoundaryOutcome::NothingPending
    );
}
