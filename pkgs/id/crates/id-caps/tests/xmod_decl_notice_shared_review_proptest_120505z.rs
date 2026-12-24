//! Cross-module property-based tests for `declaration`, `cap_notice`,
//! and `shared_review` (run `20261224-120505z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    uncomputable_notice,
};
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRegistry, DeclarationScope,
    LifecycleState, Provenance, ProviderDeclaration, ProviderIdentity, SignedManifest, TtlClass,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    OfferRefusal, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp,
};
use id_caps::work_surfaces::{
    EditOp, ItemDraft, Priority, ReviewState, SurfaceActor, SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, ProviderKind, ProviderRegistry, ProviderSide};
use proptest::prelude::*;

fn sample_declaration(
    provider: ProviderIdentity,
    manifest_version: u64,
    epoch: u64,
    issued_at: u64,
) -> ProviderDeclaration {
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance: "inst-1".to_owned(),
        name: "demo-provider".to_owned(),
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("world-1".to_owned()),
        ttl_class: TtlClass::Session,
        issued_at,
        expires_at: None,
        capabilities: Vec::new(),
        extensions: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ProviderDeclaration` canonical encoding and Ed25519 signing are deterministic,
    /// reject post-sign mutation, and `ContractVersion::compatible_with` is an equivalence
    /// relation on `major`.
    #[test]
    fn prop_declaration_sign_verify_tamper_and_contract_version(
        seed_bytes in any::<[u8; 32]>(),
        manifest_version in 1u64..1_000,
        epoch in 1u64..100,
        maj_a in 0u32..10,
        min_a in 0u32..50,
        maj_b in 0u32..10,
        min_b in 0u32..50,
    ) {
        let key = SigningKey::from_bytes(&seed_bytes);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = sample_declaration(identity, manifest_version, epoch, 1_700_000_000);

        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        prop_assert_eq!(decl.digest(), decl.digest());
        prop_assert_eq!(identity.to_hex().len(), 64);

        let mut signed = SignedManifest::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());

        // Mutating manifest_version after signing must invalidate the signature.
        signed.declaration.manifest_version = manifest_version.saturating_add(1);
        prop_assert!(signed.verify_signature().is_err());

        // ContractVersion compatibility depends strictly on major version.
        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
    }

    /// `cap_notice` enforces policy honesty line, fail-closed `uncomputable_notice`,
    /// and `apply_choice` load-bearing refusal semantics.
    #[test]
    fn prop_cap_notice_policy_uncomputable_and_apply_choice(
        grant_on_use in any::<bool>(),
        deny_unknown in any::<bool>(),
        choice_idx in 0u8..3,
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "deny" };
        let expected_line = if grant_on_use {
            Some(GRANT_ON_USE_HONESTY_LINE)
        } else {
            None
        };
        prop_assert_eq!(honesty_line_for_policy(policy), expected_line);

        let notice = uncomputable_notice("world-test", policy);
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.grant_on_use, grant_on_use);
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert!(notice.client_side[0].deniable);
        prop_assert!(notice.client_side[0].load_bearing);

        let new_set = BTreeSet::from(["unknown".to_owned(), "records.read".to_owned()]);
        let mut denied = BTreeSet::new();
        if deny_unknown {
            denied.insert("unknown");
        }
        let choice = match choice_idx {
            0 => NoticeChoice::DontConnect,
            1 => NoticeChoice::ConnectOnce,
            _ => NoticeChoice::ConnectAndRemember,
        };
        let applied = apply_choice(choice, &notice, &new_set, &denied);
        match choice {
            NoticeChoice::DontConnect => {
                prop_assert!(!applied.connects);
                prop_assert!(applied.remembered.is_none());
                prop_assert!(!applied.load_bearing_refusal);
            }
            NoticeChoice::ConnectOnce => {
                if deny_unknown {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.remembered.is_none());
                    prop_assert!(applied.load_bearing_refusal);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert!(applied.remembered.is_none());
                    prop_assert!(!applied.load_bearing_refusal);
                }
            }
            NoticeChoice::ConnectAndRemember => {
                if deny_unknown {
                    prop_assert!(!applied.connects);
                    prop_assert!(applied.remembered.is_none());
                    prop_assert!(applied.load_bearing_refusal);
                } else {
                    prop_assert!(applied.connects);
                    prop_assert_eq!(applied.remembered, Some(new_set));
                    prop_assert!(!applied.load_bearing_refusal);
                }
            }
        }
    }

    /// `shared_review` preserves `SharedOp` surface/item projections, rejects non-agent
    /// actors in `SharedEditQueue::offer`, and keeps static catalog projection live.
    #[test]
    fn prop_shared_review_op_projections_and_non_agent_rejection(
        item_id in 1u64..10_000,
        ttl_secs in 1u64..3_600,
        op_idx in 0u8..4,
    ) {
        let op = match op_idx {
            0 => SharedOp::Create {
                board: "tasks".to_owned(),
                draft: ItemDraft {
                    title: "audit".to_owned(),
                    description: String::new(),
                    priority: Priority::Normal,
                    blocked_by: BTreeSet::new(),
                    artifacts: Vec::new(),
                },
            },
            1 => SharedOp::Move {
                board: "tasks".to_owned(),
                item: item_id,
                to: "done".to_owned(),
                seen_version: 1,
            },
            2 => SharedOp::Edit {
                document: "spec".to_owned(),
                edit: EditOp::Replace {
                    text: "v2".to_owned(),
                },
                decided_against: 0,
            },
            _ => SharedOp::Review {
                document: "spec".to_owned(),
                review: ReviewState::Approved,
                reviewed_revision: 1,
            },
        };

        match op_idx {
            0 => {
                prop_assert_eq!(op.surface(), SurfaceId::Board("tasks".to_owned()));
                prop_assert_eq!(op.item(), None);
            }
            1 => {
                prop_assert_eq!(op.surface(), SurfaceId::Board("tasks".to_owned()));
                prop_assert_eq!(op.item(), Some(item_id));
            }
            _ => {
                prop_assert_eq!(op.surface(), SurfaceId::Document("spec".to_owned()));
                prop_assert_eq!(op.item(), None);
            }
        }

        let mut queue = SharedEditQueue::new(ttl_secs);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        let surfaces = WorkSurfaces::new("world");
        let roles = RoleRegistry::new("world");
        let owner = SurfaceActor::Owner { label: "owner-1".to_owned() };
        prop_assert_eq!(
            queue.offer(&surfaces, &roles, "owner-1", &owner, op, 100),
            Err(OfferRefusal::NotAnAgent)
        );
        prop_assert_eq!(
            SURFACE_ACT_CHARGE,
            Quota {
                frames: 0,
                tool_calls: 1,
                program_invocations: 0,
            }
        );
    }
}

#[test]
fn static_catalog_projects_all_production_entries_as_live_host_attested() {
    let prod = PROVIDER_REGISTRY;
    let mut reg = DeclarationRegistry::new();
    let digests = reg.load_static_catalog(&prod);
    assert_eq!(digests.len(), prod.entries().len());
    for digest in &digests {
        let rec = reg.fetch_by_digest(digest);
        assert!(rec.is_some());
        if let Some(record) = rec {
            assert_eq!(record.provenance, Provenance::HostAttested);
            assert_eq!(record.state, LifecycleState::Live);
        }
    }
}
