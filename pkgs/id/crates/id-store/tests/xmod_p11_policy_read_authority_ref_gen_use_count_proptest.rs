//! Phase 11 Completion cross-module property-based tests for `policy`,
//! `read_authority`, `reference_generation`, and `use_count_bounds`.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::policy::History;
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};
use id_store::reference_generation::{
    CanonicalId, GenerationAuthority, GenerationError, GenerationPhase,
};
use id_store::use_count_bounds::{
    CapabilityGrant, HostUseEnforcer, LocalUsePolicy, UseDecision,
};
use proptest::prelude::*;

fn access_variant(tag: u8, reader: [u8; 32]) -> NoteAccess {
    match tag % 3 {
        0 => NoteAccess::Public,
        1 => NoteAccess::Scoped(Vec::new()),
        _ => NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(reader),
            role: NoteRole::Read,
        }]),
    }
}

proptest! {
    #[test]
    fn policy_history_default_and_recent_preserve_values(n in any::<u32>()) {
        prop_assert_eq!(History::default(), History::Full);
        let recent = History::Recent(n);
        prop_assert_eq!(recent, History::Recent(n));
        prop_assert_ne!(recent, History::Full);
        prop_assert_ne!(recent, History::FromJoin);
        prop_assert_ne!(recent, History::Causal);
    }

    #[test]
    fn read_authority_resolution_order_and_owner_override(
        has_obj in any::<bool>(),
        has_user in any::<bool>(),
        has_server in any::<bool>(),
        obj_tag in any::<u8>(),
        user_tag in any::<u8>(),
        server_tag in any::<u8>(),
        owner_byte in any::<u8>(),
        reader_byte in any::<u8>(),
    ) {
        let owner = [owner_byte; 32];
        let reader = [reader_byte; 32];
        let obj = has_obj.then(|| access_variant(obj_tag, reader));
        let user = has_user.then(|| access_variant(user_tag, reader));
        let server = has_server.then(|| access_variant(server_tag, reader));
        let defaults = ReadDefaults {
            user_default: user.clone(),
            server_default: server.clone(),
        };

        let resolved = resolve_read(obj.as_ref(), &defaults);
        if let Some(expected) = obj {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(resolved.access.clone(), expected);
        } else if let Some(expected) = user {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(resolved.access.clone(), expected);
        } else if let Some(expected) = server {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(resolved.access.clone(), expected);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access.clone(), NoteAccess::Public);
        }

        let groups = GroupRoles::default();
        prop_assert_eq!(
            role_for(owner, &resolved.access, owner, &groups),
            Some(NoteRole::Admin)
        );
        if resolved.access == NoteAccess::Public && reader != owner {
            prop_assert_eq!(
                role_for(owner, &resolved.access, reader, &groups),
                Some(NoteRole::Write)
            );
        }
    }

    #[test]
    fn reference_generation_fence_resurrect_and_isolated_delete(
        content_id in any::<[u8; 32]>(),
        payload_id in any::<[u8; 32]>(),
        intent_id in any::<[u8; 32]>(),
        ref_id in any::<[u8; 32]>(),
        fence_tick in 0u64..10_000,
        grace_ticks in 1u64..1_000,
    ) {
        let canonical = CanonicalId { content_id, payload_id };
        let mut auth = GenerationAuthority::new();
        let key0 = auth.register(canonical).unwrap();
        prop_assert_eq!(key0.generation, 0);
        prop_assert!(auth.is_retrievable(&canonical));

        auth.open_intent(&canonical, intent_id).unwrap();
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, fence_tick),
            Err(GenerationError::IntentsPending(content_id))
        );

        auth.commit_intent(&canonical, &intent_id, ref_id).unwrap();
        prop_assert_eq!(
            auth.fence_tombstone(&canonical, fence_tick),
            Err(GenerationError::StillReferenced(content_id))
        );

        auth.remove_reference(&canonical, &ref_id).unwrap();
        let fence = auth.fence_tombstone(&canonical, fence_tick).unwrap();
        prop_assert_eq!(fence.generation, 0);
        prop_assert_eq!(fence.key, key0);
        prop_assert!(!auth.is_retrievable(&canonical));
        { let __pa = matches!(
            auth.ordinary_put(&canonical),
            Err(GenerationError::Tombstoned { generation: 0 })
        ); prop_assert!(__pa); };

        let key1 = auth.begin_resurrection(&canonical).unwrap();
        prop_assert_eq!(key1.generation, 1);
        prop_assert_ne!(key1.render(), key0.render());
        let committed = auth.commit_resurrection(&canonical).unwrap();
        prop_assert_eq!(committed, key1);
        prop_assert!(auth.is_retrievable(&canonical));

        prop_assert_eq!(
            auth.delete_object(&key0, &fence, fence_tick + grace_ticks, grace_ticks),
            Err(GenerationError::DeletionDisabled)
        );
        auth.attest_fence_proven();
        auth.attest_non_reuse_proven();
        prop_assert!(auth.deletion_enabled());
        auth.delete_object(&key0, &fence, fence_tick + grace_ticks, grace_ticks).unwrap();

        prop_assert_eq!(auth.phase(&canonical, 0), Ok(Some(GenerationPhase::Deleted)));
        prop_assert_eq!(auth.phase(&canonical, 1), Ok(Some(GenerationPhase::Live)));
        prop_assert!(!auth.key_retrievable(&key0));
        prop_assert!(auth.key_retrievable(&key1));
    }

    #[test]
    fn use_count_bounds_limited_and_unlimited_enforcer(
        limit in 0u64..32,
        extra_attempts in 1u64..16,
    ) {
        let grant = CapabilityGrant::new("grant-p11", "note.read", "holder-a");
        let mut enforcer = HostUseEnforcer::new(&grant, LocalUsePolicy::limited(limit));

        for step in 1..=limit {
            prop_assert!(enforcer.would_admit());
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::Admitted {
                    used: step,
                    remaining: Some(limit - step),
                }
            );
        }
        prop_assert!(!enforcer.would_admit());
        for _ in 0..extra_attempts {
            prop_assert_eq!(
                enforcer.record_use(),
                UseDecision::DeniedLocalLimit { limit }
            );
        }

        let mut unlimited = HostUseEnforcer::new(&grant, LocalUsePolicy::unlimited());
        for step in 1..=extra_attempts {
            prop_assert!(unlimited.would_admit());
            prop_assert_eq!(
                unlimited.record_use(),
                UseDecision::Admitted {
                    used: step,
                    remaining: None,
                }
            );
        }
    }
}
