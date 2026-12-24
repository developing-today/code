//! Property-based tests for `roc_cap_req`, `portal`, and `governance`.
//!
//! Producer batch `20261223-150625z` (Refs #4403, Refs #25105).

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::governance::GovernanceScopes;
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result,
};
use id_caps::world_caps::PurityLevel;
use proptest::prelude::*;

fn req_doc(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: vec![],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn roc_cap_req_order_independence_and_pure_empty_omission(
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
        reverse_order in any::<bool>(),
        duplicate_first in any::<bool>(),
    ) {
        let empty = req_doc(&[]);
        prop_assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure).ok(), Some(String::new()));
        prop_assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure).ok(), Some(String::new()));
        prop_assert_eq!(compose_capability_declarations(&empty, PurityLevel::L1Pure).ok(), Some(None));
        prop_assert!(generate_cap_req(&empty, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(compose_capability_declarations(&empty, PurityLevel::L5FetchImpure).is_err());

        let mut canonical = Vec::new();
        if include_time {
            canonical.push("time.now");
        }
        if include_rand {
            canonical.push("random.u64");
        }
        if canonical.is_empty() {
            return Ok(());
        }

        let mut variant = canonical.clone();
        if reverse_order {
            variant.reverse();
        }
        if duplicate_first {
            variant.push(canonical[0]);
        }

        let doc_a = req_doc(&canonical);
        let doc_b = req_doc(&variant);
        let req_a = generate_cap_req(&doc_a, PurityLevel::UnscopedImpure);
        let req_b = generate_cap_req(&doc_b, PurityLevel::UnscopedImpure);
        let res_a = generate_cap_result(&doc_a, PurityLevel::UnscopedImpure);
        let res_b = generate_cap_result(&doc_b, PurityLevel::UnscopedImpure);
        prop_assert_eq!(req_a.as_ref().ok(), req_b.as_ref().ok());
        prop_assert_eq!(res_a.as_ref().ok(), res_b.as_ref().ok());

        let composed = compose_capability_declarations(&doc_b, PurityLevel::UnscopedImpure);
        prop_assert!(composed.is_ok());
        if let Ok(Some(decls)) = composed {
            prop_assert_eq!(Some(&decls.cap_req), req_a.as_ref().ok());
            prop_assert_eq!(Some(&decls.cap_result), res_a.as_ref().ok());
            prop_assert!(decls.cap_result.contains("Refused({ code : Str })"), "condition must hold");
        } else {
            prop_assert!(false, "non-empty scalar declaration must produce Some(decls)");
        }

        prop_assert!(generate_cap_req(&doc_a, PurityLevel::L1Pure).is_err());
    }

    #[test]
    fn portal_mutual_grant_precedence_and_audit_shapes(
        sender_state in 0u8..3u8,
        receiver_state in 0u8..3u8,
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 2048),
    ) {
        let from = "world-alpha";
        let to = "world-beta";
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        match sender_state {
            1 => sender.grant(to),
            2 => sender.restore_state(to, Some(PortalGrantState::Revoked)),
            _ => {}
        }
        match receiver_state {
            1 => receiver.grant(from),
            2 => receiver.restore_state(from, Some(PortalGrantState::Revoked)),
            _ => {}
        }

        let outcome = check_portal_message(&sender, &receiver, from, to, msg_bytes);
        match (sender_state, receiver_state) {
            (0, _) => prop_assert_eq!(
                outcome,
                Err(PortalRefusal::SenderNotGranted { peer: to.to_owned() })
            ),
            (2, _) => prop_assert_eq!(
                outcome,
                Err(PortalRefusal::SenderRevoked { peer: to.to_owned() })
            ),
            (1, 0) => prop_assert_eq!(
                outcome,
                Err(PortalRefusal::PeerNotGranted { peer: from.to_owned() })
            ),
            (1, 2) => prop_assert_eq!(
                outcome,
                Err(PortalRefusal::PeerRevoked { peer: from.to_owned() })
            ),
            (1, 1) if msg_bytes > MAX_PORTAL_MESSAGE_BYTES => prop_assert_eq!(
                outcome,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: msg_bytes,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            ),
            (1, 1) => {
                prop_assert_eq!(outcome, Ok(()));
                let send_audit = audit_for_send(from, to, msg_bytes);
                let deliver_audit = audit_for_deliver(from, to, msg_bytes);
                prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
                prop_assert_eq!(send_audit.outcome, "accepted");
                prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);
                prop_assert_eq!(deliver_audit.outcome, "accepted");
            }
            _ => {}
        }

        if let Err(refusal) = check_portal_message(&sender, &receiver, from, to, msg_bytes) {
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, from, to, msg_bytes);
            prop_assert_eq!(audit.outcome, "refused");
            prop_assert_eq!(
                audit.parameters.get("refusal").and_then(serde_json::Value::as_str),
                Some(refusal.code())
            );
        }
    }

    #[test]
    fn portal_rate_window_enforces_limit_and_resets_after_window(
        start_ms in 1u64..1_000_000_000u64,
        intra_offset in 0u64..PORTAL_RATE_WINDOW_MS,
        extra_refusals in 1u32..8u32,
    ) {
        let mut window = PortalRateWindow::new();
        for step in 0..PORTAL_RATE_LIMIT {
            let now = start_ms + (u64::from(step) % (PORTAL_RATE_WINDOW_MS - 1));
            prop_assert_eq!(window.admit(now), Ok(()));
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let same_window_ts = start_ms + intra_offset;
        for _ in 0..extra_refusals {
            prop_assert_eq!(
                window.admit(same_window_ts),
                Err(PortalRefusal::RateLimited {
                    limit: PORTAL_RATE_LIMIT,
                    window_ms: PORTAL_RATE_WINDOW_MS,
                })
            );
            prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        }

        let next_window_ts = start_ms.saturating_add(PORTAL_RATE_WINDOW_MS);
        prop_assert_eq!(window.admit(next_window_ts), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn governance_scopes_lattice_and_attenuation_invariants(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
    ) {
        let recognized = GovernanceScopes::all_recognized().bits();
        prop_assert_eq!(
            GovernanceScopes::from_bits(raw_a).is_some(),
            (raw_a & !recognized) == 0
        );
        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert!(!GovernanceScopes::MODERATION.is_successor());

        let Some(a) = GovernanceScopes::from_bits(raw_a & recognized) else {
            prop_assert!(false, "masked bits must be recognized");
            return Ok(());
        };
        let Some(b) = GovernanceScopes::from_bits(raw_b & recognized) else {
            prop_assert!(false, "masked bits must be recognized");
            return Ok(());
        };

        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.implied(), a);

        let attenuated = a.attenuate(b);
        if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
            prop_assert_eq!(attenuated, Some(b));
            if !a.is_successor() {
                prop_assert!(!b.is_successor());
            }
        } else {
            prop_assert_eq!(attenuated, None);
        }
    }
}
