//! Property-based tests for `work_surfaces`, `mcp_policy`, and `cap_profile`.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::AgentId;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapProfile};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditOutcome, CapabilityCeiling, CeilingLeg, PolicyOutcome, PolicySession, Quota, RateLimit,
    RefusalKind, RoleGrant,
};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, DocumentPermissions, EditOp,
    ItemDraft, ReviewState, SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;
use serde_json::json;

fn make_grant(world: &str, tools: &[&str], budget: Quota) -> RoleGrant {
    RoleGrant {
        agent_key: [3_u8; 32],
        agent_label: "tester".to_owned(),
        owner: "owner".to_owned(),
        world: world.to_owned(),
        capability_ref: "cap-ref-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: tools.iter().map(|s| (*s).to_owned()).collect(),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::from(["door".to_owned()]),
            program_allowlist: BTreeSet::from(["calc".to_owned()]),
        },
        role: "worker".to_owned(),
        quota_class: QuotaClass {
            budget,
            replenishment: None,
        },
        rate_limits: Vec::<RateLimit>::new(),
    }
}

proptest! {
    #[test]
    fn work_surfaces_board_claim_expiry_and_owner_gate(
        title in "[a-zA-Z0-9 _-]{1,40}",
        lease_secs in 1_u64..300,
        t0 in 100_u64..10_000,
        elapsed in 0_u64..600,
    ) {
        // Production create_item refuses blank titles (BadInput).
        prop_assume!(!title.trim().is_empty());
        let mut surfaces = WorkSurfaces::with_retention("world-ws", 2);
        let registry = RoleRegistry::new("world-ws");
        let owner = SurfaceActor::owner("owner-1");
        let agent = SurfaceActor::agent(AgentId([9_u8; 32]), "participant");

        let mut def = BoardDefinition::starter("sprint");
        def.claim_lease_secs = lease_secs;

        // Non-owner cannot define a board.
        prop_assert_eq!(
            surfaces.define_board(&agent, def.clone(), t0),
            Err(SurfaceError::NotPermitted)
        );
        prop_assert_eq!(surfaces.define_board(&owner, def, t0), Ok(1));

        let created = surfaces.create_item(
            &registry,
            &owner,
            "sprint",
            ItemDraft {
                title,
                ..ItemDraft::default()
            },
            t0 + 1,
        );
        prop_assert_eq!(created, Ok(1));

        // Wrong version is rejected as Stale.
        prop_assert!(matches!(
            surfaces.claim(&registry, &owner, "sprint", 1, 999, t0 + 2),
            Err(SurfaceError::Stale { seen: 999, current: 1, .. })
        ), "expected t0");

        let claimed = surfaces.claim(&registry, &owner, "sprint", 1, 1, t0 + 2);
        prop_assert!(claimed.is_ok());
        if let Ok(claim) = claimed {
            prop_assert_eq!(claim.expires_at, (t0 + 2).saturating_add(lease_secs));
            let check_at = (t0 + 2).saturating_add(elapsed);
            let expired = surfaces.expire_claims(check_at);
            if check_at >= claim.expires_at {
                prop_assert_eq!(expired, vec![("sprint".to_owned(), 1)]);
            } else {
                prop_assert!(expired.is_empty());
            }
        }
    }

    #[test]
    fn work_surfaces_document_append_only_history_and_catch_up(
        chunks in prop::collection::vec("[a-z0-9]{1,12}", 1..5),
    ) {
        let mut surfaces = WorkSurfaces::with_retention("world-doc", 2);
        let registry = RoleRegistry::new("world-doc");
        let owner = SurfaceActor::owner("owner-1");

        let def = DocumentDefinition {
            name: "notes".to_owned(),
            conflict_model: ConflictModel::AppendOnly,
            roles: BTreeMap::from([(
                "editor".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert_eq!(surfaces.define_document(&owner, def, 1), Ok(1));

        // Append-only rejects Replace.
        prop_assert_eq!(
            surfaces.edit_document(
                &registry,
                &owner,
                "notes",
                EditOp::Replace { text: "overwrite".to_owned() },
                0,
                2,
            ),
            Err(SurfaceError::WrongModel)
        );

        let mut expected = String::new();
        for (idx, chunk) in chunks.iter().enumerate() {
            let rev = idx as u64;
            let res = surfaces.edit_document(
                &registry,
                &owner,
                "notes",
                EditOp::Append { text: chunk.clone() },
                rev,
                10 + rev,
            );
            prop_assert_eq!(res, Ok(rev + 1));
            expected.push_str(chunk);
            prop_assert_eq!(
                surfaces.document_at(&registry, &owner, "notes", rev + 1, 20 + rev),
                Ok(expected.clone())
            );
        }

        let current_rev = chunks.len() as u64;
        prop_assert_eq!(
            surfaces.document_at(&registry, &owner, "notes", current_rev + 1, 100),
            Err(SurfaceError::BadInput)
        );
        prop_assert_eq!(
            surfaces.review_document(&registry, &owner, "notes", ReviewState::Approved, current_rev, 101),
            Ok(())
        );

        // With retention=2 and >= 3 total changes, catch_up(since=0) falls back to Snapshot.
        let sid = SurfaceId::Document("notes".to_owned());
        let catch = surfaces.catch_up(&registry, &owner, &sid, 0, 102);
        prop_assert!(matches!(catch, Ok(CatchUp::Snapshot { .. })), "expected Ok");
        let head = surfaces.revision();
        let catch_head = surfaces.catch_up(&registry, &owner, &sid, head, 103);
        prop_assert!(matches!(catch_head, Ok(CatchUp::Diffs { ref changes, .. }) if changes.is_empty()), "expected Ok");
    }

    #[test]
    fn mcp_policy_ceiling_leg_display_from_detail_roundtrip(
        name in "[a-z][a-z0-9._-]{0,20}",
        variant in 0_u8..6,
    ) {
        let leg = match variant {
            0 => CeilingLeg::Tool(name),
            1 => CeilingLeg::World(name),
            2 => CeilingLeg::ObjectClass(name),
            3 => CeilingLeg::ClassNotEstablished,
            4 => CeilingLeg::Program(name),
            _ => CeilingLeg::NoProgram,
        };
        let rendered = leg.to_string();
        prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
    }

    #[test]
    fn mcp_policy_session_audit_integrity_and_ceiling_refresh(
        key_seed in any::<u8>(),
        world_suffix in "[a-z0-9]{1,8}",
    ) {
        let world = format!("w-{world_suffix}");
        let defs = v1_tool_definitions();
        let bridge_res = BridgeSession::start(&defs);
        prop_assert!(bridge_res.is_ok());
        let Ok(bridge) = bridge_res else {
            return Ok(());
        };
        let host_key = SigningKey::from_bytes(&[key_seed; 32]);
        let grant = make_grant(
            &world,
            &["world.join"],
            Quota {
                frames: 5,
                tool_calls: 5,
                program_invocations: 5,
            },
        );
        let mut session = PolicySession::new(grant, bridge, host_key, 100);

        // Refreshing with a ceiling that omits the session's world must fail.
        let bad_ceiling = CapabilityCeiling {
            worlds: BTreeSet::from(["other-world".to_owned()]),
            ..CapabilityCeiling::default()
        };
        let refresh_err = session.refresh_ceiling(bad_ceiling);
        prop_assert!(matches!(refresh_err, Err(ref r) if r.kind == RefusalKind::Ceiling));

        // Disallowed tool is refused by ceiling and audited.
        let refused = session.act("chat.post", &json!({"text": "hi"}), 101);
        prop_assert!(matches!(refused, PolicyOutcome::Refused(ref r) if r.kind == RefusalKind::Ceiling));

        // Allowed join executes.
        let joined = session.act("world.join", &json!({"world": world, "capability": "guest"}), 102);
        prop_assert!(matches!(joined, PolicyOutcome::Executed(_)));

        // world.leave is never refused by ceiling/quota.
        let left = session.act("world.leave", &json!({}), 103);
        prop_assert!(matches!(left, PolicyOutcome::Executed(_)));

        // Audit chain verifies and summary totals match event counts.
        prop_assert_eq!(session.verify_audit(), Ok(()));
        let summary = session.owner_summary(104);
        prop_assert_eq!(summary.actions, session.audit_events().len() as u64);
        prop_assert_eq!(summary.executed + summary.refusals, summary.actions);
        prop_assert_eq!(AuditOutcome::Executed.refusal_code(), None);
        prop_assert_eq!(AuditOutcome::RefusedParked.refusal_code(), Some("parked"));
    }

    #[test]
    fn cap_profile_roundtrip_and_unknown_rejection(
        unknown in "no_such_cap_[a-z0-9]{2,12}",
        opt_id in "[a-z][a-z0-9_-]{1,10}",
        use_prefer in any::<bool>(),
    ) {
        prop_assert_eq!(
            CapName::parse(&unknown),
            Err(CapProfileError::UnknownCapability { name: unknown.clone() })
        );

        let known_req = if use_prefer {
            CapExpr::Prefer(vec![
                CapExpr::atom_with_params("layout.self", BTreeMap::new()),
                CapExpr::atom_with_params("kv.get", BTreeMap::new()),
            ])
        } else {
            CapExpr::AllOf(vec![
                CapExpr::atom_with_params("layout.self", BTreeMap::new()),
                CapExpr::AnyOf(vec![
                    CapExpr::atom_with_params("http.fetch", BTreeMap::new()),
                    CapExpr::atom_with_params("kv.get", BTreeMap::new()),
                ]),
            ])
        };

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: known_req,
            optional: vec![OptionalClause {
                id: opt_id,
                expr: CapExpr::atom_with_params("http.fetch", BTreeMap::new()),
                degrade_note: Some("offline mode".to_owned()),
            }],
        };

        let typed = TypedCapProfile::from_doc(&doc);
        prop_assert!(typed.is_ok());
        if let Ok(profile) = typed {
            prop_assert_eq!(profile.to_doc(), doc);
            let names: BTreeSet<&str> = profile.names().into_iter().map(CapName::as_str).collect();
            prop_assert!(names.contains("layout.self"));
            prop_assert!(names.contains("kv.get"));
            prop_assert!(names.contains("http.fetch"));
        }
    }
}
