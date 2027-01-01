//! Pass-2 property-based tests for `id_caps::shared_review` (`Refs #10053`, `Refs #6302`).
//!
//! Covers `SharedOp` accessors and tagged serde, strict `#[serde(deny_unknown_fields)]`
//! enforcement across `SharedEditRequest`, `SharedEditResolution`, `SurfacePermissionEdit`,
//! `SurfaceRefusalDigest`, `SurfaceSpend`, and `UnpaidCharge`, `SurfaceSpend::from_audit`
//! attribution/conservation invariants (agent acts, owner-approved acts, refused/host acts),
//! `SurfaceRefusalDigest::render`, `requesting_agents`, `SharedEditQueue` fail-closed guards,
//! and `OfferRefusal` / `DecideError` machine codes.
//!
//! Refs #10053, Refs #6302, Refs #8302, Refs #10049, Refs #10050.

use std::collections::BTreeSet;

use id_caps::mcp_policy::Quota;
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, NOT_PERMITTED, OfferRefusal, SURFACE_ACT_CHARGE, SharedDecision,
    SharedEditQueue, SharedEditRequest, SharedEditResolution, SharedOp, SurfacePermissionEdit,
    SurfaceRefusalDigest, SurfaceSpend, UnpaidCharge, requesting_agents,
};
use id_caps::work_surfaces::{
    EVENT_DOCUMENT_EDIT, EVENT_DOCUMENT_REVIEW, EVENT_ITEM_CREATE, EVENT_ITEM_MOVE, EditOp,
    ItemDraft, Priority, ReviewState, SurfaceActor, SurfaceEvent, SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_hex_agent() -> impl Strategy<Value = String> {
    "[0-9a-f]{12,16}"
}

fn arb_review_state() -> impl Strategy<Value = ReviewState> {
    prop_oneof![
        Just(ReviewState::Draft),
        Just(ReviewState::InReview),
        Just(ReviewState::ChangesRequested),
        Just(ReviewState::Approved),
    ]
}

fn arb_shared_op() -> impl Strategy<Value = SharedOp> {
    prop_oneof![
        (arb_ident(), arb_ident()).prop_map(|(board, title)| SharedOp::Create {
            board,
            draft: ItemDraft {
                title,
                description: String::new(),
                priority: Priority::default(),
                blocked_by: BTreeSet::new(),
                artifacts: Vec::new(),
            },
        }),
        (arb_ident(), 1u64..=1_000u64, arb_ident(), 0u64..=100u64).prop_map(
            |(board, item, to, seen_version)| SharedOp::Move {
                board,
                item,
                to,
                seen_version,
            }
        ),
        (arb_ident(), arb_ident(), 0u64..=100u64, any::<bool>()).prop_map(
            |(document, text, decided_against, is_append)| SharedOp::Edit {
                document,
                edit: if is_append {
                    EditOp::Append { text }
                } else {
                    EditOp::Replace { text }
                },
                decided_against,
            }
        ),
        (arb_ident(), arb_review_state(), 0u64..=100u64).prop_map(
            |(document, review, reviewed_revision)| SharedOp::Review {
                document,
                review,
                reviewed_revision,
            }
        ),
    ]
}

fn arb_surface_id() -> impl Strategy<Value = SurfaceId> {
    prop_oneof![
        arb_ident().prop_map(SurfaceId::Board),
        arb_ident().prop_map(SurfaceId::Document),
    ]
}

fn assert_rejects_unknown_field<T>(value: &T, extra_key: &str) -> Result<(), TestCaseError>
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let encoded = serde_json::to_value(value);
    prop_assert!(encoded.is_ok());
    if let Ok(mut json_val) = encoded {
        let rt: Result<T, _> = serde_json::from_value(json_val.clone());
        prop_assert!(rt.is_ok());
        if let Ok(decoded) = rt {
            prop_assert_eq!(&decoded, value);
        }
        if let Some(obj) = json_val.as_object_mut()
            && !obj.contains_key(extra_key)
        {
            obj.insert(extra_key.to_owned(), serde_json::json!("unexpected"));
            let rejected: Result<T, _> = serde_json::from_value(json_val);
            prop_assert!(rejected.is_err());
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_shared_op_accessors_and_serde_roundtrip(op in arb_shared_op()) {
        match &op {
            SharedOp::Create { board, .. } => {
                prop_assert_eq!(op.event_kind(), EVENT_ITEM_CREATE);
                prop_assert_eq!(op.surface(), SurfaceId::Board(board.clone()));
                prop_assert_eq!(op.item(), None);
            }
            SharedOp::Move { board, item, .. } => {
                prop_assert_eq!(op.event_kind(), EVENT_ITEM_MOVE);
                prop_assert_eq!(op.surface(), SurfaceId::Board(board.clone()));
                prop_assert_eq!(op.item(), Some(*item));
            }
            SharedOp::Edit { document, .. } => {
                prop_assert_eq!(op.event_kind(), EVENT_DOCUMENT_EDIT);
                prop_assert_eq!(op.surface(), SurfaceId::Document(document.clone()));
                prop_assert_eq!(op.item(), None);
            }
            SharedOp::Review { document, .. } => {
                prop_assert_eq!(op.event_kind(), EVENT_DOCUMENT_REVIEW);
                prop_assert_eq!(op.surface(), SurfaceId::Document(document.clone()));
                prop_assert_eq!(op.item(), None);
            }
        }

        let json_res = serde_json::to_value(&op);
        prop_assert!(json_res.is_ok());
        if let Ok(val) = json_res {
            let decoded: Result<SharedOp, _> = serde_json::from_value(val);
            prop_assert_eq!(decoded.ok(), Some(op));
        }
    }

    #[test]
    fn prop_strict_serde_deny_unknown_fields_on_shared_review_records(
        id in 1u64..=10_000u64,
        agent in arb_hex_agent(),
        role in arb_ident(),
        owner in arb_ident(),
        op in arb_shared_op(),
        surface in arb_surface_id(),
        held_at in 0u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
        extra_key in "zzz_[a-z]{3,10}",
    ) {
        let req = SharedEditRequest {
            id,
            agent: agent.clone(),
            role: role.clone(),
            owner: owner.clone(),
            op: op.clone(),
            refused_index: 0,
            held_at,
            expires_at: held_at + ttl,
        };
        assert_rejects_unknown_field(&req, &extra_key)?;

        let res = SharedEditResolution {
            request_id: id,
            agent: agent.clone(),
            role: role.clone(),
            kind: op.event_kind().to_owned(),
            surface: surface.clone(),
            decision: SharedDecision::Approved {
                executed: true,
                outcome: String::from("executed"),
            },
            by: Some(owner),
            at: held_at + 1,
            executed_index: Some(1),
        };
        assert_rejects_unknown_field(&res, &extra_key)?;

        let perm_edit = SurfacePermissionEdit {
            surface: surface.clone(),
            role: role.clone(),
            permission: String::from("edit"),
        };
        assert_rejects_unknown_field(&perm_edit, &extra_key)?;

        let digest = SurfaceRefusalDigest {
            agent: agent.clone(),
            role,
            kind: String::from(EVENT_DOCUMENT_EDIT),
            surface,
            code: String::from("not_permitted"),
            count: 3,
            first_at: held_at,
            last_at: held_at + 10,
            fix: Some(perm_edit),
        };
        assert_rejects_unknown_field(&digest, &extra_key)?;

        let unpaid = UnpaidCharge {
            index: 0,
            agent,
            reason: String::from("no_ledger"),
        };
        assert_rejects_unknown_field(&unpaid, &extra_key)?;

        let spend = SurfaceSpend::default();
        assert_rejects_unknown_field(&spend, &extra_key)?;
    }

    #[test]
    fn prop_surface_spend_from_audit_attribution_and_conservation(
        agent_a in arb_hex_agent(),
        agent_b in arb_hex_agent(),
        role_a in arb_ident(),
        role_b in arb_ident(),
        calls_per_act in 1u64..=10u64,
        event_specs in prop::collection::vec((0u8..5u8, 0u64..=10_000u64), 0..=16),
    ) {
        let mut events = Vec::new();
        let mut resolutions = Vec::new();

        for (idx, (kind_code, ts)) in event_specs.iter().enumerate() {
            let (actor, outcome) = match kind_code {
                0 => (format!("agent:{agent_a}/{role_a}"), String::from("executed")),
                1 => (format!("agent:{agent_b}/{role_b}"), String::from("executed")),
                2 => (format!("agent:{agent_a}/{role_a}"), String::from(NOT_PERMITTED)),
                3 => {
                    // Owner act executing an approved above-ceiling request for agent_b/role_b.
                    resolutions.push(SharedEditResolution {
                        request_id: (idx as u64) + 1,
                        agent: agent_b.clone(),
                        role: role_b.clone(),
                        kind: String::from(EVENT_DOCUMENT_EDIT),
                        surface: SurfaceId::Document(String::from("spec")),
                        decision: SharedDecision::Approved {
                            executed: true,
                            outcome: String::from("executed"),
                        },
                        by: Some(String::from("alice")),
                        at: *ts,
                        executed_index: Some(idx),
                    });
                    (String::from("owner:alice"), String::from("executed"))
                }
                _ => (String::from("host"), String::from("executed")),
            };

            events.push(SurfaceEvent {
                kind: String::from(EVENT_DOCUMENT_EDIT),
                world: String::from("w1"),
                surface: SurfaceId::Document(String::from("spec")),
                item: None,
                actor,
                outcome,
                at: *ts,
            });
        }

        let per_act = Quota {
            frames: 0,
            tool_calls: calls_per_act,
            program_invocations: 0,
        };
        let spend = SurfaceSpend::from_audit(&events, &resolutions, per_act);

        // Conservation: total charged events * per_act == sum(by_agent) == sum(by_role).
        let expected_charged_count = event_specs
            .iter()
            .filter(|(k, _)| matches!(k, 0 | 1 | 3))
            .count();
        prop_assert_eq!(spend.charged.len(), expected_charged_count);

        let sum_agents: u64 = spend.by_agent.values().map(|q| q.tool_calls).sum();
        let sum_roles: u64 = spend.by_role.values().map(|q| q.tool_calls).sum();
        let expected_calls = (expected_charged_count as u64) * calls_per_act;
        prop_assert_eq!(sum_agents, expected_calls);
        prop_assert_eq!(sum_roles, expected_calls);

        // Owner and host are never billed.
        prop_assert_eq!(spend.agent("alice"), Quota::default());
        prop_assert_eq!(spend.agent("owner:alice"), Quota::default());
        prop_assert_eq!(spend.agent("host"), Quota::default());

        // requesting_agents matches the set of resolution agents.
        let req_agents = requesting_agents(&resolutions);
        if resolutions.is_empty() {
            prop_assert!(req_agents.is_empty());
        } else {
            prop_assert!(req_agents.contains(&agent_b));
            prop_assert_eq!(req_agents.len(), 1);
        }
    }

    #[test]
    fn prop_surface_refusal_digest_render_contract(
        agent in arb_hex_agent(),
        role in arb_ident(),
        surface in arb_surface_id(),
        count in 1u64..=100u64,
        with_fix in any::<bool>(),
    ) {
        let fix = with_fix.then(|| SurfacePermissionEdit {
            surface: surface.clone(),
            role: role.clone(),
            permission: String::from("edit"),
        });
        let digest = SurfaceRefusalDigest {
            agent: agent.clone(),
            role: role.clone(),
            kind: String::from(EVENT_DOCUMENT_EDIT),
            surface,
            code: String::from("not_permitted"),
            count,
            first_at: 10,
            last_at: 20,
            fix,
        };
        let rendered = digest.render();
        let short: String = agent.chars().take(8).collect();
        prop_assert!(rendered.contains(&short));
        prop_assert!(rendered.contains(&role));
        prop_assert!(rendered.contains(&count.to_string()));
        if with_fix {
            prop_assert!(rendered.contains("a role edit fixes it:"));
        } else {
            prop_assert!(rendered.contains("no role edit fixes this"));
        }
    }

    #[test]
    fn prop_shared_edit_queue_guards_non_agent_and_unknown_role(
        owner in arb_ident(),
        agent in arb_hex_agent(),
        role in arb_ident(),
        op in arb_shared_op(),
        now in 0u64..=100_000u64,
    ) {
        let surfaces = WorkSurfaces::new("w1");
        let registry = RoleRegistry::new("w1");
        let mut queue = SharedEditQueue::default();

        let owner_actor = SurfaceActor::owner(&owner);
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, &owner, &owner_actor, op.clone(), now),
            Err(OfferRefusal::NotAnAgent)
        );

        let agent_actor = SurfaceActor::Agent { agent, role };
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, &owner, &agent_actor, op, now),
            Err(OfferRefusal::QueueingOff)
        );

        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.expire(now).is_empty());
        prop_assert_eq!(queue.deny(1, &owner, now), Err(DecideError::NotPending));
    }
}

#[test]
fn offer_refusal_decide_error_codes_and_default_charge_contract() {
    let offer_codes = [
        OfferRefusal::NotAnAgent.code(),
        OfferRefusal::QueueingOff.code(),
        OfferRefusal::NotACeilingRefusal.code(),
        OfferRefusal::AlreadyHeld { request_id: 1 }.code(),
    ];
    let offer_set: BTreeSet<&str> = offer_codes.into_iter().collect();
    assert_eq!(offer_set.len(), offer_codes.len());
    for code in offer_set {
        assert!(!code.is_empty());
        assert!(code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    let decide_codes = [
        DecideError::NotPending.code(),
        DecideError::Expired.code(),
        DecideError::NotOwner {
            owner: String::from("alice"),
        }
        .code(),
    ];
    let decide_set: BTreeSet<&str> = decide_codes.into_iter().collect();
    assert_eq!(decide_set.len(), decide_codes.len());
    for code in decide_set {
        assert!(!code.is_empty());
        assert!(code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }

    assert_eq!(
        SURFACE_ACT_CHARGE,
        Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        }
    );
}
