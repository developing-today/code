//! Spec-derived test table: `waiting` pool caps, expiry, and hand-out guards (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/waiting.rs`:
//! - `WaitingLimits::default()` sets `DEFAULT_PER_AUTHOR = 256`,
//!   `DEFAULT_TOTAL = 8_192`, and `DEFAULT_MAX_AGE_MS = 7 * 24 * 3600 * 1000`.
//! - `WaitingLimits::is_due(arrived_at, now)` is inclusive (`now - arrived_at >= max_age_ms`)
//!   and returns `false` when `now < arrived_at`.
//! - `WaitingPool::insert` places events with zero unsatisfied deps into `take_ready()`
//!   without consuming pool slots; suppresses duplicates that are held, arrived, ready,
//!   or handed out; and enforces `PoolFull` before `AuthorFull`.
//! - `arrived` releases waiters in arrival order and records the key as arrived;
//!   `release` releases waiters without recording the key in the arrived set.
//! - `forget` clears a handed-out key so a future insert is judged cleanly.
//! - `park`, `restore`, and `restore_held_for_good` hold events until expiry;
//!   `restore_held_for_good` bypasses the arrived guard for fork proof headers.
//!
//! Coverage statement: covers limit constants and due-time boundaries, ready/held
//! transitions, duplicate and handed-out guards, `PoolFull` vs `AuthorFull` cap
//! precedence, expiry boundaries, and park/restore paths.

use id_core::waiting::{
    AuthorKey, DEFAULT_MAX_AGE_MS, DEFAULT_PER_AUTHOR, DEFAULT_TOTAL, WaitRefusal, WaitingLimits,
    WaitingPool,
};

fn author(id: u8) -> AuthorKey {
    [id; 32]
}

#[test]
fn spec_table_waiting_limits_defaults_and_is_due() {
    let defaults = WaitingLimits::default();
    assert_eq!(defaults.per_author(), DEFAULT_PER_AUTHOR);
    assert_eq!(defaults.total(), DEFAULT_TOTAL);
    assert_eq!(defaults.max_age_ms(), DEFAULT_MAX_AGE_MS);
    assert_eq!(DEFAULT_PER_AUTHOR, 256);
    assert_eq!(DEFAULT_TOTAL, 8_192);
    assert_eq!(DEFAULT_MAX_AGE_MS, 7 * 24 * 60 * 60 * 1_000);

    let custom = WaitingLimits::new(4, 1_000).with_total(10);
    assert_eq!(custom.per_author(), 4);
    assert_eq!(custom.total(), 10);
    assert_eq!(custom.max_age_ms(), 1_000);

    let due_cases: [(u64, u64, bool); 5] = [
        (500, 400, false),
        (500, 500, false),
        (500, 1_499, false),
        (500, 1_500, true),
        (500, 2_000, true),
    ];
    for (arrived_at, now, expected) in due_cases {
        assert_eq!(
            custom.is_due(arrived_at, now),
            expected,
            "is_due({arrived_at}, {now})"
        );
    }

    let zero_age = WaitingLimits::new(1, 0);
    assert!(zero_age.is_due(100, 100));
    assert!(!zero_age.is_due(100, 99));
}

#[test]
fn spec_table_caps_pool_full_precedes_author_full() -> Result<(), WaitRefusal> {
    let mut zero_total: WaitingPool<u32, &str> =
        WaitingPool::new(WaitingLimits::new(0, 1_000).with_total(0));
    assert_eq!(
        zero_total.insert(author(1), 1, [99], "e1", 0),
        Err(WaitRefusal::PoolFull)
    );

    let mut pool: WaitingPool<u32, &str> =
        WaitingPool::new(WaitingLimits::new(2, 1_000).with_total(3));
    pool.insert(author(1), 1, [99], "a1-e1", 0)?;
    pool.insert(author(1), 2, [99], "a1-e2", 1)?;
    assert_eq!(
        pool.insert(author(1), 3, [99], "a1-e3", 2),
        Err(WaitRefusal::AuthorFull)
    );
    pool.insert(author(2), 4, [99], "a2-e1", 3)?;
    assert_eq!(pool.len(), 3);
    assert_eq!(pool.waiting_count(author(1)), 2);
    assert_eq!(pool.waiting_count(author(2)), 1);

    // Pool is now at total cap (3): even a fresh author gets PoolFull.
    assert_eq!(
        pool.insert(author(3), 5, [99], "a3-e1", 4),
        Err(WaitRefusal::PoolFull)
    );
    // An event with no missing deps bypasses caps and goes to take_ready.
    pool.insert(author(3), 6, [], "ready-now", 5)?;
    assert_eq!(pool.take_ready(), vec!["ready-now"]);
    Ok(())
}

#[test]
fn spec_table_ready_handed_out_forget_and_release_order() -> Result<(), WaitRefusal> {
    let mut pool: WaitingPool<u32, &str> =
        WaitingPool::new(WaitingLimits::new(8, 10_000).with_total(16));

    // Ready duplicate suppression before and after take_ready.
    pool.insert(author(1), 10, [], "first", 0)?;
    pool.insert(author(1), 10, [], "dup-while-ready", 1)?;
    assert_eq!(pool.take_ready(), vec!["first"]);
    // Still handed out -> ignored.
    pool.insert(author(1), 10, [], "dup-while-handed-out", 2)?;
    assert!(pool.take_ready().is_empty());

    // Forget clears handed_out without marking arrived.
    pool.forget(&10);
    pool.insert(author(1), 10, [], "re-inserted", 3)?;
    assert_eq!(pool.take_ready(), vec!["re-inserted"]);

    // Waiters released in arrival order.
    pool.insert(author(1), 20, [100], "w1", 10)?;
    pool.insert(author(2), 21, [100], "w2", 11)?;
    pool.insert(author(2), 22, [100, 101], "w3-needs-two", 12)?;
    assert_eq!(pool.len(), 3);

    // `release` frees w1 and w2 in arrival order without recording 100 in arrived.
    assert_eq!(pool.release(100, 20), vec!["w1", "w2"]);
    assert_eq!(pool.len(), 1);
    assert!(pool.contains(&22));

    // Because `release` did not record 100 as arrived, a new waiter on 100 waits.
    pool.insert(author(1), 23, [100], "w4-waits-again", 21)?;
    assert!(pool.contains(&23));

    // `arrived` releases and records 101 so subsequent deps on 101 are immediately ready.
    assert_eq!(pool.arrived(101, 22), vec!["w3-needs-two"]);
    pool.insert(author(1), 24, [101], "immediate-after-arrived", 23)?;
    assert_eq!(pool.take_ready(), vec!["immediate-after-arrived"]);
    Ok(())
}

#[test]
fn spec_table_expiry_park_and_restore_held_for_good() -> Result<(), WaitRefusal> {
    let mut pool: WaitingPool<u32, &str> =
        WaitingPool::new(WaitingLimits::new(8, 1_000).with_total(16));

    pool.park(author(1), 1, "parked-1", 100)?;
    pool.restore(author(2), 2, [50], "restored-2", 200)?;
    assert_eq!(pool.len(), 2);

    // One ms before parked-1 expires: nothing expires.
    assert!(pool.expire(1_099).is_empty());
    // At exact boundary (100 + 1000 = 1100): parked-1 expires, restored-2 stays.
    assert_eq!(pool.expire(1_100), vec![(author(1), "parked-1")]);
    assert!(pool.expire(1_100).is_empty());
    assert!(pool.contains(&2));

    // Mark key 3 arrived: ordinary restore ignores it, restore_held_for_good holds it.
    let _ = pool.arrived(3, 1_150);
    pool.restore(author(1), 3, [], "ignored-arrived", 1_150)?;
    assert!(!pool.contains(&3));

    pool.restore_held_for_good(author(1), 3, "proof-header", 1_150)?;
    assert!(pool.contains(&3));
    let held: Vec<&&str> = pool.held_by(&author(1)).collect();
    assert_eq!(held, vec![&"proof-header"]);

    // Expire both remaining entries in arrival order.
    assert_eq!(
        pool.expire(3_000),
        vec![(author(2), "restored-2"), (author(1), "proof-header")]
    );
    assert!(pool.is_empty());
    Ok(())
}
