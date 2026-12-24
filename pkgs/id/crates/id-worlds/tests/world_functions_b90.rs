#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::ModuleProvenance;
use id_worlds::world_compile::{
    FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
};
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome,
};

fn make_interface(schema: &str) -> FunctionInterface {
    FunctionInterface::new(
        "echo".to_owned(),
        FunctionShape {
            input: "Str".to_owned(),
            output: "Str".to_owned(),
            state_schema: schema.to_owned(),
        },
        Vec::new(),
    )
}

fn make_artifact(interface: FunctionInterface, module_hash: &str) -> FunctionArtifact {
    let interface_hash = interface.interface_hash();
    FunctionArtifact {
        function: interface.function().to_owned(),
        module: vec![1, 2, 3],
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        module_hash: module_hash.to_owned(),
        interface,
        interface_hash,
    }
}

#[test]
fn publish_requires_expectation_and_stages_pending_until_tick_boundary() {
    let mut reg = FunctionRegistry::new();
    let iface = make_interface("v1");
    let art = make_artifact(iface.clone(), "mod-1");

    let err = reg
        .publish("alice", "echo", &art, InstantiateOutcome::Ready)
        .unwrap_err();
    assert!(matches!(err, RejectionReason::NoExpectation { .. }));
    assert_eq!(reg.rejections("alice", "echo").len(), 1);

    let exp_ver = reg.set_expectation("alice", FunctionBinding::expecting(&iface));
    assert_eq!(exp_ver, 1);

    let accepted = reg
        .publish("alice", "echo", &art, InstantiateOutcome::Ready)
        .unwrap();
    assert_eq!(accepted.version, 1);
    assert_eq!(accepted.superseded, None);
    assert!(reg.resolve("alice", "echo").is_none());
    assert_eq!(reg.pending("alice", "echo").unwrap().version, 1);

    let outcome = reg.tick_boundary("alice", "echo", |_| RestoreOutcome::Restored);
    assert!(matches!(
        outcome,
        BoundaryOutcome::Activated {
            version: 1,
            previous: None
        }
    ));
    assert_eq!(reg.resolve("alice", "echo").unwrap().version, 1);
    assert!(reg.pending("alice", "echo").is_none());
}

#[test]
fn init_trap_is_rejected_without_touching_active_version() {
    let mut reg = FunctionRegistry::new();
    let iface = make_interface("v1");
    reg.set_expectation("alice", FunctionBinding::expecting(&iface));

    let art = make_artifact(iface, "mod-bad");
    let err = reg
        .publish(
            "alice",
            "echo",
            &art,
            InstantiateOutcome::Trapped {
                message: "trap".to_owned(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, RejectionReason::InitTrap { .. }));
    assert!(reg.published("alice", "echo").is_empty());
    assert!(reg.pending("alice", "echo").is_none());
}

#[test]
fn failed_restore_keeps_previous_active_version() {
    let mut reg = FunctionRegistry::new();
    let iface = make_interface("v1");
    reg.set_expectation("alice", FunctionBinding::expecting(&iface));

    let v1 = make_artifact(iface.clone(), "mod-1");
    reg.publish("alice", "echo", &v1, InstantiateOutcome::Ready)
        .unwrap();
    let _ = reg.tick_boundary("alice", "echo", |_| RestoreOutcome::Restored);

    let v2 = make_artifact(iface, "mod-2");
    reg.publish("alice", "echo", &v2, InstantiateOutcome::Ready)
        .unwrap();
    let outcome = reg.tick_boundary("alice", "echo", |_| RestoreOutcome::Failed {
        message: "incompatible state".to_owned(),
    });
    assert!(matches!(
        outcome,
        BoundaryOutcome::Rejected {
            version: 2,
            reason: RejectionReason::RestoreFailed { .. }
        }
    ));
    assert_eq!(reg.resolve("alice", "echo").unwrap().version, 1);
}
