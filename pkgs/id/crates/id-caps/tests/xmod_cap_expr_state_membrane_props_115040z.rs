//! Cross-module property-based tests for `cap_expr`, `cap_state`,
//! and `membrane` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome, OptionalClause,
    evaluate_requirements,
};
use id_caps::cap_state::{CAP_STATE_KIND, CAP_STATE_VERSION, CapStateEvent, first_reason};
use id_caps::membrane::{Boundary, HandleId, Membrane};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn eval_caps(required: &[&str], optional: &[(&str, &str)], offered: &[&str]) -> EvalOutcome {
    let doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(required.iter().map(|c| CapExpr::atom(*c)).collect()),
        optional: optional
            .iter()
            .map(|(id, cap)| OptionalClause {
                id: (*id).to_owned(),
                expr: CapExpr::atom(*cap),
                degrade_note: Some(format!("degraded:{id}")),
            })
            .collect(),
    };
    let offers = CapOfferSet::from_names(offered.iter().copied());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:rel-115040z",
    };
    evaluate_requirements(&doc, &ctx)
}

proptest! {
    #[test]
    fn prop_cap_state_event_json_roundtrip_and_outcome_counts(
        include_chat in any::<bool>(),
        offer_opt in any::<bool>(),
    ) {
        let mut req = vec!["world.info", "records.read"];
        if include_chat {
            req.push("chat.say");
        }
        let mut offered = req.clone();
        if offer_opt {
            offered.push("time.tick");
        }
        let outcome = eval_caps(&req, &[("opt-tick", "time.tick")], &offered);
        let event = CapStateEvent::from_outcome(&outcome).expect("satisfied outcome builds event");

        prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
        prop_assert_eq!(event.version, CAP_STATE_VERSION);
        prop_assert_eq!(event.optional_count(), 1);
        prop_assert_eq!(event.optional_granted("opt-tick"), offer_opt);
        prop_assert_eq!(event.optional_degrade_note("opt-tick"), if offer_opt { None } else { Some("degraded:opt-tick") });

        for cap in &req {
            prop_assert!(event.cap_granted(cap));
        }

        let json = event.to_json().expect("event serializes to json");
        let parsed = CapStateEvent::from_json(&json).expect("event round-trips from json");
        prop_assert_eq!(parsed, event);
    }

    #[test]
    fn prop_cap_state_rejects_unsatisfied_and_malformed_json(
        garbage in "[a-z0-9 ]{0,24}",
    ) {
        // Required cap not offered -> Unsatisfied -> CapStateEvent::from_outcome returns None.
        let outcome = eval_caps(&["world.info", "chat.say"], &[], &["world.info"]);
        prop_assert!(CapStateEvent::from_outcome(&outcome).is_none());
        if let EvalOutcome::Unsatisfied { shortfall } = &outcome {
            prop_assert!(first_reason(shortfall).is_some());
        } else {
            prop_assert!(false, "expected Unsatisfied outcome");
        }

        // Plain non-JSON garbage must be rejected.
        prop_assert!(CapStateEvent::from_json(&garbage).is_err());
    }

    #[test]
    fn prop_membrane_transitive_revocation_and_depth_invariants(
        b1 in arb_boundary(),
        b2 in arb_boundary(),
        extra_children in 0_usize..5_usize,
    ) {
        let mut m = Membrane::new();
        prop_assert!(m.is_empty());

        let root_a = m.grant("world.info");
        let root_b = m.grant("records.read");
        prop_assert!(m.is_root(root_a));
        prop_assert_eq!(m.parent(root_a), None);
        prop_assert_eq!(m.depth(root_a), Some(0));

        let child = m.derive(root_a, b1, "world.info").expect("derive from live root");
        prop_assert!(!m.is_root(child));
        prop_assert_eq!(m.parent(child), Some(root_a));
        prop_assert_eq!(m.depth(child), Some(1));
        prop_assert_eq!(m.boundary(child), Some(b1));

        let mut grandchildren = Vec::new();
        for _ in 0..extra_children {
            let gc = m.derive(child, b2, "world.info").expect("derive from live child");
            prop_assert_eq!(m.depth(gc), Some(2));
            grandchildren.push(gc);
        }

        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());

        // Revoking child invalidates child + all grandchildren, leaving root_a and root_b live.
        let revoked = m.revoke(child).expect("revoke live child");
        prop_assert_eq!(revoked.len(), 1 + extra_children);
        prop_assert!(revoked.contains(&child));
        for gc in &grandchildren {
            prop_assert!(revoked.contains(gc));
            prop_assert!(!m.is_live(*gc));
            prop_assert!(m.check(*gc).is_err());
        }
        prop_assert!(m.is_live(root_a));
        prop_assert!(m.is_live(root_b));
        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());

        // Deriving from a revoked handle must fail closed.
        prop_assert!(m.derive(child, b2, "world.info").is_err());
    }

    #[test]
    fn prop_membrane_unknown_handle_and_idempotent_revoke(
        unknown_raw in 100_u64..10_000_u64,
    ) {
        let mut m = Membrane::new();
        let unknown = HandleId(unknown_raw);
        prop_assert!(!m.is_live(unknown));
        prop_assert!(m.check(unknown).is_err());
        prop_assert!(m.revoke(unknown).is_err());

        let root = m.grant("chat.say");
        let first = m.revoke(root).expect("first revoke succeeds");
        prop_assert_eq!(first.len(), 1);
        let revoked_after_first = m.revoked_count();

        // Second revoke is idempotent and returns an empty set.
        let second = m.revoke(root).expect("second revoke is idempotent");
        prop_assert!(second.is_empty());
        prop_assert_eq!(m.revoked_count(), revoked_after_first);
    }

    #[test]
    fn prop_xmod_cap_expr_state_drives_membrane_grants_and_revocation(
        include_chat in any::<bool>(),
        boundary in arb_boundary(),
    ) {
        let mut req = vec!["world.info", "records.read"];
        if include_chat {
            req.push("chat.say");
        }
        let outcome = eval_caps(&req, &[], &req);
        let state = CapStateEvent::from_outcome(&outcome).expect("satisfied state");

        let mut membrane = Membrane::new();
        let mut roots = Vec::new();
        for cap_name in state.granted.keys() {
            let root = membrane.grant(cap_name);
            let child = membrane
                .derive(root, boundary, cap_name)
                .expect("derive for granted cap");
            prop_assert_eq!(membrane.capability(root), Some(cap_name.as_str()));
            prop_assert_eq!(membrane.capability(child), Some(cap_name.as_str()));
            roots.push((root, child));
        }

        prop_assert_eq!(roots.len(), state.granted_count());
        prop_assert_eq!(membrane.live_count(), roots.len() * 2);

        // Revoking the first root invalidates only its pair; siblings stay live.
        let (first_root, first_child) = roots[0];
        let revoked = membrane.revoke(first_root).expect("revoke first root");
        prop_assert_eq!(revoked.len(), 2);
        prop_assert!(!membrane.is_live(first_child));
        for &(other_root, other_child) in &roots[1..] {
            prop_assert!(membrane.is_live(other_root));
            prop_assert!(membrane.is_live(other_child));
        }
    }
}
