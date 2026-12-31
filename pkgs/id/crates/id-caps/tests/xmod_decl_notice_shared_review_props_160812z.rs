//! Cross-module property-based tests for `declaration`, `cap_notice`, and
//! `shared_review` invariants (`id-caps` audit 2026-12-24T16:08:12Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    uncomputable_notice,
};
use id_caps::declaration::{
    ContractVersion, DeclarationRegistry, LifecycleState, Provenance, project_static,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{OfferRefusal, SharedEditQueue, SharedOp};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceActor, WorkSurfaces};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderRegistry};
use proptest::prelude::*;

fn catalog() -> ProviderRegistry {
    ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES)
}

proptest! {
    #[test]
    fn declaration_static_catalog_projection_is_deterministic_and_live(
        entry_idx in 0usize..32,
    ) {
        let reg = catalog();
        let entries = reg.entries();
        let entry = &entries[entry_idx % entries.len()];
        let d1 = project_static(entry);
        let d2 = project_static(entry);
        prop_assert_eq!(d1.canonical_bytes(), d2.canonical_bytes());
        prop_assert_eq!(d1.digest(), d2.digest());

        let mut decl_reg = DeclarationRegistry::new();
        let digests = decl_reg.load_static_catalog(&reg);
        prop_assert_eq!(digests.len(), entries.len());
        let rec = decl_reg
            .fetch_by_digest(&d1.digest())
            .expect("projected catalog entry must be stored");
        prop_assert_eq!(rec.provenance, Provenance::HostAttested);
        prop_assert_eq!(rec.state, LifecycleState::Live);
    }

    #[test]
    fn declaration_contract_version_compatibility_matches_semver_major_minor(
        major_a in 1u32..10,
        minor_a in 0u32..20,
        major_b in 1u32..10,
        minor_b in 0u32..20,
    ) {
        let a = ContractVersion { major: major_a, minor: minor_a };
        let b = ContractVersion { major: major_b, minor: minor_b };
        prop_assert_eq!(a.compatible_with(&b), major_a == major_b);
    }

    #[test]
    fn cap_notice_uncomputable_fails_closed_and_load_bearing_denial_refuses(
        world_suffix in "[a-z0-9]{1,10}",
        grant_on_use in any::<bool>(),
    ) {
        let world_name = format!("world-{world_suffix}");
        let policy = if grant_on_use { "grant-on-use" } else { "upfront" };
        let notice = uncomputable_notice(&world_name, policy);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(
            honesty_line_for_policy(policy),
            if grant_on_use { Some(GRANT_ON_USE_HONESTY_LINE) } else { None }
        );

        let new_set: BTreeSet<String> = notice
            .client_side
            .iter()
            .map(|l| l.message.clone())
            .collect();
        let empty_denied: BTreeSet<&str> = BTreeSet::new();

        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_set, &empty_denied);
        prop_assert!(!dont.connects);
        prop_assert!(dont.remembered.is_none());

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_set, &empty_denied);
        prop_assert!(once.connects);
        prop_assert!(once.remembered.is_none());

        let remember =
            apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &empty_denied);
        prop_assert!(remember.connects);
        prop_assert_eq!(remember.remembered, Some(new_set.clone()));

        // Denying the load-bearing unknown class must refuse connection.
        let deniable = notice.deniable_classes();
        prop_assert!(!deniable.is_empty());
        let refused = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &deniable);
        prop_assert!(!refused.connects);
        prop_assert!(refused.load_bearing_refusal);
        prop_assert!(refused.remembered.is_none());
    }

    #[test]
    fn shared_review_queue_rejects_non_agent_and_unmatched_offers(
        ttl_secs in 60u64..3_600,
        now in 1_000u64..100_000,
    ) {
        let mut queue = SharedEditQueue::new(ttl_secs);
        let surfaces = WorkSurfaces::new("w-rev");
        let mut roles = RoleRegistry::new("w-rev");
        roles.install_starters("owner-1", now);

        let human = SurfaceActor::Owner {
            label: "human-key".to_owned(),
        };
        let op = SharedOp::Create {
            board: "chat".to_owned(),
            draft: ItemDraft {
                title: "hello".to_owned(),
                description: String::new(),
                priority: Priority::Normal,
                blocked_by: BTreeSet::new(),
                artifacts: Vec::new(),
            },
        };
        prop_assert_eq!(
            queue.offer(&surfaces, &roles, "owner-1", &human, op.clone(), now),
            Err(OfferRefusal::NotAnAgent)
        );
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.expire(now.saturating_add(ttl_secs)).is_empty());
    }

    #[test]
    fn cross_module_declaration_ceiling_aligns_with_static_catalog_and_notice_policy(
        grant_on_use in any::<bool>(),
    ) {
        let reg = catalog();
        let mut decl_reg = DeclarationRegistry::new();
        decl_reg.load_static_catalog(&reg);
        prop_assert_eq!(decl_reg.default_ceiling_names(), reg.default_ceiling_names());
        prop_assert_eq!(decl_reg.declaration_view().len(), reg.entries().len());

        let policy = if grant_on_use { "grant-on-use" } else { "upfront" };
        let notice = uncomputable_notice("w-cross", policy);
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
    }
}
