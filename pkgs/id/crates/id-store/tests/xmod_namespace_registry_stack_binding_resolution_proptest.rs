//! Cross-module property-based integration tests spanning `namespace_registry`,
//! `namespace_stack`, and `namespace_binding_resolution`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::namespace_registry::{
    LeaseRecord, MAX_CONTEXT_LEN, MutationContext, MutationKind, RegistryId, RegistryState,
};
use id_store::namespace_stack::{
    NamespaceStack, NamespaceStackError, PinPolicy, PinnedBuildManifest, StackSource, StackTier,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn path_segment() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z][a-z0-9-]{1,18}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("app".to_owned()).boxed())
}

fn sign_binding(
    seed: [u8; 32],
    namespace_id: LogicalGraphId,
    components: &[String],
    comparison: BindingComparison,
    target: LogicalObjectId,
    expires_at: u64,
) -> Result<OpenedNamespaceBinding, String> {
    let key = SigningKey::from_bytes(&seed);
    NamespaceBinding::new(
        namespace_id,
        components.to_vec(),
        comparison,
        target,
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .map_err(|e| format!("NamespaceBinding::new failed: {e:?}"))?
    .sign("signer", &key)
    .map_err(|e| format!("NamespaceBinding::sign failed: {e:?}"))
}

proptest! {
    /// Verifies that `resolve_priority_bindings` filters out unauthorized,
    /// expired, and wrong-namespace bindings, picks the lowest-index eligible
    /// upstream, and preserves collisions inside that upstream.
    #[test]
    fn prop_resolve_priority_bindings_filters_unauthorized_expired_and_wrong_namespace(
        seg0 in path_segment(),
        seg1 in path_segment(),
        ns_bytes in any::<[u8; 32]>(),
        other_ns_bytes in any::<[u8; 32]>(),
        seed_unauth in any::<[u8; 32]>(),
        seed_auth_a in any::<[u8; 32]>(),
        seed_auth_b in any::<[u8; 32]>(),
        target_a in any::<[u8; 32]>(),
        target_b in any::<[u8; 32]>(),
        now in 100u64..100_000u64,
    ) {
        prop_assume!(ns_bytes != other_ns_bytes);
        prop_assume!(seed_unauth != seed_auth_a && seed_unauth != seed_auth_b);

        let ns = LogicalGraphId::new(ns_bytes);
        let other_ns = LogicalGraphId::new(other_ns_bytes);
        let parts = vec![seg0, seg1];
        let Ok(query) = NamePath::new(parts.iter().cloned(), ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };

        // Upstream 0 contains only ineligible bindings (unauthorized, expired, wrong ns).
        let Ok(b_unauth) = sign_binding(
            seed_unauth,
            ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_a),
            now.saturating_add(500),
        ) else {
            return Err(TestCaseError::fail("sign b_unauth failed"));
        };
        let Ok(b_expired) = sign_binding(
            seed_auth_a,
            ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_a),
            now.saturating_sub(1),
        ) else {
            return Err(TestCaseError::fail("sign b_expired failed"));
        };
        let Ok(b_wrong_ns) = sign_binding(
            seed_auth_a,
            other_ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_a),
            now.saturating_add(500),
        ) else {
            return Err(TestCaseError::fail("sign b_wrong_ns failed"));
        };

        // Upstream 1 has two live authorized colliding bindings.
        let Ok(b_live_a) = sign_binding(
            seed_auth_a,
            ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_a),
            now.saturating_add(500),
        ) else {
            return Err(TestCaseError::fail("sign b_live_a failed"));
        };
        let Ok(b_live_b) = sign_binding(
            seed_auth_b,
            ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_b),
            now.saturating_add(500),
        ) else {
            return Err(TestCaseError::fail("sign b_live_b failed"));
        };

        let key_a_pub = SigningKey::from_bytes(&seed_auth_a).verifying_key().to_bytes();
        let key_b_pub = SigningKey::from_bytes(&seed_auth_b).verifying_key().to_bytes();
        let allow_u0 = BTreeSet::from([key_a_pub]);
        let allow_u1 = BTreeSet::from([key_a_pub, key_b_pub]);

        let u0_bindings = [b_unauth, b_expired, b_wrong_ns];
        let u1_bindings = [b_live_a, b_live_b];
        let upstreams = [
            BindingUpstream {
                authority: "u0",
                bindings: &u0_bindings,
                authorized_publishers: &allow_u0,
            },
            BindingUpstream {
                authority: "u1",
                bindings: &u1_bindings,
                authorized_publishers: &allow_u1,
            },
        ];

        let Ok(Some(matched)) = resolve_priority_bindings(&ns, &query, now, &upstreams) else {
            return Err(TestCaseError::fail("resolve_priority_bindings expected Some"));
        };
        prop_assert_eq!(matched.authority, "u1");
        prop_assert_eq!(matched.candidates.len(), 2);
    }

    /// Verifies that `resolve_quorum_bindings` rejects `required > upstreams.len()`,
    /// counts multiple colliding bindings in one upstream as 1 vote, and selects
    /// the target agreed by 2 distinct upstreams in chain order.
    #[test]
    fn prop_resolve_quorum_bindings_counts_once_per_upstream_and_enforces_bounds(
        seg in path_segment(),
        ns_bytes in any::<[u8; 32]>(),
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_c in any::<[u8; 32]>(),
        shared_bytes in any::<[u8; 32]>(),
        single_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(shared_bytes != single_bytes);
        let ns = LogicalGraphId::new(ns_bytes);
        let shared = LogicalObjectId::new(shared_bytes);
        let single = LogicalObjectId::new(single_bytes);
        let parts = vec![seg];
        let Ok(query) = NamePath::new(parts.iter().cloned(), ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let now = 1_000u64;

        let Ok(u0_single_1) = sign_binding(seed_a, ns, &parts, BindingComparison::Exact, single, 2_000) else {
            return Err(TestCaseError::fail("sign u0_single_1 failed"));
        };
        let Ok(u0_single_2) = sign_binding(seed_a, ns, &parts, BindingComparison::Exact, single, 3_000) else {
            return Err(TestCaseError::fail("sign u0_single_2 failed"));
        };
        let Ok(u0_shared) = sign_binding(seed_a, ns, &parts, BindingComparison::Exact, shared, 2_500) else {
            return Err(TestCaseError::fail("sign u0_shared failed"));
        };
        let Ok(u2_shared) = sign_binding(seed_c, ns, &parts, BindingComparison::Exact, shared, 2_500) else {
            return Err(TestCaseError::fail("sign u2_shared failed"));
        };

        let allow0 = BTreeSet::from([SigningKey::from_bytes(&seed_a).verifying_key().to_bytes()]);
        let allow1 = BTreeSet::from([SigningKey::from_bytes(&seed_b).verifying_key().to_bytes()]);
        let allow2 = BTreeSet::from([SigningKey::from_bytes(&seed_c).verifying_key().to_bytes()]);

        let b0 = [u0_single_1, u0_single_2, u0_shared];
        let b1: [OpenedNamespaceBinding; 0] = [];
        let b2 = [u2_shared];
        let upstreams = [
            BindingUpstream {
                authority: "alpha",
                bindings: &b0,
                authorized_publishers: &allow0,
            },
            BindingUpstream {
                authority: "beta",
                bindings: &b1,
                authorized_publishers: &allow1,
            },
            BindingUpstream {
                authority: "gamma",
                bindings: &b2,
                authorized_publishers: &allow2,
            },
        ];

        let Ok(too_high) = QuorumPolicy::new(4) else {
            return Err(TestCaseError::fail("QuorumPolicy::new(4) failed"));
        };
        prop_assert!(resolve_quorum_bindings(&ns, &query, now, &upstreams, too_high).is_err(), "assertion failed");

        let Ok(two_of_three) = QuorumPolicy::new(2) else {
            return Err(TestCaseError::fail("QuorumPolicy::new(2) failed"));
        };
        let Ok(Some(qmatch)) = resolve_quorum_bindings(&ns, &query, now, &upstreams, two_of_three) else {
            return Err(TestCaseError::fail("resolve_quorum_bindings expected Some"));
        };
        prop_assert_eq!(qmatch.target, shared);
        prop_assert_eq!(qmatch.agreeing_authorities, vec!["alpha".to_owned(), "gamma".to_owned()]);
    }

    /// Verifies 3-tier `NamespaceStack` pin policies (`StrictPin`,
    /// `LocalOverrideWins`, `IgnorePins`) and `NamespaceMismatch` enforcement.
    #[test]
    fn prop_namespace_stack_pin_policies_and_namespace_mismatch(
        seg in path_segment(),
        ns_bytes in any::<[u8; 32]>(),
        other_ns_bytes in any::<[u8; 32]>(),
        seed_off in any::<[u8; 32]>(),
        seed_srv in any::<[u8; 32]>(),
        seed_loc in any::<[u8; 32]>(),
        t_v1 in any::<[u8; 32]>(),
        t_v2 in any::<[u8; 32]>(),
        t_srv in any::<[u8; 32]>(),
        t_loc in any::<[u8; 32]>(),
    ) {
        prop_assume!(ns_bytes != other_ns_bytes);
        let ns = LogicalGraphId::new(ns_bytes);
        let other_ns = LogicalGraphId::new(other_ns_bytes);
        let parts = vec![seg];
        let Ok(query) = NamePath::new(parts.iter().cloned(), ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let now = 1_000u64;

        let Ok(b_v1) = sign_binding(seed_off, ns, &parts, BindingComparison::Exact, LogicalObjectId::new(t_v1), 5_000) else {
            return Err(TestCaseError::fail("sign b_v1 failed"));
        };
        let Ok(b_v2) = sign_binding(seed_off, ns, &parts, BindingComparison::Exact, LogicalObjectId::new(t_v2), 6_000) else {
            return Err(TestCaseError::fail("sign b_v2 failed"));
        };
        let Ok(b_srv) = sign_binding(seed_srv, ns, &parts, BindingComparison::Exact, LogicalObjectId::new(t_srv), 5_000) else {
            return Err(TestCaseError::fail("sign b_srv failed"));
        };
        let Ok(b_loc) = sign_binding(seed_loc, ns, &parts, BindingComparison::Exact, LogicalObjectId::new(t_loc), 5_000) else {
            return Err(TestCaseError::fail("sign b_loc failed"));
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        if manifest.pin_binding(&b_v1).is_err() {
            return Err(TestCaseError::fail("manifest.pin_binding failed"));
        }

        let allow_off = BTreeSet::from([SigningKey::from_bytes(&seed_off).verifying_key().to_bytes()]);
        let allow_srv = BTreeSet::from([SigningKey::from_bytes(&seed_srv).verifying_key().to_bytes()]);
        let allow_loc = BTreeSet::from([SigningKey::from_bytes(&seed_loc).verifying_key().to_bytes()]);

        let off_slice = [b_v2];
        let srv_slice = [b_srv];
        let loc_slice = [b_loc];
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local",
                bindings: &loc_slice,
                authorized_publishers: &allow_loc,
            }),
            Some(BindingUpstream {
                authority: "server",
                bindings: &srv_slice,
                authorized_publishers: &allow_srv,
            }),
            BindingUpstream {
                authority: "official",
                bindings: &off_slice,
                authorized_publishers: &allow_off,
            },
        );

        // StrictPin: pinned v1 always wins.
        let Ok(Some(strict_res)) = stack.resolve(&ns, &query, now, Some(&manifest), PinPolicy::StrictPin) else {
            return Err(TestCaseError::fail("StrictPin resolve failed"));
        };
        prop_assert_eq!(strict_res.source, StackSource::PinnedBuild);
        prop_assert_eq!(strict_res.target, LogicalObjectId::new(t_v1));

        // LocalOverrideWins: local override beats pin.
        let Ok(Some(local_res)) = stack.resolve(&ns, &query, now, Some(&manifest), PinPolicy::LocalOverrideWins) else {
            return Err(TestCaseError::fail("LocalOverrideWins resolve failed"));
        };
        prop_assert_eq!(local_res.source, StackSource::Tier(StackTier::LocalOverride));
        prop_assert_eq!(local_res.target, LogicalObjectId::new(t_loc));

        // IgnorePins: mutable 3-tier stack selects local override.
        let Ok(Some(ign_res)) = stack.resolve(&ns, &query, now, Some(&manifest), PinPolicy::IgnorePins) else {
            return Err(TestCaseError::fail("IgnorePins resolve failed"));
        };
        prop_assert_eq!(ign_res.source, StackSource::Tier(StackTier::LocalOverride));
        prop_assert_eq!(ign_res.target, LogicalObjectId::new(t_loc));

        // Mismatched manifest namespace must fail closed with NamespaceMismatch.
        let wrong_manifest = PinnedBuildManifest::new(other_ns);
        let mismatch = stack.resolve(&ns, &query, now, Some(&wrong_manifest), PinPolicy::StrictPin);
        prop_assert!(matches!(
            mismatch,
            Err(NamespaceStackError::NamespaceMismatch { .. })
        ), "assertion failed");
    }

    /// Cross-module oracle: an official-only `NamespaceStack` under `IgnorePins`
    /// agrees on winning target and candidate count with `resolve_priority_bindings`.
    #[test]
    fn prop_official_only_stack_agrees_with_resolve_priority_bindings(
        seg in path_segment(),
        ns_bytes in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
        target_bytes in any::<[u8; 32]>(),
        now in 10u64..50_000u64,
        ttl in 1u64..10_000u64,
    ) {
        let ns = LogicalGraphId::new(ns_bytes);
        let parts = vec![seg];
        let Ok(query) = NamePath::new(parts.iter().cloned(), ComparisonProfile::Exact) else {
            return Err(TestCaseError::fail("NamePath::new failed"));
        };
        let Ok(binding) = sign_binding(
            seed,
            ns,
            &parts,
            BindingComparison::Exact,
            LogicalObjectId::new(target_bytes),
            now.saturating_add(ttl),
        ) else {
            return Err(TestCaseError::fail("sign_binding failed"));
        };
        let allow = BTreeSet::from([SigningKey::from_bytes(&seed).verifying_key().to_bytes()]);
        let slice = [binding];
        let upstream = BindingUpstream {
            authority: "official",
            bindings: &slice,
            authorized_publishers: &allow,
        };

        let Ok(Some(prio)) = resolve_priority_bindings(&ns, &query, now, &[upstream]) else {
            return Err(TestCaseError::fail("resolve_priority_bindings failed"));
        };
        let stack = NamespaceStack::official_only(upstream);
        let Ok(Some(stacked)) = stack.resolve(&ns, &query, now, None, PinPolicy::IgnorePins) else {
            return Err(TestCaseError::fail("official_only stack.resolve failed"));
        };
        prop_assert_eq!(stacked.source, StackSource::Tier(StackTier::OfficialChannel));
        prop_assert_eq!(stacked.candidates.len(), prio.candidates.len());
        prop_assert_eq!(stacked.target, LogicalObjectId::new(target_bytes));
    }

    /// Verifies `namespace_registry` invariants: `MutationContext` length/control
    /// bounds, `LeaseRecord::is_live` / `remaining_ttl_ms` boundary arithmetic,
    /// `MutationKind` token round-trip, and `RegistryState` CBOR encode/decode.
    #[test]
    fn prop_namespace_registry_bounds_lease_arithmetic_and_cbor_roundtrip(
        expires_at in any::<u64>(),
        now in any::<u64>(),
        extra_len in 1usize..32usize,
        server_label in path_segment(),
    ) {
        // LeaseRecord boundary invariants.
        let lease = LeaseRecord { expires_at };
        if now < expires_at {
            prop_assert!(lease.is_live(now), "assertion failed");
            prop_assert_eq!(lease.remaining_ttl_ms(now), Some(expires_at - now));
        } else {
            prop_assert!(!lease.is_live(now), "assertion failed");
            prop_assert_eq!(lease.remaining_ttl_ms(now), None);
        }

        // MutationContext bounds.
        prop_assert!(MutationContext::new("", "tenant", "admin").is_err(), "assertion failed");
        prop_assert!(MutationContext::new("user", "bad\x00tenant", "admin").is_err(), "assertion failed");
        let too_long = "a".repeat(MAX_CONTEXT_LEN + extra_len);
        prop_assert!(MutationContext::new(too_long, "tenant", "admin").is_err(), "assertion failed");
        prop_assert!(MutationContext::new("principal-1", "tenant-1", "admin").is_ok(), "assertion failed");

        // MutationKind token round-trip.
        for kind in [
            MutationKind::Create,
            MutationKind::Update,
            MutationKind::Revoke,
            MutationKind::Lease,
            MutationKind::Renew,
        ] {
            let Ok(parsed) = MutationKind::from_token(kind.token()) else {
                return Err(TestCaseError::fail("MutationKind::from_token failed"));
            };
            prop_assert_eq!(parsed, kind);
        }

        // RegistryState CBOR encode/decode round-trip.
        let Ok(reg_id) = RegistryId::server(format!("{server_label}.example")) else {
            return Err(TestCaseError::fail("RegistryId::server failed"));
        };
        let state = RegistryState::new(reg_id);
        let Ok(encoded) = state.encode() else {
            return Err(TestCaseError::fail("RegistryState::encode failed"));
        };
        let Ok(decoded) = RegistryState::decode(&encoded) else {
            return Err(TestCaseError::fail("RegistryState::decode failed"));
        };
        prop_assert_eq!(decoded.registry_id(), state.registry_id());
        prop_assert_eq!(decoded.generation(), state.generation());
    }
}
