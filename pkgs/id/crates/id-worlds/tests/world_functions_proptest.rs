#![allow(missing_docs)]

use id_worlds::world::ModuleProvenance;
use id_worlds::world_cache::artifact_hash;
use id_worlds::world_compile::{
    FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
};
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}".prop_map(|s| s)
}

fn make_interface(func: &str, schema: &str) -> FunctionInterface {
    FunctionInterface::new(
        func.to_owned(),
        FunctionShape {
            input: "Str".to_owned(),
            output: "Str".to_owned(),
            state_schema: schema.to_owned(),
        },
        Vec::new(),
    )
}

fn make_artifact(interface: &FunctionInterface, module: &[u8]) -> FunctionArtifact {
    FunctionArtifact {
        function: interface.function().to_owned(),
        module: module.to_vec(),
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        module_hash: artifact_hash(module),
        interface: interface.clone(),
        interface_hash: interface.interface_hash(),
    }
}

proptest! {
    #[test]
    fn publish_without_expectation_fails_closed_and_consumes_no_version(
        user in ident_strategy(),
        func in ident_strategy(),
        module in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut reg = FunctionRegistry::new();
        let iface = make_interface(&func, "v1");
        let artifact = make_artifact(&iface, &module);

        let res = reg.publish(&user, &func, &artifact, InstantiateOutcome::Ready);
        prop_assert!(matches!(res, Err(RejectionReason::NoExpectation { .. })), "expected NoExpectation");
        prop_assert!(reg.published(&user, &func).is_empty());
        prop_assert!(reg.resolve(&user, &func).is_none());
        prop_assert!(reg.pending(&user, &func).is_none());
        prop_assert_eq!(reg.rejections(&user, &func).len(), 1);
        prop_assert_eq!(reg.rejections(&user, &func)[0].version, None);
    }

    #[test]
    fn publish_then_tick_boundary_activates_and_resolve_never_exposes_pending(
        user in ident_strategy(),
        func in ident_strategy(),
        module in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let mut reg = FunctionRegistry::new();
        let iface = make_interface(&func, "v1");
        let exp_v = reg.set_expectation(&user, FunctionBinding::expecting(&iface));
        prop_assert_eq!(exp_v, 1);

        let artifact = make_artifact(&iface, &module);
        let pub_res = reg.publish(&user, &func, &artifact, InstantiateOutcome::Ready);
        prop_assert!(pub_res.is_ok());
        if let Ok(accepted) = pub_res {
            prop_assert_eq!(accepted.version, 1);
            prop_assert_eq!(accepted.superseded, None);
        }

        // Pending candidate is never returned by resolve before tick boundary.
        prop_assert!(reg.resolve(&user, &func).is_none());
        prop_assert_eq!(reg.pending(&user, &func).map(|v| v.version), Some(1));

        let outcome = reg.tick_boundary(&user, &func, |_| RestoreOutcome::Restored);
        prop_assert_eq!(
            outcome,
            BoundaryOutcome::Activated {
                version: 1,
                previous: None,
            }
        );
        prop_assert!(reg.pending(&user, &func).is_none());
        prop_assert_eq!(reg.resolve(&user, &func).map(|v| v.version), Some(1));
        prop_assert_eq!(
            reg.tick_boundary(&user, &func, |_| RestoreOutcome::Restored),
            BoundaryOutcome::NothingPending
        );
    }

    #[test]
    fn superseding_pending_and_failed_restore_preserve_invariants(
        user in ident_strategy(),
        func in ident_strategy(),
        m1 in prop::collection::vec(any::<u8>(), 1..16),
        m2 in prop::collection::vec(any::<u8>(), 1..16),
        m3 in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let mut reg = FunctionRegistry::new();
        let iface = make_interface(&func, "v1");
        let _ = reg.set_expectation(&user, FunctionBinding::expecting(&iface));

        let a1 = make_artifact(&iface, &m1);
        let a2 = make_artifact(&iface, &m2);
        let a3 = make_artifact(&iface, &m3);

        prop_assert!(reg.publish(&user, &func, &a1, InstantiateOutcome::Ready).is_ok());
        let p2 = reg.publish(&user, &func, &a2, InstantiateOutcome::Ready);
        prop_assert!(p2.is_ok());
        if let Ok(acc) = p2 {
            prop_assert_eq!(acc.version, 2);
            prop_assert_eq!(acc.superseded, Some(1));
        }

        // First activation promotes version 2.
        prop_assert_eq!(
            reg.tick_boundary(&user, &func, |_| RestoreOutcome::Restored),
            BoundaryOutcome::Activated {
                version: 2,
                previous: None,
            }
        );

        // Publishing v3 and failing restore keeps v2 active.
        prop_assert!(reg.publish(&user, &func, &a3, InstantiateOutcome::Ready).is_ok());
        let swap_outcome = reg.tick_boundary(&user, &func, |_| RestoreOutcome::Failed {
            message: "corrupt blob".to_owned(),
        });
        prop_assert!(
            matches!(
                swap_outcome,
                BoundaryOutcome::Rejected {
                    version: 3,
                    reason: RejectionReason::RestoreFailed { .. },
                }
            ),
            "expected Rejected v3 RestoreFailed"
        );
        prop_assert_eq!(reg.resolve(&user, &func).map(|v| v.version), Some(2));
        prop_assert!(reg.pending(&user, &func).is_none());
    }

    #[test]
    fn changing_expectation_drops_stale_pending_candidate(
        user in ident_strategy(),
        func in ident_strategy(),
        module in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let mut reg = FunctionRegistry::new();
        let iface_v1 = make_interface(&func, "schema-v1");
        let iface_v2 = make_interface(&func, "schema-v2");

        prop_assert_eq!(
            reg.set_expectation(&user, FunctionBinding::expecting(&iface_v1)),
            1
        );
        let artifact = make_artifact(&iface_v1, &module);
        prop_assert!(reg.publish(&user, &func, &artifact, InstantiateOutcome::Ready).is_ok());
        prop_assert_eq!(reg.pending(&user, &func).map(|v| v.version), Some(1));

        // Advancing to an incompatible expectation drops the pending candidate.
        prop_assert_eq!(
            reg.set_expectation(&user, FunctionBinding::expecting(&iface_v2)),
            2
        );
        prop_assert!(reg.pending(&user, &func).is_none());
        prop_assert_eq!(reg.expectations(&user, &func).len(), 2);
        prop_assert!(
            reg.rejections(&user, &func).iter().any(|r| matches!(
                r.reason,
                RejectionReason::StaleExpectation { expectation: 2, .. }
            )),
            "expected a StaleExpectation rejection with expectation 2"
        );
    }

    #[test]
    fn registry_json_roundtrip_preserves_state(
        user in ident_strategy(),
        func in ident_strategy(),
        module in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        let mut reg = FunctionRegistry::new();
        let iface = make_interface(&func, "v1");
        let _ = reg.set_expectation(&user, FunctionBinding::expecting(&iface));
        let artifact = make_artifact(&iface, &module);
        let _ = reg.publish(&user, &func, &artifact, InstantiateOutcome::Ready);
        let _ = reg.tick_boundary(&user, &func, |_| RestoreOutcome::Restored);

        let encoded = serde_json::to_string(&reg);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<FunctionRegistry, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(reg));
        }
    }
}
