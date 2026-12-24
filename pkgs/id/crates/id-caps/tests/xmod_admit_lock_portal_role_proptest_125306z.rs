//! Cross-module property-based tests for `admission_lock`, `portal`,
//! and `role_config` (run `20261224-125306z`).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, NoLocks, Verb, decode_key_hex, evaluate, scope_by_name,
    validate_lock,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrants,
    PortalRateWindow, PortalRefusal, check_portal_message,
};
use id_caps::role_config::{RoleRegistry, starter_roles};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `admission_lock`: `Verb` name round-trip, `decode_key_hex` exact 64-hex
    /// parsing, `Not(Scope(..))` refusal (`NegatedPresentedFact`), and `AllOf`/`AnyOf`
    /// evaluation over `AdmissionFacts`.
    #[test]
    fn prop_admission_lock_verb_key_and_evaluation(
        verb_idx in 0usize..Verb::ALL.len(),
        key_bytes in any::<[u8; 32]>(),
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
    ) {
        let verb = Verb::ALL[verb_idx];
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(scope_by_name("join").is_some());

        let hex: String = key_bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert_eq!(decode_key_hex(&hex), Some(key_bytes));
        prop_assert_eq!(decode_key_hex(&hex[..62]), None);

        // Negating a presented scope atom is refused by validate_lock.
        let bad_not = LockExpr::Not(Box::new(LockExpr::Scope("join".to_owned())));
        prop_assert_eq!(validate_lock(&bad_not), Err(LockError::NegatedPresentedFact));

        // AllOf([Role("builder"), Not(Tag("muted"))]) admits iff has_role && !has_tag.
        let lock = LockExpr::AllOf(vec![
            LockExpr::Role("builder".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        ]);
        prop_assert!(validate_lock(&lock).is_ok());

        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert("builder".to_owned());
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert("muted".to_owned());
        }
        let facts = AdmissionFacts {
            agent: key_bytes,
            roles,
            tags,
            ..AdmissionFacts::default()
        };
        let decision = evaluate(&lock, &facts, &NoLocks);
        prop_assert_eq!(decision.admitted, has_role && !has_tag);
    }

    /// `portal`: mutual grant enforcement precedes size checks, revocation blocks
    /// delivery, and `PortalRateWindow` enforces `PORTAL_RATE_LIMIT` per window.
    #[test]
    fn prop_portal_mutual_grant_size_and_rate_window(
        sender_granted in any::<bool>(),
        receiver_granted in any::<bool>(),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 64),
        start_ms in 10_000u64..1_000_000,
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();
        if sender_granted {
            sender.grant("world-b");
        }
        if receiver_granted {
            receiver.grant("world-a");
        }
        let res = check_portal_message(&sender, &receiver, "world-a", "world-b", msg_bytes);
        if !sender_granted {
            prop_assert!(matches!(res, Err(PortalRefusal::SenderNotGranted { .. })), "expected Err");
        } else if !receiver_granted {
            prop_assert!(matches!(res, Err(PortalRefusal::PeerNotGranted { .. })), "expected Err");
        } else if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
            prop_assert!(matches!(res, Err(PortalRefusal::MessageTooLarge { .. })), "expected Err");
        } else {
            prop_assert!(res.is_ok());
        }

        // Revoking sender grant produces SenderRevoked.
        if sender_granted {
            prop_assert!(sender.revoke("world-b"));
            prop_assert!(!sender.allows("world-b"));
            prop_assert!(matches!(
                check_portal_message(&sender, &receiver, "world-a", "world-b", 16),
                Err(PortalRefusal::SenderRevoked { .. })
            ), "expected Err");
        }

        // Rate window admits exactly PORTAL_RATE_LIMIT messages within one window,
        // refuses the next, and admits again after PORTAL_RATE_WINDOW_MS elapses.
        let mut win = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(win.admit(start_ms).is_ok());
        }
        prop_assert_eq!(win.admitted(), PORTAL_RATE_LIMIT);
        prop_assert!(matches!(
            win.admit(start_ms),
            Err(PortalRefusal::RateLimited { .. })
        ), "expected Err");
        prop_assert!(win.admit(start_ms + PORTAL_RATE_WINDOW_MS).is_ok());
    }

    /// `role_config`: all starter roles validate cleanly, install into `RoleRegistry`,
    /// and support grant -> list -> revoke with monotonic audit events.
    #[test]
    fn prop_role_config_starters_grant_and_revoke(
        key_byte in any::<u8>(),
        now in 1_000u64..500_000,
    ) {
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for def in &starters {
            prop_assert!(def.validate().is_ok());
        }

        let mut reg = RoleRegistry::new("world-roles");
        let outcomes = reg.install_starters("owner-1", now);
        prop_assert_eq!(outcomes.len(), starters.len());
        prop_assert_eq!(reg.records().len(), starters.len());

        let first_role = starters[0].name.clone();
        let agent = [key_byte; 32];
        prop_assert!(reg.grant(&first_role, AgentId(agent), "owner-1", now + 1).decision.is_ok());
        prop_assert_eq!(reg.list_grants().len(), 1);
        prop_assert!(reg.revoke(&first_role, AgentId(agent), "owner-1", now + 2).decision.is_ok());
        prop_assert!(reg.list_grants().is_empty());
        prop_assert!(reg.events().len() >= starters.len() + 2);
    }
}
