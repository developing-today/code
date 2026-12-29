//! Integration regression tests for `id_store::shared_blob_reachability` (Refs #22834).

use std::collections::BTreeSet;

use anyhow::Result;
use id_store::shared_blob_reachability::{
    Digest, MIN_GRACE_SECS, ReachabilityError, ReachabilityLedger, SweepPlan, tier2_key,
    verify_read,
};
use iroh_blobs::Hash;

fn digest_of(bytes: &[u8]) -> Digest {
    *Hash::new(bytes).as_bytes()
}

#[test]
fn ledger_rejects_short_grace_unknown_namespace_and_stale_reports() -> Result<()> {
    assert_eq!(
        ReachabilityLedger::new(["ns-a"], MIN_GRACE_SECS - 1).err(),
        Some(ReachabilityError::GraceTooShort {
            grace_secs: MIN_GRACE_SECS - 1,
        })
    );

    let mut ledger = ReachabilityLedger::new(["ns-a", "ns-b"], MIN_GRACE_SECS)?;
    let d1 = digest_of(b"blob-1");

    assert_eq!(
        ledger.report("ns-unknown", 1, BTreeSet::from([d1])),
        Err(ReachabilityError::UnknownNamespace(String::from(
            "ns-unknown"
        )))
    );

    ledger.report("ns-a", 10, BTreeSet::from([d1]))?;
    assert_eq!(
        ledger.report("ns-a", 9, BTreeSet::from([d1])),
        Err(ReachabilityError::StaleReport {
            namespace: String::from("ns-a"),
            held: 10,
            reported: 9,
        })
    );
    Ok(())
}

#[test]
fn sweep_requires_all_namespaces_and_respects_grace_period_and_resurrection() -> Result<()> {
    let mut ledger = ReachabilityLedger::new(["ns-a", "ns-b"], MIN_GRACE_SECS)?;
    let d_shared = digest_of(b"shared-blob");
    let d_orphan = digest_of(b"orphan-blob");
    let stored: BTreeSet<Digest> = [d_shared, d_orphan].into_iter().collect();

    // Only ns-a reported -> Incomplete.
    ledger.report("ns-a", 1, BTreeSet::from([d_shared]))?;
    assert_eq!(
        ledger.sweep(&stored, 1_000),
        SweepPlan::Incomplete {
            missing: vec![String::from("ns-b")],
        }
    );

    // Both report -> d_shared live (held by both), d_orphan enters grace.
    ledger.report("ns-b", 1, BTreeSet::from([d_shared]))?;
    assert_eq!(ledger.holders(&d_shared), vec!["ns-a", "ns-b"]);
    assert!(ledger.is_reachable(&d_shared));
    assert!(!ledger.is_reachable(&d_orphan));

    assert_eq!(
        ledger.sweep(&stored, 1_000),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 1,
            live: 1,
        }
    );

    // Still inside grace window at t = 1_000 + MIN_GRACE_SECS - 1.
    assert_eq!(
        ledger.sweep(&stored, 1_000 + MIN_GRACE_SECS - 1),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 1,
            live: 1,
        }
    );

    // Past grace window -> d_orphan is collectable.
    assert_eq!(
        ledger.sweep(&stored, 1_000 + MIN_GRACE_SECS),
        SweepPlan::Ready {
            collectable: vec![d_orphan],
            waiting: 0,
            live: 1,
        }
    );

    // Adding a new namespace makes sweeps Incomplete until it reports.
    ledger.add_namespace("ns-c");
    assert_eq!(
        ledger.sweep(&stored, 2_000 + MIN_GRACE_SECS),
        SweepPlan::Incomplete {
            missing: vec![String::from("ns-c")],
        }
    );

    // ns-c resurrects d_orphan -> both live, zero collectable.
    ledger.report("ns-c", 1, BTreeSet::from([d_orphan]))?;
    assert_eq!(ledger.holders(&d_orphan), vec!["ns-c"]);
    assert_eq!(
        ledger.sweep(&stored, 2_000 + MIN_GRACE_SECS),
        SweepPlan::Ready {
            collectable: Vec::new(),
            waiting: 0,
            live: 2,
        }
    );
    Ok(())
}

#[test]
fn tier2_key_is_content_addressed_and_verify_read_checks_digest() {
    let payload = b"tier2-immutable-bytes";
    let digest = digest_of(payload);
    assert_eq!(tier2_key(&digest), hex::encode(digest));
    assert!(verify_read(&digest, payload));
    assert!(!verify_read(&digest, b"tampered-bytes"));
}
