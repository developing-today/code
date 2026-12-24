//! Phase 12 Part 1 cross-module property-based tests for `namespace_registry`,
//! `namespace_stack`, `namespace_binding_resolution`, and `resolution_chain`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::resolve_quorum_bindings;
use id_store::namespace_registry::{
    MAX_CONTEXT_LEN, MutationContext, MutationKind, RegistryStateError,
};
use id_store::namespace_stack::{PinPolicy, PinnedBuildManifest, StackSource, StackTier};
use id_store::resolution_chain::{QuorumPolicy, resolve_priority, resolve_quorum};
use proptest::prelude::*;

proptest! {
    #[test]
    fn namespace_registry_mutation_kind_and_context_validation(
        principal in "[a-zA-Z0-9._-]{1,32}",
        tenant in "[a-zA-Z0-9._-]{1,32}",
        scope in "[a-zA-Z0-9._:/-]{1,32}",
        bad_token in "[0-9]{1,8}",
    ) {
        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let tok = kind.token();
            prop_assert_eq!(MutationKind::from_token(tok), Ok(kind));
            prop_assert_eq!(kind.to_string(), tok);
        }
        { let __pa = matches!(
            MutationKind::from_token(&bad_token),
            Err(RegistryStateError::Invalid { field: "mutation", .. })
        ); prop_assert!(__pa); };

        let ctx = MutationContext::new(principal.clone(), tenant.clone(), scope.clone()).unwrap();
        prop_assert_eq!(ctx.principal(), principal.as_str());
        prop_assert_eq!(ctx.tenant_scope(), tenant.as_str());
        prop_assert_eq!(ctx.authorization_scope(), scope.as_str());

        // Whitespace, empty, or over-length context fields are rejected.
        { let __pa = matches!(
            MutationContext::new("", tenant.clone(), scope.clone()),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ); prop_assert!(__pa); };
        { let __pa = matches!(
            MutationContext::new(format!("{principal} bad"), tenant.clone(), scope.clone()),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ); prop_assert!(__pa); };
        let overlong = "x".repeat(MAX_CONTEXT_LEN + 1);
        { let __pa = matches!(
            MutationContext::new(overlong, tenant, scope),
            Err(RegistryStateError::InvalidContext { field: "principal", .. })
        ); prop_assert!(__pa); };
    }

    #[test]
    fn namespace_stack_tiers_and_empty_manifest_invariants(graph_bytes in any::<[u8; 32]>()) {
        prop_assert!(StackTier::LocalOverride < StackTier::ServerOverride);
        prop_assert!(StackTier::ServerOverride < StackTier::OfficialChannel);
        prop_assert_eq!(StackTier::LocalOverride.as_str(), "local-override");
        prop_assert_eq!(StackTier::ServerOverride.as_str(), "server-override");
        prop_assert_eq!(StackTier::OfficialChannel.as_str(), "official-channel");
        prop_assert_eq!(StackSource::PinnedBuild.as_str(), "pinned-build");
        prop_assert_eq!(
            StackSource::Tier(StackTier::LocalOverride).as_str(),
            "local-override"
        );
        prop_assert_eq!(PinPolicy::default(), PinPolicy::StrictPin);

        let ns_id = LogicalGraphId::from_bytes(graph_bytes);
        let manifest = PinnedBuildManifest::new(ns_id);
        prop_assert_eq!(manifest.namespace_id(), &ns_id);
        prop_assert!(manifest.is_empty());
        prop_assert_eq!(manifest.len(), 0);
    }

    #[test]
    fn resolution_chain_and_binding_quorum_policy_bounds(
        seg in "[a-z][a-z0-9-]{1,12}",
        required in 1usize..=8,
        graph_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        { let __pa = matches!(
            QuorumPolicy::new(0),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };
        let policy = QuorumPolicy::new(required).unwrap();
        prop_assert_eq!(policy.required(), required);

        let query = NamePath::new(vec![seg], ComparisonProfile::Exact).unwrap();
        // Empty upstream slice returns None under priority and Invalid under quorum (required >= 1 > 0).
        prop_assert_eq!(resolve_priority(&query, &[]).unwrap(), None);
        { let __pa = matches!(
            resolve_quorum(&query, &[], policy),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };

        let ns_id = LogicalGraphId::from_bytes(graph_bytes);
        { let __pa = matches!(
            resolve_quorum_bindings(&ns_id, &query, now, &[], policy),
            Err(NameCandidateError::Invalid(_))
        ); prop_assert!(__pa); };
    }
}
