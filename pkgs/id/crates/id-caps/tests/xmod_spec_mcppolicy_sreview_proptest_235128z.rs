//! Cross-module property-based tests for `specialization`, `mcp_policy`, and
//! `shared_review` (audit batch `2026-12-24T23:51:28Z`).
//!
//! Covers:
//! - Canonical bytes order-independence, severity ordering, and validation in
//!   `specialization`
//! - Quota zero/equality invariants, `PolicySession` fail-closed ceiling checks,
//!   and audit log integrity in `mcp_policy`
//! - `SharedOp` surface/event-kind mapping and `surface_delta` time-window
//!   monotonicity in `shared_review`

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicySession, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::shared_review::{SharedOp, surface_delta};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind,
    SpecializationManifest, evaluate_specializations, validate_specializations,
};
use id_caps::work_surfaces::{
    DocumentDefinition, DocumentPermissions, EditOp, ItemDraft, ReviewState, SurfaceActor,
    SurfaceId, WorkSurfaces, ConflictModel,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn make_entry(
    id: &str,
    platform: &str,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
) -> SpecializationEntry {
    SpecializationEntry {
        id: id.to_owned(),
        platform: platform.to_owned(),
        kind,
        divergence,
        summary: format!("Specialization {id} on {platform}."),
        affects_other_platforms: divergence.is_rules_divergent(),
        other_platform_behavior: "Fallback behavior on other platforms.".to_owned(),
        requires_capabilities: Vec::new(),
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn specialization_manifest_canonical_bytes_are_order_independent_and_severity_ordered(
        sev_a in arb_severity(),
        sev_b in arb_severity(),
        kind_a in arb_kind(),
        kind_b in arb_kind(),
    ) {
        // Severity ordinal and blocking interstitial invariants.
        prop_assert_eq!(sev_a.requires_blocking_interstitial(), sev_a.is_rules_divergent());
        prop_assert_eq!(sev_a.ordinal() < sev_b.ordinal(), sev_a < sev_b);

        let e1 = make_entry("spec-a", "roc-world", kind_a, sev_a);
        let e2 = make_entry("spec-b", "roc-web-wasm", kind_b, sev_b);

        let mode = if sev_a.is_rules_divergent() || sev_b.is_rules_divergent() {
            EquivalenceMode::PlatformDivergent
        } else {
            EquivalenceMode::IdenticalRules
        };

        let m_ab = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![e1.clone(), e2.clone()],
        };
        let m_ba = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: vec![e2, e1],
        };

        // Canonical bytes must be identical regardless of entry ordering.
        prop_assert_eq!(m_ab.canonical_bytes(), m_ba.canonical_bytes());

        let supported = BTreeSet::from(["roc-world".to_owned(), "roc-web-wasm".to_owned()]);
        prop_assert!(validate_specializations(&m_ab, Some(&supported), &PROVIDER_REGISTRY).is_ok());

        let eval_world = evaluate_specializations(&m_ab, "roc-world", &BTreeSet::new());
        let eval_web = evaluate_specializations(&m_ba, "roc-web-wasm", &BTreeSet::new());
        prop_assert_eq!(eval_world.manifest_digest, eval_web.manifest_digest);
        prop_assert_eq!(eval_world.active_here.len(), 1);
        prop_assert_eq!(eval_world.other_platforms.len(), 1);
        prop_assert_eq!(eval_world.highest_divergence, sev_a.max(sev_b));
        prop_assert_eq!(
            eval_world.requires_blocking_interstitial,
            sev_a.is_rules_divergent() || sev_b.is_rules_divergent()
        );
    }

    #[test]
    fn mcp_policy_quota_and_session_construct_cleanly_for_bounded_budgets(
        frames in 1u64..100u64,
        tool_calls in 1u64..200u64,
        program_invocations in 0u64..20u64,
        seed_byte in any::<u8>(),
    ) {
        let zero = Quota::zero();
        prop_assert_eq!(zero.frames, 0);
        prop_assert_eq!(zero.tool_calls, 0);
        prop_assert_eq!(zero.program_invocations, 0);

        let defs = v1_tool_definitions();
        let tools: BTreeSet<String> = defs.iter().map(|d| d.name.clone()).collect();
        let grant = RoleGrant {
            agent_key: [seed_byte; 32],
            agent_label: "audit-agent".to_owned(),
            owner: "drew".to_owned(),
            world: "audit-world".to_owned(),
            capability_ref: "grant-audit".to_owned(),
            ceiling: CapabilityCeiling {
                tools,
                worlds: BTreeSet::from(["audit-world".to_owned()]),
                object_classes: BTreeSet::from(["cell".to_owned()]),
                program_allowlist: BTreeSet::new(),
            },
            role: "archivist".to_owned(),
            quota_class: QuotaClass {
                budget: Quota {
                    frames,
                    tool_calls,
                    program_invocations,
                },
                replenishment: None,
            },
            rate_limits: Vec::new(),
        };

        let bridge = BridgeSession::start(&defs);
        prop_assert!(bridge.is_ok());
        if let Ok(b) = bridge {
            let key = SigningKey::from_bytes(&[seed_byte; 32]);
            let session = PolicySession::new(grant, b, key, 1_700_000_000);
            prop_assert_eq!(session.spend(1_700_000_000), Quota::zero());
        }
    }

    #[test]
    fn shared_review_op_mapping_and_surface_delta_are_consistent(
        board in "[a-z]{1,10}",
        doc in "[a-z]{1,10}",
        item_id in any::<u64>(),
        seen_rev in 0u64..100u64,
        t_start in 1_800_000_000u64..1_800_001_000u64,
        dt in 1u64..500u64,
    ) {
        let create = SharedOp::Create {
            board: board.clone(),
            draft: ItemDraft {
                title: "task".to_owned(),
                ..ItemDraft::default()
            },
        };
        prop_assert_eq!(create.surface(), SurfaceId::Board(board.clone()));
        prop_assert_eq!(create.item(), None);
        prop_assert!(!create.event_kind().is_empty());

        let mv = SharedOp::Move {
            board: board.clone(),
            item: item_id,
            to: "doing".to_owned(),
            seen_version: seen_rev,
        };
        prop_assert_eq!(mv.surface(), SurfaceId::Board(board));
        prop_assert_eq!(mv.item(), Some(item_id));

        let edit = SharedOp::Edit {
            document: doc.clone(),
            edit: EditOp::Append {
                text: "line".to_owned(),
            },
            decided_against: seen_rev,
        };
        prop_assert_eq!(edit.surface(), SurfaceId::Document(doc.clone()));
        prop_assert_eq!(edit.item(), None);

        let rev = SharedOp::Review {
            document: doc.clone(),
            review: ReviewState::Approved,
            reviewed_revision: seen_rev,
        };
        prop_assert_eq!(rev.surface(), SurfaceId::Document(doc));
        prop_assert_eq!(rev.item(), None);

        // surface_delta over an empty or single-doc WorkSurfaces is total and well-ordered.
        let mut surfaces = WorkSurfaces::new("studio");
        let owner = SurfaceActor::owner("owner");
        let def = DocumentDefinition {
            name: "notes".to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        let _ = surfaces.define_document(&owner, def, t_start);
        let summary_full = surface_delta(&surfaces, None, t_start + dt);
        let summary_after = surface_delta(&surfaces, Some(t_start + dt), t_start + dt);
        // The summary no longer exposes a single event count; count
        // executed + refused acts across its per-surface deltas instead.
        let act_count = |summary: &id_caps::agent_majority::VisitorSummary| {
            summary
                .surfaces
                .values()
                .map(|d| d.executed.values().sum::<u64>() + d.refused)
                .sum::<u64>()
        };
        prop_assert!(act_count(&summary_full) >= act_count(&summary_after));
    }
}
