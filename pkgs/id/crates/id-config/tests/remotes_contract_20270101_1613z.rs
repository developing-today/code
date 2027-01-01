//! Integration contract tests for `id_config::remotes` (Refs #4403, #9144).
//!
//! Locks `FanoutRemote` helper predicates, the §7.2 effective timeout fallback
//! and deadline clamp, `scope_or` precedence, and strict serde roundtrip
//! without modifying production code.

use id_config::remotes::FanoutRemote;

#[test]
fn predicates_reflect_relay_timeout_and_scope_flags() {
    let minimal = FanoutRemote {
        peer_id: "peer-a".to_owned(),
        priority: 10,
        relay: false,
        timeout_ms: None,
        scope: None,
    };
    assert!(!minimal.can_relay());
    assert!(!minimal.has_explicit_timeout());
    assert!(!minimal.has_explicit_scope());

    let explicit = FanoutRemote {
        peer_id: "peer-b".to_owned(),
        priority: 1,
        relay: true,
        timeout_ms: Some(250),
        scope: Some("workspace".to_owned()),
    };
    assert!(explicit.can_relay());
    assert!(explicit.has_explicit_timeout());
    assert!(explicit.has_explicit_scope());
}

#[test]
fn effective_timeout_follows_fallback_order_and_clamps_to_deadline() {
    let with_own = FanoutRemote {
        peer_id: "peer-a".to_owned(),
        priority: 0,
        relay: false,
        timeout_ms: Some(400),
        scope: None,
    };
    assert_eq!(with_own.effective_timeout_ms(Some(200), 100, 1000), 400);
    assert_eq!(with_own.effective_timeout_ms(Some(200), 100, 300), 300);

    let fallback_peer = FanoutRemote {
        peer_id: "peer-b".to_owned(),
        priority: 0,
        relay: false,
        timeout_ms: None,
        scope: None,
    };
    assert_eq!(fallback_peer.effective_timeout_ms(Some(250), 900, 500), 250);
    assert_eq!(fallback_peer.effective_timeout_ms(Some(600), 900, 500), 500);
    assert_eq!(fallback_peer.effective_timeout_ms(None, 350, 500), 350);
    assert_eq!(fallback_peer.effective_timeout_ms(None, 800, 500), 500);
}

#[test]
fn scope_or_and_serde_reject_unknown_fields() {
    let with_scope = FanoutRemote {
        peer_id: "peer-a".to_owned(),
        priority: 5,
        relay: false,
        timeout_ms: None,
        scope: Some("docs".to_owned()),
    };
    assert_eq!(with_scope.scope_or(Some("all")), Some("docs"));
    assert_eq!(with_scope.scope_or(None), Some("docs"));

    let without_scope = FanoutRemote {
        scope: None,
        ..with_scope
    };
    assert_eq!(without_scope.scope_or(Some("all")), Some("all"));
    assert_eq!(without_scope.scope_or(None), None);

    let unknown = serde_json::from_str::<FanoutRemote>(
        r#"{"peer_id":"peer-a","priority":1,"extra":true}"#,
    );
    assert!(unknown.is_err());
}
