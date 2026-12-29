//! Property-based tests for `shared_review` and `roc_cap_req` (`073328z`).
//!
//! Refs #4403, Refs #25105.

use proptest::prelude::*;

use id_caps::agent_delegation::AgentId;
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedDecision, SharedEditQueue, SharedOp,
    SpendCharger, SurfaceSpend, surface_refusal_digests,
};
use id_caps::work_surfaces::{
    BoardDefinition, ItemDraft, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::PurityLevel;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const T0: u64 = 1_800_000_000;

fn setup_review() -> (RoleRegistry, WorkSurfaces) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let _ = registry.grant("archivist-editor", AgentId([3u8; 32]), "owner", T0);
    let _ = registry.grant("observer", AgentId([5u8; 32]), "owner", T0);
    let mut surfaces = WorkSurfaces::new(WORLD);
    let _ = surfaces.define_board(&SurfaceActor::owner("owner"), BoardDefinition::starter(BOARD), T0);
    (registry, surfaces)
}

fn scalar_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SharedEditQueue::offer` saturates `expires_at` without overflow, rejects duplicate
    /// offers of the same refusal index, and enforces `NotOwner` before approval when unexpired.
    #[test]
    fn shared_edit_queue_offer_dedup_and_ttl_saturation(
        now in (T0..=u64::MAX - 10),
        ttl in (1u64..=u64::MAX),
        title in "[a-z][a-z0-9 _-]{0,24}",
    ) {
        let (registry, mut surfaces) = setup_review();
        let archivist = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        let draft = ItemDraft {
            title,
            ..ItemDraft::default()
        };
        let create_res = surfaces.create_item(&registry, &archivist, BOARD, draft.clone(), now);
        prop_assert!(create_res.is_err());

        let mut queue = SharedEditQueue::new(ttl);
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft,
        };
        let id = match queue.offer(&surfaces, &registry, "owner", &archivist, op.clone(), now) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected offer err: {err:?}"))),
        };
        prop_assert_eq!(id, 1);

        // Offering the exact same refusal index a second time must fail with AlreadyHeld.
        let dup = queue.offer(&surfaces, &registry, "owner", &archivist, op, now);
        prop_assert_eq!(dup, Err(OfferRefusal::AlreadyHeld { request_id: 1 }));

        // Verify saturating expiry and non-owner refusal while strictly before expires_at.
        let pending = queue.pending();
        prop_assert_eq!(pending.len(), 1);
        let expected_expiry = now.saturating_add(ttl);
        prop_assert_eq!(pending[0].expires_at, expected_expiry);

        if now < expected_expiry {
            let bad = queue.deny(id, "not-owner", now);
            prop_assert_eq!(
                bad,
                Err(DecideError::NotOwner {
                    owner: "owner".to_owned()
                })
            );
            // Still pending after non-owner refusal.
            prop_assert_eq!(queue.pending().len(), 1);
        }
    }

    /// `SharedEditQueue::expire` resolves due requests at `now >= expires_at` as `Expired`
    /// and never leaves them pending.
    #[test]
    fn shared_edit_queue_expiry_and_observer_queueing_off(
        ttl in 1u64..=10_000u64,
        delta in 0u64..=20_000u64,
    ) {
        let (registry, mut surfaces) = setup_review();
        let observer = SurfaceActor::agent(AgentId([5u8; 32]), "observer");
        let archivist = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");

        // Observer has queueing off -> OfferRefusal::QueueingOff.
        let obs_draft = ItemDraft {
            title: "obs".to_owned(),
            ..ItemDraft::default()
        };
        let _ = surfaces.create_item(&registry, &observer, BOARD, obs_draft.clone(), T0);
        let mut queue = SharedEditQueue::new(ttl);
        let obs_offer = queue.offer(
            &surfaces,
            &registry,
            "owner",
            &observer,
            SharedOp::Create {
                board: BOARD.to_owned(),
                draft: obs_draft,
            },
            T0,
        );
        prop_assert_eq!(obs_offer, Err(OfferRefusal::QueueingOff));

        // Archivist has queueing on -> hold then test expire boundary.
        let arch_draft = ItemDraft {
            title: "arch".to_owned(),
            ..ItemDraft::default()
        };
        let _ = surfaces.create_item(&registry, &archivist, BOARD, arch_draft.clone(), T0);
        let id = match queue.offer(
            &surfaces,
            &registry,
            "owner",
            &archivist,
            SharedOp::Create {
                board: BOARD.to_owned(),
                draft: arch_draft,
            },
            T0,
        ) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("offer failed: {err:?}"))),
        };

        let check_at = T0.saturating_add(delta);
        let expired = queue.expire(check_at);
        if delta >= ttl {
            prop_assert_eq!(expired, vec![id]);
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(queue.resolutions().len(), 1);
            prop_assert_eq!(queue.resolutions()[0].decision, SharedDecision::Expired);
        } else {
            prop_assert!(expired.is_empty());
            prop_assert_eq!(queue.pending().len(), 1);
        }
    }

    /// `SpendCharger` cursor advances monotonically and `SurfaceSpend::from_audit`
    /// attributes zero spend to refused acts.
    #[test]
    fn shared_review_refusals_charge_zero_and_digest_threshold(refusal_count in 1usize..=8usize) {
        let (registry, mut surfaces) = setup_review();
        let archivist = SurfaceActor::agent(AgentId([3u8; 32]), "archivist-editor");
        for i in 0..refusal_count {
            let draft = ItemDraft {
                title: format!("item-{i}"),
                ..ItemDraft::default()
            };
            let _ = surfaces.create_item(
                &registry,
                &archivist,
                BOARD,
                draft,
                T0.saturating_add(i as u64),
            );
        }

        let spend = SurfaceSpend::from_audit(surfaces.events(), &[], SURFACE_ACT_CHARGE);
        prop_assert!(spend.by_agent.is_empty());
        prop_assert!(spend.by_role.is_empty());
        prop_assert!(spend.charged.is_empty());

        let mut charger = SpendCharger::new();
        let mut ledgers = std::collections::BTreeMap::new();
        let unpaid = charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, T0 + 100);
        prop_assert!(unpaid.is_empty());
        prop_assert_eq!(charger.cursor(), surfaces.events().len());

        // Archivist-editor digests every 5 refusals in starter roles.
        let digests = surface_refusal_digests(surfaces.events(), &registry, T0);
        if refusal_count >= 5 {
            prop_assert_eq!(digests.len(), 1);
            prop_assert_eq!(digests[0].count, refusal_count as u64);
            prop_assert!(digests[0].fix.is_some());
        } else {
            prop_assert!(digests.is_empty());
        }
    }

    /// `roc_cap_req` generation is order-independent over scalar request capabilities
    /// and preserves injective hex tags + explicit `Refused` constructor.
    #[test]
    fn roc_cap_req_order_independence_and_tag_injectivity(
        use_time in any::<bool>(),
        use_random in any::<bool>(),
        reverse in any::<bool>(),
    ) {
        let mut caps = Vec::new();
        if use_time {
            caps.push("time.now");
        }
        if use_random {
            caps.push("random.u64");
        }
        let mut alt = caps.clone();
        if reverse {
            alt.reverse();
        }
        let doc_a = scalar_doc(&caps);
        let doc_b = scalar_doc(&alt);

        if caps.is_empty() {
            // Pure empty profile omits capability declarations; impure empty fails closed.
            let pure = compose_capability_declarations(&doc_a, PurityLevel::L1Pure);
            prop_assert!(matches!(pure, Ok(None)));
            prop_assert!(compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure).is_err());
            prop_assert!(generate_cap_req(&doc_a, PurityLevel::UnscopedImpure).is_err());
            prop_assert!(generate_cap_result(&doc_a, PurityLevel::UnscopedImpure).is_err());
        } else {
            // Pure platform must reject impure request capabilities.
            prop_assert!(compose_capability_declarations(&doc_a, PurityLevel::L1Pure).is_err());

            let pair_a = match compose_capability_declarations(&doc_a, PurityLevel::UnscopedImpure) {
                Ok(Some(pair)) => pair,
                other => return Err(TestCaseError::fail(format!("unexpected compose: {other:?}"))),
            };
            let pair_b = match compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure) {
                Ok(Some(pair)) => pair,
                other => return Err(TestCaseError::fail(format!("unexpected compose: {other:?}"))),
            };
            prop_assert_eq!(&pair_a, &pair_b);
            prop_assert!(pair_a.cap_result.contains("Refused({ code : Str })"));

            for cap_str in &caps {
                if let Ok(cap) = CapName::parse(cap_str) {
                    prop_assert!(pair_a.has_request_tag(cap));
                    prop_assert!(pair_a.has_result_tag(cap));
                    prop_assert!(request_tag_name(cap).starts_with("Req"));
                    prop_assert!(result_tag_name(cap).starts_with("Got"));
                }
            }
        }
    }
}
