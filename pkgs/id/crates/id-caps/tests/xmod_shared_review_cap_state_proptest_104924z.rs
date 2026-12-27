//! Cross-module property-based tests for `shared_review` and `cap_state`
//! (#4403, #25105).
//!
//! Covers:
//! - `SharedEditQueue` offer/dedup/owner-only decision/TTL expiry invariants
//! - `SharedEditQueue::approve` one-shot execution and resolution recording
//! - `surface_refusal_digests` threshold filtering and permission-fix hints
//! - `CapStateEvent::from_outcome` and canonical JSON round-trip invariants
//! - `CapStateEvent::from_json` kind/version validation errors
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause, ShortfallReason,
    evaluate_requirements,
};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, OfferRefusal, SharedDecision, SharedEditQueue, SharedOp, surface_refusal_digests,
};
use id_caps::work_surfaces::{BoardDefinition, ItemDraft, SurfaceActor, SurfaceId, WorkSurfaces};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn setup_review_world(agent_byte: u8) -> (RoleRegistry, WorkSurfaces, SurfaceActor) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    let agent = AgentId([agent_byte; 32]);
    let grant = registry.grant("archivist-editor", agent, OWNER, T0);
    assert!(grant.decision.is_ok());

    let mut surfaces = WorkSurfaces::new(WORLD);
    let owner_actor = SurfaceActor::owner(OWNER);
    surfaces
        .define_board(&owner_actor, BoardDefinition::starter(BOARD), T0)
        .unwrap();

    let actor = SurfaceActor::agent(agent, "archivist-editor");
    (registry, surfaces, actor)
}

fn make_draft(title: &str) -> ItemDraft {
    ItemDraft {
        title: title.to_owned(),
        ..ItemDraft::default()
    }
}

proptest! {
    #[test]
    fn prop_shared_edit_queue_offer_dedup_and_ttl_expiry(
        agent_byte in 1u8..=200u8,
        ttl in 1u64..=3600u64,
        dt in 0u64..=7200u64,
    ) {
        let (registry, mut surfaces, actor) = setup_review_world(agent_byte);
        let draft = make_draft("queued item");
        let err = surfaces.create_item(&registry, &actor, BOARD, draft.clone(), T0);
        prop_assert!(err.is_err());

        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft,
        };
        let mut queue = SharedEditQueue::new(ttl);
        let req_id = queue
            .offer(&surfaces, &registry, OWNER, &actor, op.clone(), T0)
            .unwrap();
        prop_assert_eq!(req_id, 1);
        prop_assert_eq!(queue.pending().len(), 1);
        prop_assert_eq!(queue.pending()[0].expires_at, T0.saturating_add(ttl));

        // Duplicate offer of the same refusal index is rejected.
        let dup = queue.offer(&surfaces, &registry, OWNER, &actor, op, T0);
        prop_assert_eq!(dup, Err(OfferRefusal::AlreadyHeld { request_id: req_id }));

        // Non-owner cannot deny before expiry.
        if dt < ttl {
            let not_owner = queue.deny(req_id, "not-the-owner", T0.saturating_add(dt));
            prop_assert_eq!(
                not_owner,
                Err(DecideError::NotOwner {
                    owner: OWNER.to_owned(),
                })
            );
        }

        // Expiry triggers iff now >= expires_at.
        let now = T0.saturating_add(dt);
        let expired_ids = queue.expire(now);
        if dt >= ttl {
            prop_assert_eq!(expired_ids, vec![req_id]);
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert_eq!(&queue.resolutions()[0].decision, &SharedDecision::Expired);
            prop_assert_eq!(&queue.resolutions()[0].by, &None);
        } else {
            prop_assert!(expired_ids.is_empty());
            prop_assert_eq!(queue.pending().len(), 1);
        }
    }

    #[test]
    fn prop_shared_edit_queue_approve_is_one_shot(
        agent_byte in 1u8..=200u8,
        ttl in 10u64..=3600u64,
        offset in 0u64..10u64,
    ) {
        let (registry, mut surfaces, actor) = setup_review_world(agent_byte);
        let draft = make_draft("approved item");
        let refused = surfaces.create_item(&registry, &actor, BOARD, draft.clone(), T0);
        prop_assert!(refused.is_err());

        let mut queue = SharedEditQueue::new(ttl);
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft,
        };
        let req_id = queue
            .offer(&surfaces, &registry, OWNER, &actor, op, T0)
            .unwrap();

        let decide_at = T0.saturating_add(offset);
        let outcome = queue
            .approve(req_id, OWNER, &mut surfaces, &registry, decide_at)
            .unwrap();
        prop_assert!(outcome.is_ok());
        prop_assert!(queue.pending().is_empty());
        prop_assert_eq!(queue.resolutions().len(), 1);
        let res = &queue.resolutions()[0];
        prop_assert_eq!(res.request_id, req_id);
        prop_assert_eq!(res.by.as_deref(), Some(OWNER));
        prop_assert!(res.executed_index.is_some());
        prop_assert_eq!(
            &res.decision,
            &SharedDecision::Approved {
                executed: true,
                outcome: "executed".to_owned(),
            }
        );

        // Re-approving the already-decided request fails with NotPending.
        let second = queue.approve(req_id, OWNER, &mut surfaces, &registry, decide_at);
        prop_assert_eq!(second, Err(DecideError::NotPending));
    }

    #[test]
    fn prop_surface_refusal_digests_respect_role_threshold(
        agent_byte in 1u8..=200u8,
        attempts in 1u64..=10u64,
    ) {
        let (registry, mut surfaces, actor) = setup_review_world(agent_byte);
        for step in 0..attempts {
            let _ = surfaces.create_item(
                &registry,
                &actor,
                BOARD,
                make_draft("blocked"),
                T0.saturating_add(step),
            );
        }

        let digests = surface_refusal_digests(surfaces.events(), &registry, T0);
        // Starter `archivist-editor` digests every 5 refusals.
        if attempts < 5 {
            prop_assert!(digests.is_empty());
        } else {
            prop_assert_eq!(digests.len(), 1);
            let digest = &digests[0];
            prop_assert_eq!(digest.count, attempts);
            prop_assert_eq!(digest.first_at, T0);
            prop_assert_eq!(digest.last_at, T0.saturating_add(attempts - 1));
            prop_assert_eq!(&digest.surface, &SurfaceId::Board(BOARD.to_owned()));
            prop_assert!(digest.fix.is_some());
            let rendered = digest.render();
            prop_assert!(rendered.contains("archivist-editor"));
            prop_assert!(rendered.contains(&attempts.to_string()));
        }
    }

    #[test]
    fn prop_cap_state_event_roundtrip_and_optional_matrix(
        offer_fs in any::<bool>(),
        deny_fs in any::<bool>(),
        offer_client in any::<bool>(),
        deny_client in any::<bool>(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("http.fetch"),
            optional: vec![
                OptionalClause {
                    id: "opt-fs".to_owned(),
                    expr: CapExpr::atom("fs.sandbox.write"),
                    degrade_note: Some("Falls back to ephemeral memory.".to_owned()),
                },
                OptionalClause {
                    id: "opt-client".to_owned(),
                    expr: CapExpr::atom("client.file.read"),
                    degrade_note: Some("Local file picker disabled.".to_owned()),
                },
            ],
        };

        let mut offered: Vec<&str> = vec!["http.fetch"];
        if offer_fs {
            offered.push("fs.sandbox.write");
        }
        if offer_client {
            offered.push("client.file.read");
        }
        let offer_set = CapOfferSet::from_names(offered);

        let mut user_denied = BTreeSet::new();
        if deny_fs {
            user_denied.insert("fs.sandbox.write".to_owned());
        }
        if deny_client {
            user_denied.insert("client.file.read".to_owned());
        }

        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offer_set,
            client_offers: &offer_set,
            user_denied: &user_denied,
            release_digest: "sha256:xmod-shared-review-cap-state",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        prop_assert!(outcome.is_satisfied());

        let event = CapStateEvent::from_outcome(&outcome).unwrap();
        prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
        prop_assert_eq!(event.version, CAP_STATE_VERSION);
        prop_assert!(event.cap_granted("http.fetch"));
        prop_assert_eq!(event.optional_count(), 2);

        let expect_fs = offer_fs && !deny_fs;
        let expect_client = offer_client && !deny_client;
        prop_assert_eq!(event.optional_granted("opt-fs"), expect_fs);
        prop_assert_eq!(event.cap_granted("fs.sandbox.write"), expect_fs);
        prop_assert_eq!(event.optional_granted("opt-client"), expect_client);
        prop_assert_eq!(event.cap_granted("client.file.read"), expect_client);

        let expected_granted_count = 1 + usize::from(expect_fs) + usize::from(expect_client);
        prop_assert_eq!(event.granted_count(), expected_granted_count);

        if expect_fs {
            prop_assert_eq!(event.optional_reason("opt-fs"), None);
            prop_assert_eq!(event.optional_degrade_note("opt-fs"), None);
        } else {
            let expected_reason = if deny_fs {
                ShortfallReason::DeniedByUser
            } else {
                ShortfallReason::NotOfferedByHost
            };
            prop_assert_eq!(event.optional_reason("opt-fs"), Some(expected_reason));
            prop_assert_eq!(
                event.optional_degrade_note("opt-fs"),
                Some("Falls back to ephemeral memory.")
            );
        }

        // Canonical JSON round-trip is exact.
        let json = event.to_json().unwrap();
        let parsed = CapStateEvent::from_json(&json).unwrap();
        prop_assert_eq!(parsed, event);
    }

    #[test]
    fn prop_cap_state_from_json_rejects_bad_kind_and_version(
        bad_version in 2u32..=100u32,
        bad_kind in "[a-z]{3,12}",
    ) {
        prop_assume!(bad_kind != CAP_STATE_KIND);
        let base = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };

        let mut wrong_kind = base.clone();
        wrong_kind.kind = bad_kind.clone();
        let kind_json = wrong_kind.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&kind_json),
            Err(CapStateError::WrongKind(ref k)) if k == &bad_kind
        ));

        let mut wrong_ver = base;
        wrong_ver.version = bad_version;
        let ver_json = wrong_ver.to_json().unwrap();
        prop_assert!(matches!(
            CapStateEvent::from_json(&ver_json),
            Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
        ));
    }
}
