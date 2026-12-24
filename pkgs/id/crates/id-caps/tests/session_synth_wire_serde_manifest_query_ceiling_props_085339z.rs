#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `session_synth::wire_serde`, `session_synth::manifest`, and `query_ceiling`
//! (`id-caps` audit batch `20261223-085339z`, Refs #4403, Refs #25105).

use id_caps::query_ceiling::CeilingServeError;
use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy,
};
use id_caps::session_synth::wire_serde::{
    ApprovalDecisionWire, CapRequirementsToml, PlatformDeclarationWire,
};
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use proptest::prelude::*;

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![
        Just(StorageAccessMode::Ro),
        Just(StorageAccessMode::Rw),
    ]
}

fn arb_surface() -> impl Strategy<Value = BuiltinSurface> {
    (0..BuiltinSurface::ALL.len()).prop_map(|idx| BuiltinSurface::ALL[idx])
}

fn arb_ceiling_serve_error() -> impl Strategy<Value = CeilingServeError> {
    prop_oneof![
        Just(CeilingServeError::Expired),
        Just(CeilingServeError::DigestMismatch),
        Just(CeilingServeError::AboveCeiling),
        Just(CeilingServeError::IncomparableFrontier),
    ]
}

proptest! {
    #[test]
    fn storage_scope_and_access_mode_wire_roundtrips_and_narrowing(
        kind_a in arb_scope_kind(),
        kind_b in arb_scope_kind(),
        mode_a in arb_access_mode(),
        mode_b in arb_access_mode(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        user_pk in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(kind_a.wire_name()), Some(kind_a));
        prop_assert_eq!(StorageAccessMode::from_wire_name(mode_a.wire_name()), Some(mode_a));
        prop_assert!(StorageScopeKind::from_wire_name("invalid-scope").is_none());
        prop_assert!(StorageAccessMode::from_wire_name("invalid-mode").is_none());

        let pol_a = StorageScopePolicy::new(kind_a, mode_a, None, None);
        let pol_b = StorageScopePolicy::new(kind_b, mode_b, None, None);
        let narrowed = pol_a.narrow(&pol_b);
        prop_assert!(narrowed.scope <= pol_a.scope);
        prop_assert!(narrowed.scope <= pol_b.scope);
        prop_assert!(narrowed.mode <= pol_a.mode);
        prop_assert!(narrowed.mode <= pol_b.mode);
        prop_assert!(!pol_a.default_disclosure().is_empty());

        let d1 = pol_a.partition_digest(&world_id, &user_pk);
        let d2 = pol_a.partition_digest(&world_id, &user_pk);
        prop_assert_eq!(d1, d2);
    }

    #[test]
    fn wire_serde_platform_declaration_and_empty_requirements_roundtrip(
        surface in arb_surface(),
        epoch in 1u64..10_000u64,
        issued_at in 1u64..1_000_000u64,
    ) {
        let empty_req = CapRequirementsToml::empty_v1();
        let doc = empty_req
            .to_requirements_doc()
            .expect("empty v1 requirements must convert");
        let rt_req = CapRequirementsToml::from_requirements_doc(&doc);
        prop_assert_eq!(rt_req.to_requirements_doc().ok(), Some(doc));

        let decl = surface.declaration(default_surface_identity(surface), epoch, issued_at);
        let wire = PlatformDeclarationWire::from_declaration(&decl);
        let roundtripped = wire
            .to_declaration()
            .expect("wire platform declaration must roundtrip");
        prop_assert_eq!(roundtripped, decl);

        let wire_diff = id_caps::session_synth::wire_serde::AgreementDiffWire {
            baseline_hash: "0".repeat(64),
            candidate_hash: "0".repeat(64),
            cap_diffs: vec![],
            optional_diffs: vec![],
            doc_changes: vec![],
            disclosure_diff: None,
            compound_escalation_added: vec![],
            is_equivalent: true,
            has_narrowing: false,
            has_widening: false,
        };
        prop_assert!(ApprovalDecisionWire::AutoApproveEquivalent { diff: wire_diff.clone() }.is_auto_approved(), "equivalent decision must auto-approve");
        prop_assert!(!ApprovalDecisionWire::RequireExplicitConsent { triggers: vec![], diff: wire_diff }.is_auto_approved(), "consent decision must not auto-approve");
    }

    #[test]
    fn query_ceiling_serve_error_classes_stable_and_non_empty(
        err in arb_ceiling_serve_error(),
    ) {
        let class = err.class();
        prop_assert!(class.starts_with("cap_"));
        prop_assert!(!err.to_string().is_empty());
    }
}
