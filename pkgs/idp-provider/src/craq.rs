//! Chain replication / CRAQ simulation contract (issue
//! #24968). Oracle: the CRAQ paper (Terrace & Freedman,
//! "Object Storage on CRAQ", USENIX ATC 2009) — writes travel
//! down a chain of replicas head → tail, creating a *dirty*
//! (uncommitted) version at each node they pass; a write is
//! committed once it reaches the tail, and a commit
//! acknowledgement then travels back up the chain tail → head,
//! marking each node's version *clean*. A node whose newest
//! version is dirty cannot know locally whether that version is
//! the latest committed one, so a CRAQ read at such a node first
//! issues a *version query* to the tail and serves the newest
//! committed version; a read at a node whose newest version is
//! clean is served locally with no query.
//!
//! This module is the executable, deterministic form of that
//! protocol: an in-memory chain, one explicit step at a time (no
//! threads, no randomness — "concurrent writes" are writes in
//! flight at different chain positions, and dropped reverse-acks
//! are scripted by the caller). It compares the two read
//! strategies the issue names:
//!
//! - [`ReadStrategy::LocalOnly`] — serve the newest local
//!   version, dirty or not (the tail-of-chain local read). Fast,
//!   but it can serve an uncommitted version, and while acks are
//!   outstanding it cannot distinguish committed from pending.
//! - [`ReadStrategy::VersionQuery`] — the CRAQ read: serve the
//!   newest local version when it is clean; when it is dirty,
//!   query the tail for the newest committed version and serve
//!   that instead. It never serves an uncommitted version.
//!
//! It is deliberately transport-free so the contract can be
//! tested in the crate's normal test path.

use std::collections::BTreeMap;

/// State of one replicated version at one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionState {
    /// Present locally but not yet known to be committed: the
    /// write has passed through, its reverse-ack has not.
    Dirty,
    /// Known committed: the reverse-ack has reached this node
    /// (or the node is the tail, which commits on arrival).
    Clean,
}

/// Which read path a client uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadStrategy {
    /// Serve the newest local version regardless of its dirty
    /// flag.
    LocalOnly,
    /// CRAQ: on a dirty newest version, query the tail for the
    /// newest committed version and serve that.
    VersionQuery,
}

/// The result of one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOutcome {
    /// Version served.
    pub version: u64,
    /// Value served.
    pub value: u64,
    /// True when the served version was dirty at the serving
    /// node — i.e. the read returned data not known to be
    /// committed. Only [`ReadStrategy::LocalOnly`] can do this.
    pub uncommitted: bool,
    /// True when the served version is older than the newest
    /// version committed anywhere (the tail's commit point).
    pub stale: bool,
    /// True when the read issued a version query to the tail.
    pub queried_tail: bool,
}

/// Outcome of one reverse-ack step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckStep {
    /// The ack advanced one node toward the head and cleaned
    /// that node's version.
    Advanced,
    /// The ack message was dropped (scripted by the caller):
    /// no node changed state and the ack stays where it was,
    /// so it can be retransmitted.
    Dropped,
    /// No ack is in flight (the write has not reached the tail
    /// yet, or its ack already reached the head).
    Idle,
}

#[derive(Debug, Clone)]
struct Node {
    versions: BTreeMap<u64, (u64, VersionState)>,
}

impl Node {
    fn newest(&self) -> Option<(u64, u64, VersionState)> {
        self.versions
            .iter()
            .next_back()
            .map(|(v, (value, state))| (*v, *value, *state))
    }
}

/// One write travelling the chain.
#[derive(Debug, Clone)]
struct InFlight {
    version: u64,
    value: u64,
    /// Node index the write has most recently been applied to.
    at: usize,
    /// Node index the reverse-ack has most recently cleaned;
    /// `None` until the write reaches the tail.
    ack_at: Option<usize>,
}

/// A deterministic chain-replication cluster: `len` nodes,
/// index 0 is the head, index `len - 1` is the tail. A single
/// key is modelled; versions are issued in write order starting
/// at 1, and version 0 is the initial empty value present,
/// clean, at every node.
#[derive(Debug, Clone)]
pub struct Cluster {
    nodes: Vec<Node>,
    next_version: u64,
    /// Newest version known committed (reached the tail).
    committed: u64,
    writes: Vec<InFlight>,
}

impl Cluster {
    /// A chain of `len` nodes (at least 2), every node holding
    /// only the initial clean version 0 with value 0.
    pub fn new(len: usize) -> Self {
        assert!(len >= 2, "a chain needs at least a head and a tail");
        let nodes = (0..len)
            .map(|_| Node {
                versions: BTreeMap::from([(0, (0, VersionState::Clean))]),
            })
            .collect();
        Cluster {
            nodes,
            next_version: 1,
            committed: 0,
            writes: Vec::new(),
        }
    }

    /// Number of nodes in the chain.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True when the chain has no nodes — impossible by
    /// construction; present so `len` has its conventional pair.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The newest version committed anywhere (the tail's commit
    /// point). Reads serving anything older are stale; reads
    /// serving anything newer have read uncommitted data.
    pub fn latest_committed(&self) -> u64 {
        self.committed
    }

    /// Begin a write of `value` at the head: the new version is
    /// applied, dirty, at the head only. Returns the version.
    /// Writes may be begun while earlier writes are still in
    /// flight — that is the concurrent-writes case.
    pub fn begin_write(&mut self, value: u64) -> u64 {
        let version = self.next_version;
        self.next_version += 1;
        self.nodes[0]
            .versions
            .insert(version, (value, VersionState::Dirty));
        self.writes.push(InFlight {
            version,
            value,
            at: 0,
            ack_at: None,
        });
        version
    }

    /// Advance the oldest in-flight write one node toward the
    /// tail, applying its version, dirty, at that node. When
    /// the write reaches the tail it becomes committed and its
    /// reverse-ack starts at the tail (the tail's own copy is
    /// clean from that moment). Returns false when no write is
    /// still travelling down the chain.
    pub fn step_write(&mut self) -> bool {
        // Writes travel in order: always advance the oldest
        // write that has not reached the tail yet (reaching the
        // tail is what sets `ack_at`).
        let Some(w) = self.writes.iter_mut().find(|w| w.ack_at.is_none()) else {
            return false;
        };
        w.at += 1;
        let at = w.at;
        let (version, value) = (w.version, w.value);
        let is_tail = at + 1 == self.nodes.len();
        let state = if is_tail {
            VersionState::Clean
        } else {
            VersionState::Dirty
        };
        self.nodes[at].versions.insert(version, (value, state));
        if is_tail {
            w.ack_at = Some(at);
            self.committed = self.committed.max(version);
        }
        true
    }

    /// Advance the oldest outstanding reverse-ack one node
    /// toward the head, cleaning that node's copy of the
    /// version. When `drop` is true the ack message is lost
    /// instead: nothing changes and the same ack can be
    /// retransmitted by a later call — the dropped-reverse-ack
    /// case, in which nodes stay dirty after the write has
    /// committed at the tail.
    pub fn step_ack(&mut self, drop: bool) -> AckStep {
        let Some(w) = self
            .writes
            .iter_mut()
            .find(|w| matches!(w.ack_at, Some(a) if a > 0))
        else {
            return AckStep::Idle;
        };
        if drop {
            return AckStep::Dropped;
        }
        let a = w.ack_at.expect("checked above");
        let target = a - 1;
        let (version, value) = (w.version, w.value);
        self.nodes[target]
            .versions
            .insert(version, (value, VersionState::Clean));
        w.ack_at = Some(target);
        AckStep::Advanced
    }

    /// True when every write has reached the tail and every
    /// reverse-ack has reached the head: the chain is fully
    /// clean and converged.
    pub fn converged(&self) -> bool {
        self.writes.iter().all(|w| w.ack_at == Some(0))
            && self
                .nodes
                .iter()
                .all(|n| n.versions.values().all(|(_, s)| *s == VersionState::Clean))
    }

    /// The state of `version` at node `node`, or `None` when
    /// the write has not reached that node yet.
    pub fn version_state(&self, node: usize, version: u64) -> Option<VersionState> {
        self.nodes[node]
            .versions
            .get(&version)
            .map(|(_, state)| *state)
    }

    /// Read from node `node` under `strategy`. See the module
    /// docs for the two strategies' guarantees.
    pub fn read(&self, node: usize, strategy: ReadStrategy) -> ReadOutcome {
        let (version, value, state) = self.nodes[node]
            .newest()
            .expect("every node holds at least version 0");
        match strategy {
            ReadStrategy::LocalOnly => ReadOutcome {
                version,
                value,
                uncommitted: state == VersionState::Dirty,
                stale: version < self.committed,
                queried_tail: false,
            },
            ReadStrategy::VersionQuery => {
                if state == VersionState::Clean {
                    ReadOutcome {
                        version,
                        value,
                        uncommitted: false,
                        stale: version < self.committed,
                        queried_tail: false,
                    }
                } else {
                    // Dirty newest version: ask the tail for the
                    // newest committed version and serve that
                    // version's value as held locally — writes
                    // travel in order, so a node holding a dirty
                    // version also holds every older version.
                    let target = self.committed;
                    let (tvalue, _) = self.nodes[node]
                        .versions
                        .get(&target)
                        .copied()
                        .expect("in-order propagation: committed versions are held");
                    ReadOutcome {
                        version: target,
                        value: tvalue,
                        uncommitted: false,
                        stale: false,
                        queried_tail: true,
                    }
                }
            }
        }
    }
}
