//! Paxos Made Live fault-injection harness (issue #24933).
//! Oracles: "Paxos Made Live" (Chandra, Griesemer, Redstone,
//! SOSP 2007) §3.2/§4 — a replica whose disk state is corrupt must
//! not participate in the protocol on the strength of that state:
//! it rejoins only after catching up from a snapshot taken by a
//! healthy peer, and until catch-up completes it refuses to vote,
//! to acknowledge log entries, and to serve reads. §3.4/§5 of the
//! same paper — the master holds its mastership under a lease and
//! may serve reads locally only while the lease is provably live;
//! because clocks are not perfectly synchronized, the lease check
//! must be conservative by the maximum assumed clock drift: a
//! lease expiring at wall time `T` stops authorizing reads at
//! local time `T - max_drift`, and a master that cannot bound its
//! own drift below the configured bound must refuse lease reads
//! outright.
//!
//! This module is the executable form of those rules: a
//! deterministic, transport-free harness that models replicas,
//! injects disk corruption and clock drift, drives snapshot
//! catch-up, and evaluates quorum and lease decisions. No sockets,
//! no timers, no randomness — every fault is injected explicitly
//! by the test.

/// Lifecycle of one replica's durable state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplicaState {
    /// Disk state verified; the replica participates normally.
    Healthy,
    /// Corruption detected on disk. The replica has quarantined
    /// itself: it must not vote, ack, or serve reads.
    Corrupted,
    /// Snapshot catch-up in progress: `applied` of `target` log
    /// entries replayed from the snapshot. Still quarantined.
    Recovering { applied: u64, target: u64 },
}

/// One modeled replica.
#[derive(Debug, Clone)]
pub struct Replica {
    pub id: usize,
    pub state: ReplicaState,
    /// Highest log index the replica has durably applied.
    pub applied_index: u64,
}

impl Replica {
    pub fn healthy(id: usize, applied_index: u64) -> Self {
        Replica {
            id,
            state: ReplicaState::Healthy,
            applied_index,
        }
    }

    /// Fault injection: the replica's disk is corrupted. Its
    /// applied index is no longer trustworthy, so it is zeroed
    /// from the protocol's point of view until recovery completes.
    pub fn inject_disk_corruption(&mut self) {
        self.state = ReplicaState::Corrupted;
        self.applied_index = 0;
    }

    /// Begin snapshot catch-up toward `target` (the snapshot's
    /// last-included index). Only a corrupted replica may enter
    /// recovery.
    pub fn begin_snapshot_catchup(&mut self, target: u64) -> bool {
        if self.state != ReplicaState::Corrupted {
            return false;
        }
        self.state = ReplicaState::Recovering { applied: 0, target };
        true
    }

    /// Replay `entries` more snapshot entries. Returns true when
    /// catch-up completes with this call: the replica becomes
    /// healthy at the snapshot target and may participate again.
    /// Calls in any other state are no-ops returning false.
    pub fn advance_catchup(&mut self, entries: u64) -> bool {
        if let ReplicaState::Recovering { applied, target } = self.state {
            let applied = applied.saturating_add(entries).min(target);
            self.applied_index = applied;
            if applied >= target {
                self.state = ReplicaState::Healthy;
                return true;
            }
            self.state = ReplicaState::Recovering { applied, target };
        }
        false
    }

    /// The core quarantine rule: only a healthy replica may vote,
    /// acknowledge, or serve reads. A corrupted or still-recovering
    /// replica refuses quorum participation even if asked.
    pub fn may_participate(&self) -> bool {
        self.state == ReplicaState::Healthy
    }
}

/// A modeled cluster: quorum arithmetic over the quarantine rule.
#[derive(Debug, Clone)]
pub struct Cluster {
    pub replicas: Vec<Replica>,
}

impl Cluster {
    pub fn new(replicas: Vec<Replica>) -> Self {
        Cluster { replicas }
    }

    /// Majority size for `n` replicas.
    pub fn quorum_size(n: usize) -> usize {
        n / 2 + 1
    }

    /// Replicas currently allowed to participate.
    pub fn participants(&self) -> usize {
        self.replicas.iter().filter(|r| r.may_participate()).count()
    }

    /// True when enough replicas may participate to form a quorum.
    /// A cluster that has lost its majority to corruption refuses
    /// to commit rather than proceeding on quarantined votes.
    pub fn quorum_available(&self) -> bool {
        self.participants() >= Self::quorum_size(self.replicas.len())
    }

    /// Attempt to commit the entry at `index`: succeeds only with
    /// a live quorum of healthy replicas whose applied index has
    /// reached `index`. Quarantined replicas never count.
    pub fn try_commit(&self, index: u64) -> bool {
        if !self.quorum_available() {
            return false;
        }
        let acked = self
            .replicas
            .iter()
            .filter(|r| r.may_participate() && r.applied_index >= index)
            .count();
        acked >= Self::quorum_size(self.replicas.len())
    }
}

/// A master read lease with a bounded clock-drift guard.
///
/// The master serves local reads under a lease that expires at
/// wall-clock `expiry_ms`. Clocks differ by at most the configured
/// bound; the guard is conservative in the direction of safety
/// (Paxos Made Live §3.4): reads stop at local time
/// `expiry_ms - max_drift_ms`, so even if the local clock runs
/// slow by the full bound, no read is served after the true expiry.
#[derive(Debug, Clone, Copy)]
pub struct MasterLease {
    pub expiry_ms: u64,
    pub max_drift_ms: u64,
}

impl MasterLease {
    /// May the master serve a lease read at local time `now_ms`,
    /// given its current measured drift estimate `drift_ms`?
    /// Refuses when the drift estimate exceeds the bound the lease
    /// was granted under (drift unbounded => no lease reads), and
    /// when the conservatively-adjusted expiry has passed.
    pub fn may_serve_read(&self, now_ms: u64, drift_ms: u64) -> bool {
        if drift_ms > self.max_drift_ms {
            return false;
        }
        now_ms.saturating_add(self.max_drift_ms) < self.expiry_ms
    }

    /// The last local instant at which a read may be served under
    /// this lease, assuming drift stays within the bound.
    pub fn conservative_deadline(&self) -> u64 {
        self.expiry_ms.saturating_sub(self.max_drift_ms)
    }
}
