//! Integration contract tests for `id_config::remotes`.
//!
//! Pins the public `FanoutRemote` contract (Refs #9111):
//! predicate helpers, `effective_timeout_ms` 3-tier fallback and deadline
//! clamping, `scope_or` precedence, `skip_serializing_if` omission, and
//! fail-closed serde (`deny_unknown_fields`).

use id_config::FanoutRemote;
use serde_json::json;

fn remote(
    peer_id: &str,
    priority: u32,
    relay: bool,
    timeout_ms: Option<u64>,
    scope: Option<&str>,
) -> FanoutRemote {
    FanoutRemote {
        peer_id: peer_id.to_owned(),
        priority,
        relay,
        timeout_ms,
        scope: scope.map(str::to_owned),
    }
}

#[test]
fn fanout_remote_predicates_match_configured_fields() {
    let bare = remote("peer-a", 1, false, None, None);
    assert!(!bare.can_relay());
    assert!(!bare.has_explicit_timeout());
    assert!(!bare.has_explicit_scope());

    let full = remote("peer-b", 2, true, Some(2_500), Some("tenant:alpha"));
    assert!(full.can_relay());
    assert!(full.has_explicit_timeout());
    assert!(full.has_explicit_scope());
}

#[test]
fn effective_timeout_ms_follows_three_tier_fallback_and_clamps_to_deadline() {
    // Tier 1: remote timeout_ms wins over peer and default, clamped to deadline.
    let explicit = remote("peer-a", 0, false, Some(2_000), None);
    assert_eq!(
        explicit.effective_timeout_ms(Some(500), 1_000, 5_000),
        2_000
    );
    assert_eq!(
        explicit.effective_timeout_ms(Some(500), 1_000, 1_200),
        1_200
    );
    assert_eq!(explicit.effective_timeout_ms(None, 300, 2_000), 2_000);

    // Tier 2: peer timeout_ms wins when remote omits timeout_ms.
    let inherited = remote("peer-a", 0, false, None, None);
    assert_eq!(inherited.effective_timeout_ms(Some(800), 1_500, 5_000), 800);
    assert_eq!(inherited.effective_timeout_ms(Some(800), 1_500, 400), 400);

    // Tier 3: per_peer_timeout_ms fallback when both remote and peer omit timeout_ms.
    assert_eq!(inherited.effective_timeout_ms(None, 1_500, 5_000), 1_500);
    assert_eq!(inherited.effective_timeout_ms(None, 1_500, 900), 900);

    // Zero deadline clamps any configured value to 0.
    assert_eq!(explicit.effective_timeout_ms(Some(500), 1_000, 0), 0);
    assert_eq!(inherited.effective_timeout_ms(None, 1_500, 0), 0);
}

#[test]
fn scope_or_prefers_remote_scope_over_peer_fallback() {
    let explicit = remote("peer-a", 1, false, None, Some("docs:read"));
    assert_eq!(explicit.scope_or(Some("peer:default")), Some("docs:read"));
    assert_eq!(explicit.scope_or(None), Some("docs:read"));

    let inherited = remote("peer-a", 1, false, None, None);
    assert_eq!(
        inherited.scope_or(Some("peer:default")),
        Some("peer:default")
    );
    assert_eq!(inherited.scope_or(None), None);
}

#[test]
fn fanout_remote_serde_omits_optional_none_and_rejects_unknown_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let bare: FanoutRemote = serde_json::from_value(json!({
        "peer_id": "peer-1",
        "priority": 5
    }))?;
    assert!(!bare.relay);
    assert_eq!(bare.timeout_ms, None);
    assert_eq!(bare.scope, None);

    let encoded = serde_json::to_value(&bare)?;
    assert!(encoded.get("timeout_ms").is_none());
    assert!(encoded.get("scope").is_none());
    assert_eq!(encoded.get("relay"), Some(&json!(false)));

    let full = remote("peer-2", 3, true, Some(750), Some("ns:shared"));
    let round_tripped: FanoutRemote = serde_json::from_value(serde_json::to_value(&full)?)?;
    assert_eq!(round_tripped, full);

    assert!(
        serde_json::from_value::<FanoutRemote>(json!({
            "peer_id": "peer-1",
            "priority": 5,
            "extra": true
        }))
        .is_err()
    );
    Ok(())
}
