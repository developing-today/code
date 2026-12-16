//! Chain replication / CRAQ simulation tests (issue #24968).
//! Oracle: the CRAQ protocol (Terrace & Freedman, USENIX ATC
//! 2009) — writes propagate head → tail dirty, commit at the
//! tail, and are cleaned by reverse-acks tail → head; a read at
//! a node with a dirty newest version must query the tail for
//! the newest committed version (version-query reads), while a
//! purely local read can serve uncommitted data. Dropped
//! reverse-acks leave nodes dirty after commit; version-query
//! reads stay correct throughout, local reads cannot tell.

use idp_provider::craq::{AckStep, Cluster, ReadStrategy, VersionState};

/// Drive the in-flight write fully to the tail.
fn write_to_tail(c: &mut Cluster) {
    while c.step_write() {}
}

/// Drive every outstanding reverse-ack fully to the head,
/// dropping none.
fn ack_to_head(c: &mut Cluster) {
    while c.step_ack(false) == AckStep::Advanced {}
}

#[test]
fn clean_chain_reads_agree_and_never_query() {
    let mut c = Cluster::new(4);
    let v = c.begin_write(10);
    write_to_tail(&mut c);
    ack_to_head(&mut c);
    assert!(c.converged());
    assert_eq!(c.latest_committed(), v);
    for node in 0..c.len() {
        for strategy in [ReadStrategy::LocalOnly, ReadStrategy::VersionQuery] {
            let out = c.read(node, strategy);
            assert_eq!(out.version, v);
            assert_eq!(out.value, 10);
            assert!(!out.uncommitted);
            assert!(!out.stale);
            assert!(!out.queried_tail, "clean reads are served locally");
        }
    }
}

#[test]
fn local_read_serves_uncommitted_version_query_read_does_not() {
    let mut c = Cluster::new(4);
    // Commit v1 everywhere first.
    c.begin_write(10);
    write_to_tail(&mut c);
    ack_to_head(&mut c);
    // v2 begins and travels one hop: nodes 0 and 1 hold it dirty,
    // it is committed nowhere.
    let v2 = c.begin_write(20);
    assert!(c.step_write());
    assert_eq!(c.latest_committed(), 1);

    let local = c.read(1, ReadStrategy::LocalOnly);
    assert_eq!(local.version, v2);
    assert!(local.uncommitted, "local read served a dirty version");

    let queried = c.read(1, ReadStrategy::VersionQuery);
    assert_eq!(queried.version, 1, "version query falls back to committed");
    assert_eq!(queried.value, 10);
    assert!(!queried.uncommitted);
    assert!(queried.queried_tail);
}

#[test]
fn mid_propagation_reads_differ_by_node_and_strategy() {
    let mut c = Cluster::new(4);
    c.begin_write(10);
    write_to_tail(&mut c);
    ack_to_head(&mut c);
    // v2 in flight: applied dirty at nodes 0 and 1, nowhere else,
    // committed nowhere.
    c.begin_write(20);
    assert!(c.step_write());
    assert_eq!(c.latest_committed(), 1);

    // A node the write has not reached serves the committed v1
    // under both strategies, and it is not stale — v1 is still
    // the commit point.
    for node in [2, 3] {
        for strategy in [ReadStrategy::LocalOnly, ReadStrategy::VersionQuery] {
            let out = c.read(node, strategy);
            assert_eq!(out.version, 1);
            assert!(!out.stale);
            assert!(!out.uncommitted);
        }
    }
    // Once v2 commits at the tail, every node holds it (writes
    // pass through in order), but upstream copies stay dirty
    // until the reverse-ack arrives: a version-query read at
    // the head answers v2 only after querying the tail.
    write_to_tail(&mut c);
    assert_eq!(c.latest_committed(), 2);
    let head = c.read(0, ReadStrategy::VersionQuery);
    assert_eq!(head.version, 2);
    assert!(head.queried_tail);
    assert!(!head.uncommitted);
}

#[test]
fn dropped_reverse_acks_leave_nodes_dirty_but_reads_stay_correct() {
    let mut c = Cluster::new(3);
    let v = c.begin_write(42);
    write_to_tail(&mut c);
    assert_eq!(c.latest_committed(), v, "commit happens at the tail");
    // The tail's own copy is clean; upstream copies are dirty.
    assert_eq!(c.version_state(2, v), Some(VersionState::Clean));
    assert_eq!(c.version_state(1, v), Some(VersionState::Dirty));

    // Drop the reverse-ack twice: nothing cleans, nothing is lost.
    assert_eq!(c.step_ack(true), AckStep::Dropped);
    assert_eq!(c.step_ack(true), AckStep::Dropped);
    assert_eq!(c.version_state(1, v), Some(VersionState::Dirty));
    assert!(!c.converged());

    // While dirty, a version-query read at node 1 still serves
    // the committed value — via the tail query — and a local
    // read serves the same value but cannot know it committed.
    let queried = c.read(1, ReadStrategy::VersionQuery);
    assert_eq!(queried.value, 42);
    assert!(!queried.uncommitted);
    assert!(queried.queried_tail);
    let local = c.read(1, ReadStrategy::LocalOnly);
    assert_eq!(local.value, 42);
    assert!(local.uncommitted, "locally the version still looks pending");

    // Retransmitted acks get through; the chain converges.
    ack_to_head(&mut c);
    assert!(c.converged());
    assert_eq!(c.version_state(0, v), Some(VersionState::Clean));
    let after = c.read(1, ReadStrategy::VersionQuery);
    assert!(!after.queried_tail, "clean again: no query needed");
}

#[test]
fn concurrent_writes_version_query_tracks_commit_point() {
    let mut c = Cluster::new(4);
    // v1 commits at the tail; its acks are still travelling.
    let v1 = c.begin_write(100);
    write_to_tail(&mut c);
    assert_eq!(c.latest_committed(), v1);
    // v2 starts at the head while v1's acks are outstanding —
    // the concurrent-writes case.
    let v2 = c.begin_write(200);
    assert!(c.step_write()); // v2 reaches node 1, uncommitted

    // A version-query read at node 1 sees v2 dirty on top of v1
    // and answers v1 — the newest committed version — never v2.
    let out = c.read(1, ReadStrategy::VersionQuery);
    assert_eq!(out.version, v1);
    assert_eq!(out.value, 100);
    assert!(!out.uncommitted);
    // The local read at the same node serves the uncommitted v2.
    let local = c.read(1, ReadStrategy::LocalOnly);
    assert_eq!(local.version, v2);
    assert!(local.uncommitted);

    // Finish both writes: v1's acks, then v2 down and back.
    ack_to_head(&mut c);
    write_to_tail(&mut c);
    ack_to_head(&mut c);
    assert!(c.converged());
    assert_eq!(c.latest_committed(), v2);
    for node in 0..c.len() {
        let out = c.read(node, ReadStrategy::VersionQuery);
        assert_eq!(out.version, v2);
        assert_eq!(out.value, 200);
        assert!(!out.stale);
    }
}

#[test]
fn ack_step_is_idle_before_any_write_reaches_the_tail() {
    let mut c = Cluster::new(3);
    assert_eq!(c.step_ack(false), AckStep::Idle);
    c.begin_write(7);
    assert_eq!(c.step_ack(false), AckStep::Idle, "write still at the head");
    assert!(!c.converged());
    assert_eq!(c.latest_committed(), 0);
}
