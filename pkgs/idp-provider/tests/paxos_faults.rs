//! Fault-injection tests for the Paxos Made Live harness
//! (issue #24933). Oracles: Chandra et al., SOSP 2007 §3.2/§4
//! (corrupted-disk recovery refuses quorum participation until
//! snapshot catch-up completes) and §3.4 (master lease reads are
//! guarded by bounded clock drift, conservatively).

use idp_provider::paxos_faults::*;

fn cluster3() -> Cluster {
    Cluster::new(vec![
        Replica::healthy(0, 100),
        Replica::healthy(1, 100),
        Replica::healthy(2, 100),
    ])
}

#[test]
fn corrupted_replica_refuses_participation() {
    let mut c = cluster3();
    c.replicas[2].inject_disk_corruption();
    assert!(!c.replicas[2].may_participate());
    // The remaining majority still forms a quorum and commits.
    assert!(c.quorum_available());
    assert!(c.try_commit(100));
}

#[test]
fn majority_corruption_refuses_quorum() {
    let mut c = cluster3();
    c.replicas[1].inject_disk_corruption();
    c.replicas[2].inject_disk_corruption();
    assert!(!c.quorum_available());
    // One healthy replica alone must never commit.
    assert!(!c.try_commit(100));
}

#[test]
fn recovering_replica_stays_quarantined_until_catchup_completes() {
    let mut c = cluster3();
    c.replicas[1].inject_disk_corruption();
    c.replicas[2].inject_disk_corruption();
    assert!(c.replicas[1].begin_snapshot_catchup(100));
    // Mid-catch-up: still quarantined, quorum still unavailable.
    assert!(!c.replicas[1].advance_catchup(40));
    assert!(!c.replicas[1].may_participate());
    assert!(!c.quorum_available());
    // Completing the snapshot restores participation and quorum.
    assert!(c.replicas[1].advance_catchup(60));
    assert!(c.replicas[1].may_participate());
    assert_eq!(c.replicas[1].applied_index, 100);
    assert!(c.quorum_available());
    assert!(c.try_commit(100));
}

#[test]
fn catchup_cannot_start_without_corruption() {
    let mut r = Replica::healthy(0, 50);
    assert!(!r.begin_snapshot_catchup(100));
    assert!(r.may_participate());
    assert_eq!(r.applied_index, 50);
}

#[test]
fn catchup_progress_is_capped_at_snapshot_target() {
    let mut r = Replica::healthy(0, 0);
    r.inject_disk_corruption();
    assert!(r.begin_snapshot_catchup(10));
    assert!(r.advance_catchup(999));
    assert_eq!(r.applied_index, 10);
    assert!(r.may_participate());
}

#[test]
fn lease_reads_stop_at_conservative_deadline() {
    let lease = MasterLease {
        expiry_ms: 10_000,
        max_drift_ms: 250,
    };
    assert_eq!(lease.conservative_deadline(), 9_750);
    // Comfortably inside the lease: served.
    assert!(lease.may_serve_read(9_000, 100));
    // Past expiry - max_drift even though local time is still
    // before the nominal expiry: refused, because a slow clock
    // could already be past true expiry.
    assert!(!lease.may_serve_read(9_800, 100));
    assert!(!lease.may_serve_read(10_000, 0));
}

#[test]
fn lease_reads_refused_when_drift_exceeds_bound() {
    let lease = MasterLease {
        expiry_ms: 10_000,
        max_drift_ms: 250,
    };
    // Mid-lease but the drift estimate is out of bound: the lease
    // guarantee is void, so reads are refused outright.
    assert!(!lease.may_serve_read(5_000, 251));
    assert!(lease.may_serve_read(5_000, 250));
}

#[test]
fn five_replica_cluster_tolerates_two_corruptions() {
    let mut c = Cluster::new((0..5).map(|i| Replica::healthy(i, 7)).collect());
    c.replicas[3].inject_disk_corruption();
    c.replicas[4].inject_disk_corruption();
    assert!(c.quorum_available());
    assert!(c.try_commit(7));
    // A third corruption breaks the majority: refuse.
    c.replicas[2].inject_disk_corruption();
    assert!(!c.quorum_available());
    assert!(!c.try_commit(7));
}
