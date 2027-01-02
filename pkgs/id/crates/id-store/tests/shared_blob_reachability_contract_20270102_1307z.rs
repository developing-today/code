//! Contract tests for `id_store::shared_blob_reachability` (Refs #22834).

use std::collections::BTreeSet;

use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};

fn digest_of(bytes: &[u8]) -> Digest {
    *blake3::hash(bytes).as_bytes()
}

fn set_of(items: &[Digest]) -> BTreeSet<Digest> {
    items.iter().copied().collect()
}

#[test]
fn grace_floor_unknown_namespace_and_monotonic_head_guards() {
    assert_eq!(MIN_GRACE_SECS, 86_400);
    assert_eq!(
        ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS - 1).err(),
        Some(ReachabilityError::GraceTooShort {
            grace_secs: MIN_GRACE_SECS - 1,
        })
    );

    let Ok(mut ledger) = ReachabilityLedger::new(["ns-b", "ns-a"], MIN_GRACE_SECS) else {
        assert!(false, "valid grace must construct ledger");
        return;
    };

    assert_eq!(
        ledger.report("ns-unknown", 1, BTreeSet::new()),
        Err(ReachabilityError::UnknownNamespace("ns-unknown".to_owned()))
    );

    let d1 = digest_of(b"blob-one");
    assert_eq!(ledger.report("ns-a", 10, set_of(&[d1])), Ok(()));
    assert_eq!(
        ledger.report("ns-a", 9, BTreeSet::new()),
        Err(ReachabilityError::StaleReport {
            namespace: "ns-a".to_owned(),
            held: 10,
            reported: 9,
        })
    );
    // Same journal head replaces prior roots.
    assert_eq!(ledger.report("ns-a", 10, BTreeSet::new()), Ok(()));
    assert!(!ledger.is_reachable(&d1));

    // Missing ns-b keeps sweep incomplete.
    assert_eq!(
        ledger.sweep(&set_of(&[d1]), 1_000_000),
        SweepPlan::Incomplete {
            missing: vec!["ns-b".to_owned()],
        }
    );

    // Adding a new namespace blocks sweeps until it reports.
    assert_eq!(ledger.report("ns-b", 1, set_of(&[d1])), Ok(()));
    ledger.add_namespace("ns-c");
    assert_eq!(
        ledger.sweep(&set_of(&[d1]), 1_000_000),
        SweepPlan::Incomplete {
            missing: vec!["ns-c".to_owned()],
        }
    );
}

#[test]
fn shared_holders_grace_clock_reset_and_tier2_verification() {
    let Ok(mut ledger) = ReachabilityLedger::new(["alpha", "beta"], MIN_GRACE_SECS) else {
        assert!(false, "valid grace must construct ledger");
        return;
    };

    let payload_shared = b"shared-payload";
    let payload_orphan = b"orphan-payload";
    let shared = digest_of(payload_shared);
    let orphan = digest_of(payload_orphan);
    let stored = set_of(&[shared, orphan]);

    assert_eq!(ledger.report("alpha", 1, set_of(&[shared])), Ok(()));
    assert_eq!(ledger.report("beta", 1, set_of(&[shared])), Ok(()));
    assert_eq!(ledger.holders(&shared), vec!["alpha", "beta"]);
    assert!(ledger.is_reachable(&shared));
    assert!(!ledger.is_reachable(&orphan));

    // First sweep at t=1_000_000 marks orphan waiting and shared live.
    let t0 = 1_000_000;
    assert_eq!(
        ledger.sweep(&stored, t0),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 1,
            live: 1,
        }
    );

    // Dropping alpha's reference keeps shared live via beta.
    assert_eq!(ledger.report("alpha", 2, BTreeSet::new()), Ok(()));
    assert_eq!(ledger.holders(&shared), vec!["beta"]);

    // Just before grace expires, orphan is still waiting.
    assert_eq!(
        ledger.sweep(&stored, t0 + MIN_GRACE_SECS - 1),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 1,
            live: 1,
        }
    );

    // If orphan becomes reachable again, its grace clock resets.
    assert_eq!(ledger.report("alpha", 3, set_of(&[orphan])), Ok(()));
    assert_eq!(
        ledger.sweep(&stored, t0 + MIN_GRACE_SECS),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 0,
            live: 2,
        }
    );

    // Dropping both shared and orphan starts a fresh grace period at t1.
    let t1 = t0 + MIN_GRACE_SECS + 100;
    assert_eq!(ledger.report("alpha", 4, BTreeSet::new()), Ok(()));
    assert_eq!(ledger.report("beta", 2, BTreeSet::new()), Ok(()));
    assert_eq!(
        ledger.sweep(&stored, t1),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 2,
            live: 0,
        }
    );

    let mut expected_order = vec![shared, orphan];
    expected_order.sort();
    assert_eq!(
        ledger.sweep(&stored, t1 + MIN_GRACE_SECS),
        SweepPlan::Ready {
            collectable: expected_order,
            waiting: 0,
            live: 0,
        }
    );

    let key = tier2_key(&shared);
    assert_eq!(key.len(), 64);
    assert!(
        key.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    );
    assert!(verify_read(&shared, payload_shared));
    assert!(!verify_read(&shared, b"corrupted-payload"));
}
