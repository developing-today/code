//! Cross-module property-based integration tests for `namespace_registry`,
//! `namespace_stack`, and `namespace_binding_resolution`.
//!
//! Validates:
//! - 3-tier + pinned-build resolution precedence across all [`PinPolicy`] modes
//!   (`StrictPin`, `LocalOverrideWins`, `IgnorePins`), lease expiry boundaries,
//!   and publisher allowlist enforcement.
//! - Consistency between [`NamespaceStack::resolve`] and
//!   [`NamespaceStack::inspect_channel_updates`] across `NoChannelBinding`,
//!   `UpToDate`, and `UpdateAvailable`.
//! - Permutation invariance of [`resolve_priority_bindings`] and
//!   [`resolve_quorum_bindings`].
//! - [`RegistryState`] generation monotonicity, [`ResolutionCache`] invalidation
//!   on generation bumps, and canonical CBOR encode/decode round-trips.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::id_namespace::ServerAuthority;
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, MutationContext, RegistryState, ResolutionCache,
};
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, PinPolicy, PinnedBuildManifest, StackSource, StackTier,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn verifying_key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    signer_seed: u8,
    namespace_id: LogicalGraphId,
    path: &[&str],
    target_byte: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[signer_seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        path.iter().map(|s| (*s).to_owned()).collect(),
        BindingComparison::Exact,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("pub-{signer_seed}"), &key)
    .unwrap()
}

fn make_definition(name: &str, handler: &str, schema_version: u64) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", handler).unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

fn pin_policy_strategy() -> impl Strategy<Value = PinPolicy> {
    prop_oneof![
        Just(PinPolicy::StrictPin),
        Just(PinPolicy::LocalOverrideWins),
        Just(PinPolicy::IgnorePins),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Resolution precedence across `PinPolicy` modes, tier presence, lease expiry,
    /// and publisher authorization must match the documented 4-layer order.
    #[test]
    fn prop_stack_pin_policy_precedence(
        policy in pin_policy_strategy(),
        has_pin in any::<bool>(),
        local_live in any::<bool>(),
        local_auth in any::<bool>(),
        server_live in any::<bool>(),
        official_live in any::<bool>(),
        now in 10u64..1000u64,
    ) {
        let ns = LogicalGraphId::new([0x11; 32]);
        let path = NamePath::new(vec!["app".to_owned(), "widget".to_owned()], ComparisonProfile::Exact).unwrap();

        let official_exp = if official_live { now.saturating_add(50) } else { now };
        let server_exp = if server_live { now.saturating_add(50) } else { now };
        let local_exp = if local_live { now.saturating_add(50) } else { now };

        let official_binding = signed_binding(1, ns, &["app", "widget"], 0xA1, official_exp);
        let server_binding = signed_binding(2, ns, &["app", "widget"], 0xB2, server_exp);
        let local_binding = signed_binding(3, ns, &["app", "widget"], 0xC3, local_exp);

        let official_allow: BTreeSet<[u8; 32]> = [verifying_key_bytes(1)].into_iter().collect();
        let server_allow: BTreeSet<[u8; 32]> = [verifying_key_bytes(2)].into_iter().collect();
        let local_allow: BTreeSet<[u8; 32]> = if local_auth {
            [verifying_key_bytes(3)].into_iter().collect()
        } else {
            NamespaceStack::empty_allowlist()
        };

        let official_bindings = vec![official_binding.clone()];
        let server_bindings = vec![server_binding];
        let local_bindings = vec![local_binding];

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                authorized_publishers: &local_allow,
                bindings: &local_bindings,
            }),
            Some(BindingUpstream {
                authority: "server-override",
                authorized_publishers: &server_allow,
                bindings: &server_bindings,
            }),
            BindingUpstream {
                authority: "official-channel",
                authorized_publishers: &official_allow,
                bindings: &official_bindings,
            },
        );

        let mut manifest = PinnedBuildManifest::new(ns);
        if has_pin {
            manifest.pin_binding(&official_binding).unwrap();
        }
        let manifest_opt = if has_pin { Some(&manifest) } else { None };

        let local_effective = local_live && local_auth;
        let expected_source = match policy {
            PinPolicy::StrictPin => {
                if has_pin {
                    Some(StackSource::PinnedBuild)
                } else if local_effective {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if server_live {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if official_live {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
            PinPolicy::LocalOverrideWins => {
                if local_effective {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if has_pin {
                    Some(StackSource::PinnedBuild)
                } else if server_live {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if official_live {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
            PinPolicy::IgnorePins => {
                if local_effective {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if server_live {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if official_live {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
        };

        let resolved = stack.resolve(&ns, &path, now, manifest_opt, policy).unwrap();
        prop_assert_eq!(resolved.as_ref().map(|r| r.source), expected_source);
    }

    /// `inspect_channel_updates` must agree with `resolve` on `NoChannelBinding`,
    /// `UpToDate`, and `UpdateAvailable` for pinned entries.
    #[test]
    fn prop_channel_update_status_consistency(
        pin_target in 1u8..=10u8,
        channel_target in 1u8..=10u8,
        channel_live in any::<bool>(),
        now in 50u64..500u64,
    ) {
        let ns = LogicalGraphId::new([0x22; 32]);
        let path = NamePath::new(vec!["svc".to_owned(), "api".to_owned()], ComparisonProfile::Exact).unwrap();

        let pin_source = signed_binding(1, ns, &["svc", "api"], pin_target, now.saturating_add(100));
        let channel_exp = if channel_live { now.saturating_add(100) } else { now };
        let channel_binding = if pin_target == channel_target && channel_live {
            pin_source.clone()
        } else {
            signed_binding(1, ns, &["svc", "api"], channel_target, channel_exp)
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest.pin_binding(&pin_source).unwrap();

        let official_allow: BTreeSet<[u8; 32]> = [verifying_key_bytes(1)].into_iter().collect();
        let official_bindings = vec![channel_binding];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            authorized_publishers: &official_allow,
            bindings: &official_bindings,
        });

        let resolved = stack
            .resolve(&ns, &path, now, Some(&manifest), PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        let reports = stack.inspect_channel_updates(&manifest, now).unwrap();
        prop_assert_eq!(reports.len(), 1);
        prop_assert_eq!(&reports[0].channel_update, &resolved.channel_update);

        if !channel_live {
            prop_assert_eq!(&resolved.channel_update, &ChannelUpdateStatus::NoChannelBinding);
        } else if pin_target == channel_target {
            prop_assert_eq!(&resolved.channel_update, &ChannelUpdateStatus::UpToDate);
        } else {
            prop_assert!(matches!(resolved.channel_update, ChannelUpdateStatus::UpdateAvailable(_)));
        }
    }

    /// Shuffling bindings within each upstream must not change `resolve_priority_bindings`
    /// or `resolve_quorum_bindings` results.
    #[test]
    fn prop_priority_and_quorum_permutation_invariance(
        targets in prop::collection::vec(1u8..=4u8, 1..=6),
        reverse_order in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let path = NamePath::new(vec!["pkg".to_owned(), "core".to_owned()], ComparisonProfile::Exact).unwrap();
        let now = 100u64;

        let mut u1_bindings: Vec<OpenedNamespaceBinding> = targets
            .iter()
            .enumerate()
            .map(|(idx, &t)| signed_binding(10 + u8::try_from(idx).unwrap(), ns, &["pkg", "core"], t, now + 50))
            .collect();
        let mut u2_bindings: Vec<OpenedNamespaceBinding> = targets
            .iter()
            .enumerate()
            .map(|(idx, &t)| signed_binding(30 + u8::try_from(idx).unwrap(), ns, &["pkg", "core"], t, now + 50))
            .collect();

        let u1_allow: BTreeSet<[u8; 32]> = (0..targets.len())
            .map(|idx| verifying_key_bytes(10 + u8::try_from(idx).unwrap()))
            .collect();
        let u2_allow: BTreeSet<[u8; 32]> = (0..targets.len())
            .map(|idx| verifying_key_bytes(30 + u8::try_from(idx).unwrap()))
            .collect();

        let fwd_upstreams = [
            BindingUpstream {
                authority: "u1",
                authorized_publishers: &u1_allow,
                bindings: &u1_bindings,
            },
            BindingUpstream {
                authority: "u2",
                authorized_publishers: &u2_allow,
                bindings: &u2_bindings,
            },
        ];
        let fwd_prio = resolve_priority_bindings(&ns, &path, now, &fwd_upstreams).unwrap();
        let fwd_quorum =
            resolve_quorum_bindings(&ns, &path, now, &fwd_upstreams, QuorumPolicy::new(2).unwrap())
                .unwrap();

        if reverse_order {
            u1_bindings.reverse();
            u2_bindings.reverse();
        } else if u1_bindings.len() > 1 {
            u1_bindings.rotate_left(1);
            u2_bindings.rotate_right(1);
        }

        let perm_upstreams = [
            BindingUpstream {
                authority: "u1",
                authorized_publishers: &u1_allow,
                bindings: &u1_bindings,
            },
            BindingUpstream {
                authority: "u2",
                authorized_publishers: &u2_allow,
                bindings: &u2_bindings,
            },
        ];
        let perm_prio = resolve_priority_bindings(&ns, &path, now, &perm_upstreams).unwrap();
        let perm_quorum =
            resolve_quorum_bindings(&ns, &path, now, &perm_upstreams, QuorumPolicy::new(2).unwrap())
                .unwrap();

        prop_assert_eq!(fwd_prio, perm_prio);
        prop_assert_eq!(fwd_quorum, perm_quorum);
    }

    /// `RegistryState` mutations monotonically advance generation, invalidate stale
    /// `ResolutionCache` entries, and round-trip losslessly through canonical CBOR.
    #[test]
    fn prop_registry_state_cache_and_cbor_roundtrip(
        schemas in prop::collection::vec(1u64..=50u64, 1..=5),
        revoke_after in any::<bool>(),
    ) {
        let mut state = RegistryState::new(RegistryId::server("node-1").unwrap());
        let auth = AdminScopeAuthorizer::new("registry-admin");
        let ctx = MutationContext::new("op", "tenant-a", "registry-admin").unwrap();
        let mut cache = ResolutionCache::new();
        let ns_id = NamespaceId::new("ns-alpha").unwrap();

        let mut expected_gen = 0u64;
        for (idx, schema) in schemas.into_iter().enumerate() {
            let def = make_definition("ns-alpha", &format!("handler-{idx}"), schema);
            let next_gen = if idx == 0 {
                state.create(&auth, &ctx, expected_gen, def).unwrap()
            } else {
                state.update(&auth, &ctx, expected_gen, def).unwrap()
            };
            prop_assert_eq!(next_gen, expected_gen + 1);
            expected_gen = next_gen;

            let stale = cache.invalidate_stale(&state);
            if idx > 0 {
                prop_assert_eq!(stale, 1);
            }
            let resolved = cache
                .resolve(&state, ServerAuthority::parse("node-1").unwrap(), &ns_id)
                .unwrap();
            prop_assert_eq!(resolved.schema_version(), schema);
        }

        if revoke_after {
            let next_gen = state.revoke(&auth, &ctx, expected_gen, &ns_id).unwrap();
            prop_assert_eq!(next_gen, expected_gen + 1);
            prop_assert!(state.resolve(&ns_id).is_err());
            prop_assert_eq!(cache.invalidate_stale(&state), 1);
        }

        let encoded = state.encode().unwrap();
        let decoded = RegistryState::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.to_value(), state.to_value());
        prop_assert_eq!(decoded.audit_log().len(), state.audit_log().len());
    }
}
