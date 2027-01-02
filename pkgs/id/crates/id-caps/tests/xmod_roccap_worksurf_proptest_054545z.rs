//! Cross-module property-based tests for `roc_cap_req` and `work_surfaces`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T05:45:45Z
//! - Timestamp (America/Chicago): 2026-12-24T23:45:45-06:00
//! - Seed: `Gemini|2026-12-25T05:45:45Z|2026-12-24T23:45:45-06:00`
//! - Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, DocumentPermissions, EditOp,
    ItemDraft, MAX_DESCRIPTION_BYTES, MAX_TITLE_BYTES, Priority, ReviewState, SurfaceActor,
    SurfaceError, SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn registered_cap_name() -> impl Strategy<Value = CapName> {
    let caps: Vec<CapName> = PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .filter_map(|name| CapName::parse(name).ok())
        .collect();
    prop::sample::select(caps)
}

fn surface_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn roc_tag_names_are_non_empty_and_distinct_between_request_and_result(
        cap in registered_cap_name(),
    ) {
        let req_tag = request_tag_name(cap);
        let res_tag = result_tag_name(cap);
        prop_assert!(!req_tag.is_empty());
        prop_assert!(!res_tag.is_empty());
        prop_assert_ne!(&req_tag, &res_tag);
    }

    #[test]
    fn compose_capability_declarations_is_consistent_with_individual_generators(
        caps in prop::collection::btree_set(registered_cap_name(), 1..4),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(
                caps.iter().map(|c| CapExpr::atom(c.as_str())).collect(),
            ),
            optional: Vec::new(),
        };

        // L1Pure worlds with empty requirements compose to None.
        let empty_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: Vec::new(),
        };
        let pure_composed = compose_capability_declarations(&empty_doc, PurityLevel::L1Pure);
        prop_assert!(matches!(pure_composed, Ok(None)));

        // At L5FetchImpure, if individual generators succeed, compose matches them verbatim.
        let req_res = generate_cap_req(&doc, PurityLevel::L5FetchImpure);
        let res_res = generate_cap_result(&doc, PurityLevel::L5FetchImpure);
        let comp = compose_capability_declarations(&doc, PurityLevel::L5FetchImpure);
        if let (Ok(req_src), Ok(res_src)) = (req_res, res_res) {
            prop_assert!(comp.is_ok());
            if let Ok(Some(decls)) = comp {
                prop_assert_eq!(&decls.cap_req, &req_src);
                prop_assert_eq!(&decls.cap_result, &res_src);
                for cap in &caps {
                    prop_assert!(decls.has_request_tag(*cap));
                    prop_assert!(decls.has_result_tag(*cap));
                }
            }
        }
    }

    #[test]
    fn board_item_lifecycle_enforces_byte_bounds_and_claim_leases(
        board_name in surface_name(),
        title in "[a-zA-Z0-9 ]{1,60}".prop_filter("title must not be blank", |s| !s.trim().is_empty()),
        desc in "[a-zA-Z0-9 ]{0,120}",
        t0 in 1_000u64..100_000u64,
        lease_delta in 1u64..600u64,
    ) {
        let mut ws = WorkSurfaces::new("world-proptest");
        let reg = RoleRegistry::new("world-proptest");
        let owner = SurfaceActor::owner("alice");

        let mut def = BoardDefinition::starter(&board_name);
        def.claim_lease_secs = lease_delta;
        let def_res = ws.define_board(&owner, def, t0);
        prop_assert!(def_res.is_ok());

        // Oversized title or description must be rejected with BadInput.
        let oversized_title = ItemDraft {
            title: "x".repeat(MAX_TITLE_BYTES + 1),
            description: String::new(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        prop_assert_eq!(
            ws.create_item(&reg, &owner, &board_name, oversized_title, t0 + 1),
            Err(SurfaceError::BadInput)
        );

        let oversized_desc = ItemDraft {
            title: "valid".to_owned(),
            description: "y".repeat(MAX_DESCRIPTION_BYTES + 1),
            priority: Priority::High,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        prop_assert_eq!(
            ws.create_item(&reg, &owner, &board_name, oversized_desc, t0 + 2),
            Err(SurfaceError::BadInput)
        );

        // Valid item creation, claim, lease expiration, and monotonic revision.
        let draft = ItemDraft {
            title,
            description: desc,
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let created = ws.create_item(&reg, &owner, &board_name, draft, t0 + 3);
        prop_assert!(created.is_ok());
        if let Ok(item_id) = created {
            let rev_before = ws.revision();
            let claim_res = ws.claim(&reg, &owner, &board_name, item_id, 1, t0 + 4);
            prop_assert!(claim_res.is_ok());
            prop_assert!(ws.revision() > rev_before);

            // Before lease expiry, no claims expire.
            let none_expired = ws.expire_claims(t0 + 4 + lease_delta - 1);
            prop_assert!(none_expired.is_empty());

            // At or after lease expiry, the claimed item expires.
            let expired = ws.expire_claims(t0 + 4 + lease_delta);
            prop_assert_eq!(expired, vec![(board_name, item_id)]);
        }
    }

    #[test]
    fn document_conflict_models_and_catch_up_preserve_history(
        doc_name in surface_name(),
        chunk1 in "[a-z0-9 ]{1,40}",
        chunk2 in "[a-z0-9 ]{1,40}",
        t0 in 1_000u64..50_000u64,
    ) {
        let mut ws = WorkSurfaces::with_retention("world-doc", 16);
        let reg = RoleRegistry::new("world-doc");
        let owner = SurfaceActor::owner("alice");

        let def = DocumentDefinition {
            name: doc_name.clone(),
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
        prop_assert!(ws.define_document(&owner, def, t0).is_ok());

        // Replace is forbidden on AppendOnly documents.
        prop_assert_eq!(
            ws.edit_document(
                &reg,
                &owner,
                &doc_name,
                EditOp::Replace { text: chunk1.clone() },
                0,
                t0 + 1,
            ),
            Err(SurfaceError::WrongModel)
        );

        // Append succeeds and advances revision monotonically.
        let r1 = ws.edit_document(
            &reg,
            &owner,
            &doc_name,
            EditOp::Append { text: chunk1.clone() },
            0,
            t0 + 2,
        );
        prop_assert_eq!(r1, Ok(1));

        let r2 = ws.edit_document(
            &reg,
            &owner,
            &doc_name,
            EditOp::Append { text: chunk2.clone() },
            1,
            t0 + 3,
        );
        prop_assert_eq!(r2, Ok(2));

        // Review transition and historical read-back.
        let rev_res = ws.review_document(&reg, &owner, &doc_name, ReviewState::InReview, 2, t0 + 4);
        prop_assert!(rev_res.is_ok());

        let at_1 = ws.document_at(&reg, &owner, &doc_name, 1, t0 + 5);
        prop_assert_eq!(at_1, Ok(chunk1.clone()));

        let view = ws.document(&reg, &owner, &doc_name, t0 + 6);
        prop_assert!(view.is_ok());
        if let Ok(v) = view {
            prop_assert_eq!(v.content, format!("{chunk1}{chunk2}"));
            prop_assert_eq!(v.revision, 2);
            prop_assert_eq!(v.review, ReviewState::InReview);
            prop_assert_eq!(v.history.len(), 2);
        }

        // Catch-up from revision 0 returns Diffs or Snapshot current through ws.revision().
        let catch = ws.catch_up(&reg, &owner, &SurfaceId::Document(doc_name), 0, t0 + 7);
        prop_assert!(catch.is_ok());
        if let Ok(c) = catch {
            match c {
                CatchUp::Diffs { through, changes } => {
                    prop_assert_eq!(through, ws.revision());
                    prop_assert!(!changes.is_empty());
                }
                CatchUp::Snapshot { through, .. } => {
                    prop_assert_eq!(through, ws.revision());
                }
            }
        }
    }
}
