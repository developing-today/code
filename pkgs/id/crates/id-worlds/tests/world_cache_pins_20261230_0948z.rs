//! Integration tests for tier-2 compiled-world cache PinLedger quotas, grace, sweep, and demotion (Refs #23061).

use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};

#[test]
fn pin_enforces_quota_owner_exclusivity_term_and_renewal_max_term() -> Result<(), PinRefusal> {
    let mut ledger = PinLedger::default();
    assert_eq!(
        ledger.pin("nobody", "w1", 10, 100, 0),
        Err(PinRefusal::NoQuota)
    );

    ledger.set_quota("free", 0);
    assert_eq!(
        ledger.pin("free", "w1", 10, 100, 0),
        Err(PinRefusal::NoQuota)
    );

    ledger.set_quota("alice", 100);
    ledger.set_quota("bob", 100);

    assert_eq!(
        ledger.pin("alice", "w1", 10, 49, 50),
        Err(PinRefusal::TermInPast)
    );

    ledger.pin("alice", "w1", 60, 200, 50)?;
    assert_eq!(ledger.usage("alice"), 60);

    // Another pinner cannot take over an already pinned key.
    assert_eq!(
        ledger.pin("bob", "w1", 60, 300, 50),
        Err(PinRefusal::HeldByAnother("alice".to_owned()))
    );

    // Exceeding remaining quota is refused without mutating usage.
    assert_eq!(
        ledger.pin("alice", "w2", 41, 200, 50),
        Err(PinRefusal::OverQuota {
            would_hold: 101,
            quota: 100,
        })
    );
    assert_eq!(ledger.usage("alice"), 60);

    // Renewal keeps the later term and updates bytes without double-counting.
    ledger.pin("alice", "w1", 70, 150, 60)?;
    assert_eq!(ledger.usage("alice"), 70);
    assert_eq!(ledger.pin_of("w1").map(|p| p.until), Some(200));

    ledger.pin("alice", "w1", 70, 350, 60)?;
    assert_eq!(ledger.pin_of("w1").map(|p| p.until), Some(350));
    Ok(())
}

#[test]
fn quota_cut_demotes_coldest_pins_first_respecting_note_hit() -> Result<(), PinRefusal> {
    let mut ledger = PinLedger::new(60);
    ledger.set_quota("alice", 150);
    ledger.pin("alice", "a", 50, 500, 10)?;
    ledger.pin("alice", "b", 50, 500, 20)?;
    ledger.pin("alice", "c", 50, 500, 30)?;

    // Touch "a" so it becomes the warmest; "b" is now coldest, then "c".
    ledger.note_hit("a", 40);
    // Out-of-order older hit timestamp does not move last_hit backwards.
    ledger.note_hit("a", 5);
    assert_eq!(ledger.pin_of("a").map(|p| p.last_hit), Some(40));

    let demoted = ledger.set_quota("alice", 50);
    assert_eq!(demoted, vec!["b".to_owned(), "c".to_owned()]);
    assert_eq!(ledger.usage("alice"), 50);
    assert!(ledger.pin_of("a").is_some());
    assert!(ledger.pin_of("b").is_none());
    assert!(ledger.pin_of("c").is_none());
    Ok(())
}

#[test]
fn grace_period_sweep_revoke_and_invalidate_lifecycle() -> Result<(), PinRefusal> {
    let mut ledger = PinLedger::default();
    ledger.set_quota("alice", 300);
    ledger.pin("alice", "k1", 50, 1_000, 0)?;
    ledger.pin("alice", "k2", 50, 2_000, 0)?;
    ledger.pin("alice", "k3", 50, 3_000, 0)?;

    let k1_grace_end = 1_000 + DEFAULT_PIN_GRACE_SECS;
    assert!(ledger.is_exempt("k1", k1_grace_end));
    assert!(!ledger.is_exempt("k1", k1_grace_end + 1));

    let exempt_after_k1 = ledger.lru_exempt(k1_grace_end + 1);
    assert!(!exempt_after_k1.contains("k1"));
    assert!(exempt_after_k1.contains("k2"));
    assert!(exempt_after_k1.contains("k3"));

    let swept = ledger.sweep(k1_grace_end + 1);
    assert_eq!(swept, vec!["k1".to_owned()]);
    assert!(ledger.pin_of("k1").is_none());
    assert_eq!(ledger.usage("alice"), 100);

    // Admin revoke drops k2 immediately regardless of term.
    assert!(ledger.revoke("k2"));
    assert!(!ledger.revoke("k2"));

    // Hard cache invalidation drops k3 regardless of term.
    assert_eq!(ledger.invalidate(["k3", "missing"]), 1);
    assert_eq!(ledger.usage("alice"), 0);
    Ok(())
}
