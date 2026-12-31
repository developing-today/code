//! Integration regression tests for `id_worlds::world_cache_pins` (#23061).
//!
//! Exercises `PinLedger` quota admission, ownership exclusivity, renewal term
//! monotonicity, grace-period expiry sweeping, coldest-first quota-cut
//! demotion, admin revocation, and hard cache invalidation.

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};

#[test]
fn pin_quota_ownership_and_past_term_refusals() {
    let mut ledger = PinLedger::default();
    assert_eq!(DEFAULT_PIN_GRACE_SECS, 30 * 24 * 60 * 60);

    // Pinner without quota is refused.
    assert_eq!(
        ledger.pin("alice", "world-a", 100, 1_000, 500),
        Err(PinRefusal::NoQuota)
    );

    // Term ending in the past is refused even before quota check.
    ledger.set_quota("alice", 500);
    assert_eq!(
        ledger.pin("alice", "world-a", 100, 499, 500),
        Err(PinRefusal::TermInPast)
    );

    // Over-quota pin is refused and changes nothing.
    assert_eq!(
        ledger.pin("alice", "world-a", 501, 1_000, 500),
        Err(PinRefusal::OverQuota {
            would_hold: 501,
            quota: 500,
        })
    );
    assert_eq!(ledger.usage("alice"), 0);

    // Valid pin succeeds; another pinner cannot steal it.
    assert_eq!(ledger.pin("alice", "world-a", 300, 1_000, 500), Ok(()));
    assert_eq!(ledger.usage("alice"), 300);

    ledger.set_quota("bob", 1_000);
    assert_eq!(
        ledger.pin("bob", "world-a", 300, 2_000, 500),
        Err(PinRefusal::HeldByAnother(String::from("alice")))
    );
}

#[test]
fn renewal_keeps_later_term_and_recomputes_usage_without_double_counting() {
    let mut ledger = PinLedger::new(60);
    ledger.set_quota("alice", 400);

    assert_eq!(ledger.pin("alice", "world-a", 300, 1_000, 100), Ok(()));
    // Renewing with an earlier term keeps the existing later term (1_000),
    // and updating size to 400 fits within the 400-byte quota.
    assert_eq!(ledger.pin("alice", "world-a", 400, 900, 200), Ok(()));
    assert_eq!(ledger.usage("alice"), 400);
    if let Some(pin) = ledger.pin_of("world-a") {
        assert_eq!(pin.until, 1_000);
        assert_eq!(pin.bytes, 400);
    } else {
        assert!(false, "expected world-a pin to remain present");
    }

    // Renewing with a later term extends it.
    assert_eq!(ledger.pin("alice", "world-a", 400, 1_500, 250), Ok(()));
    if let Some(pin) = ledger.pin_of("world-a") {
        assert_eq!(pin.until, 1_500);
    }
}

#[test]
fn grace_period_exemption_and_sweep_demotion() {
    let mut ledger = PinLedger::new(100);
    ledger.set_quota("alice", 1_000);

    assert_eq!(ledger.pin("alice", "short", 200, 500, 100), Ok(()));
    assert_eq!(ledger.pin("alice", "long", 200, 800, 100), Ok(()));

    // At 600 (500 + 100 grace), `short` is still exempt.
    assert!(ledger.is_exempt("short", 600));
    assert_eq!(ledger.lru_exempt(600).len(), 2);

    // At 601, `short` lapses while `long` stays exempt.
    assert!(!ledger.is_exempt("short", 601));
    assert!(ledger.is_exempt("long", 601));

    let demoted = ledger.sweep(601);
    assert_eq!(demoted, vec![String::from("short")]);
    assert!(ledger.pin_of("short").is_none());
    assert!(ledger.pin_of("long").is_some());
    assert_eq!(ledger.usage("alice"), 200);
}

#[test]
fn quota_cut_demotes_coldest_first_and_invalidation_beats_pins() {
    let mut ledger = PinLedger::new(100);
    ledger.set_quota("alice", 600);

    assert_eq!(ledger.pin("alice", "cold", 200, 5_000, 10), Ok(()));
    assert_eq!(ledger.pin("alice", "warm", 200, 5_000, 20), Ok(()));
    assert_eq!(ledger.pin("alice", "hot", 200, 5_000, 30), Ok(()));

    // Refresh `cold` so `warm` becomes the coldest entry.
    ledger.note_hit("cold", 50);
    ledger.note_hit("hot", 40);

    // Lower quota from 600 to 400 -> must demote `warm` (last_hit=20) first.
    let demoted = ledger.set_quota("alice", 400);
    assert_eq!(demoted, vec![String::from("warm")]);
    assert_eq!(ledger.usage("alice"), 400);
    assert!(ledger.pin_of("warm").is_none());
    assert!(ledger.pin_of("cold").is_some());
    assert!(ledger.pin_of("hot").is_some());

    // Hard invalidation drops active pins regardless of remaining term.
    let dropped = ledger.invalidate(["hot", "missing"]);
    assert_eq!(dropped, 1);
    assert_eq!(ledger.usage("alice"), 200);

    // Admin revoke removes remaining pin and returns false when absent.
    assert!(ledger.revoke("cold"));
    assert!(!ledger.revoke("cold"));
    assert_eq!(ledger.usage("alice"), 0);
}
