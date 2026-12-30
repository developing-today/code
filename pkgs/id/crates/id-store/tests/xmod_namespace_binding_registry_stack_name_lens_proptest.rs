//! Cross-module property-based tests for `namespace_binding_resolution`,
//! `namespace_registry`, `namespace_stack`, and `name_lens` (Refs #4405).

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
use id_store::name_candidates::{ComparisonProfile, NameCandidate, NamePath};
use id_store::name_lens::{
    CandidateEvidence, InteractionAttestation, Lens, LensEvidence, LensPolicy, PresenceEvidence,
    project,
};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::namespace_registry::{
    AdminScopeAuthorizer, MutationContext, RegistryState, RegistryStateError, ResolutionCache,
};
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, PinPolicy, PinnedBuildEntry, PinnedBuildManifest,
    StackSource, StackTier,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

fn pubkey(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn signed_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    segment: &str,
    target: u8,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    NamespaceBinding::new(
        namespace_id,
        vec![segment.to_owned()],
        BindingComparison::Exact,
        LogicalObjectId::new([target; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .unwrap()
    .sign(&format!("pub-{seed}"), &key)
    .unwrap()
}

fn namespace_def(name: &str, schema_version: u64) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "notes").unwrap(),
        encoding_profile: Token::new("encoding", "text").unwrap(),
        read_policy: Token::new("read", "anyone").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

proptest! {
    #[test]
    fn prop_stack_pin_policy_precedence_and_channel_update_consistency(
        ns_byte in 1u8..=200,
        pin_target in 1u8..=50,
        local_target in 51u8..=100,
        server_target in 101u8..=150,
        official_target in 151u8..=200,
        now in 10u64..=1_000,
        ttl in 1u64..=5_000,
        segment in "[a-z][a-z0-9]{1,8}",
    ) {
        let ns_id = LogicalGraphId::new([ns_byte; 32]);
        let expires_at = now.saturating_add(ttl);
        let query = NamePath::new(vec![segment.clone()], ComparisonProfile::Exact).unwrap();

        let local_b = [signed_binding(1, ns_id, &segment, local_target, expires_at)];
        let server_b = [signed_binding(2, ns_id, &segment, server_target, expires_at)];
        let official_b = [signed_binding(3, ns_id, &segment, official_target, expires_at)];

        let local_allow: BTreeSet<[u8; 32]> = [pubkey(1)].into_iter().collect();
        let server_allow: BTreeSet<[u8; 32]> = [pubkey(2)].into_iter().collect();
        let official_allow: BTreeSet<[u8; 32]> = [pubkey(3)].into_iter().collect();

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local",
                bindings: &local_b,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server",
                bindings: &server_b,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official",
                bindings: &official_b,
                authorized_publishers: &official_allow,
            },
        );

        let mut manifest = PinnedBuildManifest::new(ns_id);
        let pinned_version = official_b[0].id();
        manifest
            .insert(PinnedBuildEntry::new(
                query.clone(),
                LogicalObjectId::new([pin_target; 32]),
                pinned_version,
            ))
            .unwrap();

        let strict = stack
            .resolve(&ns_id, &query, now, Some(&manifest), PinPolicy::StrictPin)
            .unwrap()
            .unwrap();
        prop_assert_eq!(strict.source, StackSource::PinnedBuild);
        prop_assert_eq!(strict.target, LogicalObjectId::new([pin_target; 32]));

        let local_wins = stack
            .resolve(
                &ns_id,
                &query,
                now,
                Some(&manifest),
                PinPolicy::LocalOverrideWins,
            )
            .unwrap()
            .unwrap();
        prop_assert_eq!(local_wins.source, StackSource::Tier(StackTier::LocalOverride));
        prop_assert_eq!(local_wins.target, LogicalObjectId::new([local_target; 32]));

        let ignore_pins = stack
            .resolve(&ns_id, &query, now, Some(&manifest), PinPolicy::IgnorePins)
            .unwrap()
            .unwrap();
        prop_assert_eq!(ignore_pins.source, StackSource::Tier(StackTier::LocalOverride));
        prop_assert_eq!(ignore_pins.target, LogicalObjectId::new([local_target; 32]));

        let reports = stack.inspect_channel_updates(&manifest, now).unwrap();
        prop_assert_eq!(reports.len(), 1);
        let is_unbound = matches!(
            reports[0].channel_update,
            ChannelUpdateStatus::NoChannelBinding
        );
        prop_assert!(!is_unbound);

        let expired_reports = stack.inspect_channel_updates(&manifest, expires_at).unwrap();
        prop_assert_eq!(expired_reports.len(), 1);
        prop_assert_eq!(
            &expired_reports[0].channel_update,
            &ChannelUpdateStatus::NoChannelBinding
        );
    }

    #[test]
    fn prop_priority_and_quorum_bindings_agree_on_single_upstream_lease_window(
        ns_byte in 1u8..=200,
        target in 1u8..=200,
        now in 10u64..=10_000,
        ttl in 1u64..=5_000,
        segment in "[a-z][a-z0-9]{1,8}",
    ) {
        let ns_id = LogicalGraphId::new([ns_byte; 32]);
        let expires_at = now.saturating_add(ttl);
        let query = NamePath::new(vec![segment.clone()], ComparisonProfile::Exact).unwrap();
        let bindings = [signed_binding(7, ns_id, &segment, target, expires_at)];
        let allow: BTreeSet<[u8; 32]> = [pubkey(7)].into_iter().collect();
        let upstream = BindingUpstream {
            authority: "primary",
            bindings: &bindings,
            authorized_publishers: &allow,
        };
        let policy = QuorumPolicy::new(1).unwrap();

        let prio_live = resolve_priority_bindings(&ns_id, &query, now, &[upstream]).unwrap();
        let quorum_live =
            resolve_quorum_bindings(&ns_id, &query, now, &[upstream], policy).unwrap();
        prop_assert!(prio_live.is_some());
        prop_assert!(quorum_live.is_some());
        prop_assert_eq!(
            quorum_live.unwrap().target,
            LogicalObjectId::new([target; 32])
        );

        let prio_exp = resolve_priority_bindings(&ns_id, &query, expires_at, &[upstream]).unwrap();
        let quorum_exp =
            resolve_quorum_bindings(&ns_id, &query, expires_at, &[upstream], policy).unwrap();
        prop_assert!(prio_exp.is_none());
        prop_assert!(quorum_exp.is_none());
    }

    #[test]
    fn prop_registry_state_lease_roundtrip_and_resolution_cache_invalidation(
        ns_suffix in "[a-z][a-z0-9]{1,10}",
        now in 1u64..=10_000,
        term in 1u64..=5_000,
        renew in 1u64..=5_000,
    ) {
        let ns_name = format!("ns-{ns_suffix}");
        let ns_id = NamespaceId::new(&ns_name).unwrap();
        let auth = AdminScopeAuthorizer::new("registry-admin");
        let ctx = MutationContext::new("op", "tenant-a", "registry-admin").unwrap();
        let mut state = RegistryState::new(RegistryId::server("srv-prop").unwrap());

        let g1 = state.create(&auth, &ctx, 0, namespace_def(&ns_name, 1)).unwrap();
        prop_assert_eq!(g1, 1);

        let mut cache = ResolutionCache::new();
        let authority = ServerAuthority::parse("example.test").unwrap();
        let resolved1 = cache.resolve(&state, authority.clone(), &ns_id).unwrap();
        prop_assert_eq!(resolved1.registry_generation(), 1);
        prop_assert_eq!(cache.len(), 1);

        let g2 = state.grant_lease(&auth, &ctx, g1, &ns_id, now, term).unwrap();
        prop_assert_eq!(g2, 2);
        let lease1 = state.lease(&ns_id).unwrap();
        prop_assert!(lease1.is_live(now));
        prop_assert!(!lease1.is_live(lease1.expires_at));
        prop_assert_eq!(lease1.remaining_ttl_ms(now), term.checked_mul(1_000));

        let g3 = state.renew_lease(&auth, &ctx, g2, &ns_id, now, renew).unwrap();
        prop_assert_eq!(g3, 3);
        let lease2 = state.lease(&ns_id).unwrap();
        prop_assert_eq!(lease2.expires_at, lease1.expires_at + renew);

        let evicted = cache.invalidate_stale(&state);
        prop_assert_eq!(evicted, 1);
        prop_assert!(cache.is_empty());

        let encoded = state.encode().unwrap();
        let decoded = RegistryState::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.generation(), state.generation());
        prop_assert_eq!(decoded.lease(&ns_id), state.lease(&ns_id));
        prop_assert_eq!(decoded.audit_log().len(), state.audit_log().len());

        let zero_err = state.grant_lease(&auth, &ctx, g3, &ns_id, lease2.expires_at, 0);
        let is_invalid = matches!(zero_err, Err(RegistryStateError::Invalid { .. }));
        prop_assert!(is_invalid);
    }

    #[test]
    fn prop_name_lens_ordering_preserves_candidates_and_presence_semantics(
        counts in prop::collection::vec(0u64..=1_000, 1..=5),
        local_idx in 0usize..5,
    ) {
        let mut candidates = Vec::with_capacity(counts.len());
        let mut evidence = LensEvidence::new();
        let mut local_signers = BTreeSet::new();

        for (idx, count) in counts.iter().enumerate() {
            let seed = u8::try_from(idx + 10).unwrap();
            let key = SigningKey::from_bytes(&[seed; 32]);
            let path = NamePath::new(vec![format!("item-{idx}")], ComparisonProfile::Exact).unwrap();
            let candidate = NameCandidate::sign(
                path,
                vec![seed; 4],
                "local-test",
                "tenant-a",
                100,
                &key,
            )
            .unwrap();
            let digest = *candidate.candidate_id().unwrap().digest();
            if idx == local_idx % counts.len() {
                local_signers.insert(*candidate.signer());
            }
            evidence.insert(
                digest,
                CandidateEvidence {
                    presence: PresenceEvidence::StoredUnverified {
                        subject_digest: digest,
                        observed_at: 42,
                        location: "cache".to_owned(),
                    },
                    interactions: vec![InteractionAttestation {
                        observer: [seed; 32],
                        interactions: *count,
                    }],
                    standing: Vec::new(),
                },
            );
            candidates.push(candidate);
        }

        let policy = LensPolicy {
            version: 1,
            local_signers,
        };
        let pop = project(
            &candidates,
            &evidence,
            &[],
            &[],
            &Lens::TotalPopularity,
            &policy,
        )
        .unwrap();
        let local = project(
            &candidates,
            &evidence,
            &[],
            &[],
            &Lens::LocalOverrides,
            &policy,
        )
        .unwrap();

        prop_assert_eq!(pop.entries.len(), candidates.len());
        prop_assert_eq!(local.entries.len(), candidates.len());

        let pop_ids: BTreeSet<[u8; 32]> = pop.entries.iter().map(|e| e.candidate_digest).collect();
        let local_ids: BTreeSet<[u8; 32]> =
            local.entries.iter().map(|e| e.candidate_digest).collect();
        prop_assert_eq!(pop_ids, local_ids);

        for pair in pop.entries.windows(2) {
            prop_assert!(pair[0].score >= pair[1].score);
        }
        for entry in &pop.entries {
            prop_assert!(!entry.proves_present());
        }
    }
}
