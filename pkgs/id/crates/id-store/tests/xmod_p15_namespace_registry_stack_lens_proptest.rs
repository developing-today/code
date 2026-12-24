//! Phase 15 Part 2 cross-module property-based tests for `namespace_registry`,
//! `namespace_stack`, `namespace_binding_resolution`, and `name_lens` (`Refs #4405`).
//!
//! Validates:
//! - [`MutationKind`] token round-trips and [`MutationContext`] visible-ASCII + `MAX_CONTEXT_LEN` bounds.
//! - [`LeaseRecord`] liveness and overflow-safe `remaining_ttl_ms` computation.
//! - [`PinnedBuildManifest`] idempotent inserts, conflicting-pin rejection, and [`StackSource`] tokens.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_core::graph::namespace_binding::LogicalObjectId;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::name_lens::LENS_VERSION;
use id_store::namespace_registry::{LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind};
use id_store::namespace_stack::{
    NamespaceStackError, PinnedBuildEntry, PinnedBuildManifest, StackSource, StackTier,
};
use proptest::prelude::*;

fn visible_ascii(min: usize, max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn path_segment() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `MutationKind` tokens must round-trip losslessly, and `MutationContext` must
    /// enforce non-empty visible ASCII and `MAX_CONTEXT_LEN` bounds.
    #[test]
    fn mutation_kind_and_context_bounds(
        principal in visible_ascii(1, 48),
        tenant in visible_ascii(1, 48),
        scope in visible_ascii(1, 48),
        extra in 1usize..=16usize,
        unknown_tok in "[a-z]{8,16}",
    ) {
        prop_assert!(LENS_VERSION >= 1);
        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let tok = kind.token();
            prop_assert_eq!(MutationKind::from_token(tok).unwrap(), kind);
            prop_assert_eq!(kind.to_string(), tok);
        }
        prop_assert!(MutationKind::from_token(&unknown_tok).is_err());

        let ctx = MutationContext::new(principal.clone(), tenant.clone(), scope.clone()).unwrap();
        prop_assert_eq!(ctx.principal(), principal);
        prop_assert_eq!(ctx.tenant_scope(), tenant);
        prop_assert_eq!(ctx.authorization_scope(), scope);

        prop_assert!(MutationContext::new("", "tenant", "scope").is_err());
        prop_assert!(MutationContext::new("has space", "tenant", "scope").is_err());
        let too_long = "x".repeat(MAX_CONTEXT_LEN + extra);
        prop_assert!(MutationContext::new(too_long, "tenant", "scope").is_err());
    }

    /// `LeaseRecord` liveness and `remaining_ttl_ms` must be overflow-safe across
    /// the full `u64` domain.
    #[test]
    fn lease_record_liveness_and_ttl_overflow_safety(
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let lease = LeaseRecord { expires_at };
        prop_assert_eq!(lease.is_live(now), now < expires_at);
        let diff = expires_at.saturating_sub(now);
        prop_assert_eq!(lease.remaining_ttl_ms(now), diff.checked_mul(1_000));
        if !lease.is_live(now) {
            prop_assert_eq!(lease.remaining_ttl_ms(now), Some(0));
        }
    }

    /// `PinnedBuildManifest` must accept idempotent inserts and reject conflicting
    /// targets on the same `NamePath`.
    #[test]
    fn pinned_build_manifest_idempotence_and_conflict_rejection(
        ns_bytes in any::<[u8; 32]>(),
        target_a in any::<[u8; 32]>(),
        target_b in any::<[u8; 32]>(),
        ver_a in any::<[u8; 32]>(),
        seg1 in path_segment(),
        seg2 in path_segment(),
    ) {
        prop_assert_eq!(StackSource::PinnedBuild.as_str(), "pinned-build");
        prop_assert_eq!(StackSource::Tier(StackTier::LocalOverride).as_str(), "local-override");
        prop_assert_eq!(StackSource::Tier(StackTier::ServerOverride).as_str(), "server-override");
        prop_assert_eq!(StackSource::Tier(StackTier::OfficialChannel).as_str(), "official-channel");

        let mut manifest = PinnedBuildManifest::new(LogicalGraphId::new(ns_bytes));
        prop_assert!(manifest.is_empty());

        let path = NamePath::new(vec![seg1, seg2], ComparisonProfile::Exact).unwrap();
        let env_a = EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, ver_a));
        let entry_a = PinnedBuildEntry::new(path.clone(), LogicalObjectId::new(target_a), env_a);

        manifest.insert(entry_a.clone()).unwrap();
        manifest.insert(entry_a.clone()).unwrap();
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.get(&path).unwrap(), Some(&entry_a));

        if target_a != target_b {
            let entry_b = PinnedBuildEntry::new(path, LogicalObjectId::new(target_b), env_a);
            { let __pa = matches!(
                manifest.insert(entry_b),
                Err(NamespaceStackError::ConflictingPin { .. })
            ); prop_assert!(__pa); };
        }
    }
}
