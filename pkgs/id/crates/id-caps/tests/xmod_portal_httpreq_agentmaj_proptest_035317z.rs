//! Cross-module property-based tests for `portal`, `http_request`,
//! and `agent_majority` (`20261225-035317z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:53:17Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:53:17-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:53:17Z|2026-12-24T21:53:17-06:00`

use id_caps::agent_majority::{
    ProfileStore, VisitorAct, VisitorError, Visitors, WorldProfile, starter_visitor_role,
};
use id_caps::http_request::{HttpMethod, SAFE_RESPONSE_HEADERS, filter_response_headers};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::role_config::RoleRegistry;
use proptest::prelude::*;

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_portal_mutual_grants_size_bounds_and_rate_window(
        msg_bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
        t0 in 1_000_u64..100_000_u64,
        grant_sender in any::<bool>(),
        grant_receiver in any::<bool>(),
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();
        if grant_sender {
            sender.grant("world-b");
            prop_assert_eq!(sender.state("world-b"), Some(PortalGrantState::Granted));
        }
        if grant_receiver {
            receiver.grant("world-a");
            prop_assert_eq!(receiver.state("world-a"), Some(PortalGrantState::Granted));
        }

        let verdict = check_portal_message(&sender, &receiver, "world-a", "world-b", msg_bytes);
        if !grant_sender {
            prop_assert!(matches!(verdict, Err(PortalRefusal::SenderNotGranted { .. })), "expected SenderNotGranted");
        } else if !grant_receiver {
            prop_assert!(matches!(verdict, Err(PortalRefusal::PeerNotGranted { .. })), "expected PeerNotGranted");
        } else if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
            prop_assert!(verdict.is_err());
        } else {
            prop_assert!(verdict.is_ok());
            let send_a = audit_for_send("world-a", "world-b", msg_bytes);
            let deliv_a = audit_for_deliver("world-a", "world-b", msg_bytes);
            prop_assert_eq!(send_a.action, PORTAL_SEND_ACTION);
            prop_assert_eq!(deliv_a.action, PORTAL_DELIVER_ACTION);
        }

        if let Err(ref refusal) = verdict {
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, refusal, "world-a", "world-b", msg_bytes);
            prop_assert_eq!(audit.outcome, "refused");
        }

        // Rate window admits exactly PORTAL_RATE_LIMIT messages, then refuses until window rolls.
        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(t0).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert!(matches!(
            window.admit(t0),
            Err(PortalRefusal::RateLimited { .. })
        ), "expected RateLimited");
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert!(window.admit(t0.saturating_add(PORTAL_RATE_WINDOW_MS)).is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn prop_http_method_parse_case_insensitivity_and_response_header_filtering(
        method in arb_http_method(),
        lowercase in any::<bool>(),
        safe_idx in 0_usize..SAFE_RESPONSE_HEADERS.len(),
        val in "[a-z0-9._/-]{1,24}",
    ) {
        let raw = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        let Ok(parsed) = HttpMethod::parse(&raw) else {
            prop_assert!(false, "canonical HTTP method must parse");
            return Ok(());
        };
        prop_assert_eq!(parsed, method);
        prop_assert_eq!(parsed.as_str(), method.as_str());

        // Safe response headers pass through; hop-by-hop / secret headers are stripped.
        let safe_name = SAFE_RESPONSE_HEADERS[safe_idx].to_owned();
        let input: Vec<(&str, &[u8])> = vec![
            (safe_name.as_str(), val.as_bytes()),
            ("set-cookie", b"session=secret"),
            ("transfer-encoding", b"chunked"),
        ];
        let filtered = filter_response_headers(input);
        prop_assert!(filtered.get(&safe_name) == Some(&val));
        prop_assert!(!filtered.keys().any(|k| k.eq_ignore_ascii_case("set-cookie")));
        prop_assert!(!filtered.keys().any(|k| k.eq_ignore_ascii_case("transfer-encoding")));
    }

    #[test]
    fn prop_agent_majority_owner_enforcement_and_visitor_lifecycle(
        human_byte in 1_u8..=250_u8,
        t0 in 100_u64..10_000_u64,
    ) {
        let mut registry = RoleRegistry::new("studio");
        registry.install_starters("owner", t0);
        prop_assert!(registry.upsert(starter_visitor_role(), "owner", t0).decision.is_ok());

        let mut store = ProfileStore::new("studio", "owner");
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(
            store.set(&registry, "not-owner", WorldProfile::agent_majority(), t0 + 1),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(
            store.set(&registry, "owner", WorldProfile::agent_majority(), t0 + 2),
            Ok(1)
        );
        prop_assert!(store.profile().agent_majority);

        let human = [human_byte; 32];
        let mut visitors = Visitors::new("studio", "owner");
        prop_assert!(visitors.grant(&registry, "owner", human, "visitor", t0 + 3).is_ok());
        prop_assert!(visitors.is_visitor(&human));
        prop_assert!(visitors.act(&registry, &human, &VisitorAct::PostChat, t0 + 4).is_ok());
        let Ok(summary) = visitors.arrive(&human, &[], t0 + 5) else {
            prop_assert!(false, "granted visitor must arrive cleanly");
            return Ok(());
        };
        prop_assert!(summary.is_quiet());
        visitors.depart(&human, t0 + 6);
        prop_assert_eq!(visitors.last_seen(&human), Some(t0 + 6));
    }
}
