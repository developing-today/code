//! Capability-masked `GraphAcceleratorPort` reference implementation
//! (#21500, IDEA-0557, first code slice).
//!
//! The SuiteSparse:GraphBLAS + `LAGraph` FFI prototype is future work.
//! What any accelerator backend must guarantee, FFI or not, is the
//! masking discipline this module implements as the reference port:
//!
//! - **Pre-algorithm edge masking.** A [`MaskedMatrix`] is built from a
//!   snapshot by keeping an edge only when its assertion lives in a
//!   graph the caller's [`GraphReadPolicy`] may read *and* that graph
//!   belongs to the requested [`VisibilityScope`]. Masking happens
//!   before any algorithm runs, never as an output filter, so an
//!   unauthorized edge cannot influence a result through an
//!   intermediate node, a path, or a rank contribution.
//! - **Staleness binding.** The matrix records the visible frontier of
//!   the snapshot it was built from and the policy's authority
//!   generation (its policy epoch). Every analytic re-checks both
//!   against the caller's current snapshot and policy and refuses with
//!   [`AccelError::StaleMask`] when either moved: a revocation or a new
//!   assertion invalidates the mask instead of being silently outlived
//!   by it.
//!
//! The reference analytics are node degrees, bounded reachability, and
//! a capped power-iteration `PageRank`. They are deliberately ordinary;
//! the port is the masking contract, and a `GraphBLAS` backend is
//! expected to sit behind the same [`GraphAcceleratorPort`] surface.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fmt;

use super::cursor::Frontier;
use super::query::{GraphReadPolicy, Snapshot};
use super::term::Term;
use crate::signed_envelope::LogicalGraphId;

/// Most `PageRank` iterations one analytic run may take.
pub const MAX_PAGERANK_ITERATIONS: u32 = 100;

/// The partition a masked matrix is built for: the logical graphs whose
/// readable edges may enter the matrix at all. A readable graph outside
/// the scope contributes nothing, exactly like an unreadable one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityScope {
    /// The graphs in the partition.
    pub graphs: HashSet<LogicalGraphId>,
}

impl VisibilityScope {
    /// A scope of exactly `graphs`.
    #[must_use]
    pub fn new(graphs: impl IntoIterator<Item = LogicalGraphId>) -> Self {
        Self {
            graphs: graphs.into_iter().collect(),
        }
    }

    /// Whether `graph` is in the partition.
    #[must_use]
    pub fn contains(&self, graph: &LogicalGraphId) -> bool {
        self.graphs.contains(graph)
    }
}

fn bytes(term: &Term) -> Vec<u8> {
    term.to_bytes().unwrap_or_default()
}

/// A masked adjacency matrix over snapshot terms, in stable node order
/// (by canonical term bytes). Only masked-in edges exist in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedMatrix {
    frontier: Frontier,
    policy_epoch: u64,
    nodes: Vec<Term>,
    index: BTreeMap<Vec<u8>, usize>,
    /// Out-edges per node index, sorted, deduplicated.
    out_edges: Vec<Vec<usize>>,
    edge_count: usize,
}

impl MaskedMatrix {
    /// Builds the masked matrix for `scope` from `snapshot` under
    /// `policy`: an assertion contributes its subject→object edge only
    /// when its graph is in scope and readable.
    #[must_use]
    pub fn build(
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        scope: &VisibilityScope,
    ) -> Self {
        let mut terms: BTreeMap<Vec<u8>, Term> = BTreeMap::new();
        let mut edges: BTreeSet<(Vec<u8>, Vec<u8>)> = BTreeSet::new();
        for assertion in snapshot.stored_assertions() {
            if !scope.contains(&assertion.graph) || !policy.may_read(&assertion.graph) {
                continue;
            }
            let subject = bytes(&assertion.triple.subject);
            let object = bytes(&assertion.triple.object);
            terms
                .entry(subject.clone())
                .or_insert_with(|| assertion.triple.subject.clone());
            terms
                .entry(object.clone())
                .or_insert_with(|| assertion.triple.object.clone());
            edges.insert((subject, object));
        }
        let nodes: Vec<Term> = terms.values().cloned().collect();
        let index: BTreeMap<Vec<u8>, usize> = terms
            .keys()
            .enumerate()
            .map(|(at, key)| (key.clone(), at))
            .collect();
        let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for (subject, object) in &edges {
            out_edges[index[subject]].push(index[object]);
        }
        Self {
            frontier: snapshot.visible_frontier(policy),
            policy_epoch: policy.authority_generation(),
            nodes,
            index,
            out_edges,
            edge_count: edges.len(),
        }
    }

    /// The frontier of the readable snapshot this matrix was built at.
    #[must_use]
    pub const fn frontier(&self) -> Frontier {
        self.frontier
    }

    /// The policy epoch (authority generation) this matrix was built
    /// under.
    #[must_use]
    pub const fn policy_epoch(&self) -> u64 {
        self.policy_epoch
    }

    /// Nodes in the matrix, in stable order.
    #[must_use]
    pub fn nodes(&self) -> &[Term] {
        &self.nodes
    }

    /// How many masked-in edges the matrix carries.
    #[must_use]
    pub const fn edge_count(&self) -> usize {
        self.edge_count
    }

    fn node_index(&self, term: &Term) -> Option<usize> {
        self.index.get(&bytes(term)).copied()
    }

    fn check_fresh(
        &self,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
    ) -> Result<(), AccelError> {
        if policy.authority_generation() != self.policy_epoch
            || snapshot.visible_frontier(policy) != self.frontier
        {
            return Err(AccelError::StaleMask);
        }
        Ok(())
    }
}

/// One node's masked degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Degree {
    /// Edges out of the node.
    pub out_degree: u32,
    /// Edges into the node.
    pub in_degree: u32,
}

/// Why an analytic was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccelError {
    /// The mask was built at another frontier or policy epoch.
    StaleMask,
    /// The named term is not a node of the masked matrix.
    UnknownNode,
    /// A requested bound is zero or over its ceiling.
    LimitExceeded(&'static str),
}

impl AccelError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::StaleMask => "stale_mask",
            Self::UnknownNode => "unknown_node",
            Self::LimitExceeded(_) => "limit_exceeded",
        }
    }
}

impl fmt::Display for AccelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleMask => write!(f, "masked matrix is stale: rebuild it"),
            Self::UnknownNode => write!(f, "term is not a node of the masked matrix"),
            Self::LimitExceeded(why) => write!(f, "accelerator limit exceeded: {why}"),
        }
    }
}

impl std::error::Error for AccelError {}

/// The accelerator port: analytics over a [`MaskedMatrix`], each
/// refusing a stale mask before it computes anything.
pub trait GraphAcceleratorPort {
    /// Masked in/out degree of every node, in node order.
    ///
    /// # Errors
    ///
    /// [`AccelError::StaleMask`] when the mask no longer matches the
    /// caller's snapshot and policy epoch.
    fn degrees(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<(Term, Degree)>, AccelError>;

    /// Nodes reachable from `start` over masked edges within
    /// `max_hops`, in stable order, `start` included.
    ///
    /// # Errors
    ///
    /// [`AccelError::StaleMask`], [`AccelError::UnknownNode`] when
    /// `start` is not a masked node, or
    /// [`AccelError::LimitExceeded`] for a zero hop bound.
    fn reachable(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        start: &Term,
        max_hops: u32,
    ) -> Result<Vec<Term>, AccelError>;

    /// `PageRank` over masked edges only, by power iteration. Ranks sum
    /// to 1 (within float rounding) whenever the matrix has nodes.
    ///
    /// # Errors
    ///
    /// [`AccelError::StaleMask`], or [`AccelError::LimitExceeded`]
    /// when `iterations` is zero or over
    /// [`MAX_PAGERANK_ITERATIONS`].
    fn page_rank(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        iterations: u32,
    ) -> Result<Vec<(Term, f64)>, AccelError>;
}

/// The pure-Rust reference port. A `GraphBLAS` backend replaces this
/// implementation, not the masking contract above it.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReferenceAccelerator;

impl GraphAcceleratorPort for ReferenceAccelerator {
    fn degrees(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
    ) -> Result<Vec<(Term, Degree)>, AccelError> {
        matrix.check_fresh(snapshot, policy)?;
        let mut in_degree = vec![0_u32; matrix.nodes.len()];
        for targets in &matrix.out_edges {
            for &target in targets {
                in_degree[target] += 1;
            }
        }
        Ok(matrix
            .nodes
            .iter()
            .enumerate()
            .map(|(at, term)| {
                (
                    term.clone(),
                    Degree {
                        out_degree: u32::try_from(matrix.out_edges[at].len()).unwrap_or(u32::MAX),
                        in_degree: in_degree[at],
                    },
                )
            })
            .collect())
    }

    fn reachable(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        start: &Term,
        max_hops: u32,
    ) -> Result<Vec<Term>, AccelError> {
        matrix.check_fresh(snapshot, policy)?;
        if max_hops == 0 {
            return Err(AccelError::LimitExceeded("max_hops must be at least 1"));
        }
        let start = matrix.node_index(start).ok_or(AccelError::UnknownNode)?;
        let mut seen: BTreeSet<usize> = BTreeSet::from([start]);
        let mut queue: VecDeque<(usize, u32)> = VecDeque::from([(start, 0)]);
        while let Some((node, hops)) = queue.pop_front() {
            if hops == max_hops {
                continue;
            }
            for &next in &matrix.out_edges[node] {
                if seen.insert(next) {
                    queue.push_back((next, hops + 1));
                }
            }
        }
        Ok(seen.iter().map(|&at| matrix.nodes[at].clone()).collect())
    }

    // PageRank is f64 math by design: the counts converted here are
    // lengths of in-memory node/edge collections, far below the 2^53
    // exact-integer limit of f64, and the iteration is approximate
    // regardless. There is no more precise conversion to make.
    #[allow(clippy::cast_precision_loss)] // in-memory counts in f64 math - see #30152
    fn page_rank(
        &self,
        matrix: &MaskedMatrix,
        snapshot: &Snapshot,
        policy: &dyn GraphReadPolicy,
        iterations: u32,
    ) -> Result<Vec<(Term, f64)>, AccelError> {
        matrix.check_fresh(snapshot, policy)?;
        if iterations == 0 || iterations > MAX_PAGERANK_ITERATIONS {
            return Err(AccelError::LimitExceeded(
                "iterations outside 1 to MAX_PAGERANK_ITERATIONS",
            ));
        }
        let n = matrix.nodes.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        let damping = 0.85_f64;
        let base = (1.0 - damping) / n as f64;
        let mut rank = vec![1.0 / n as f64; n];
        for _ in 0..iterations {
            // Dangling nodes distribute their rank over all nodes, so
            // total rank is preserved.
            let dangling: f64 = matrix
                .out_edges
                .iter()
                .zip(&rank)
                .filter(|(targets, _)| targets.is_empty())
                .map(|(_, &r)| r)
                .sum();
            let mut next = vec![base + damping * dangling / n as f64; n];
            for (source, targets) in matrix.out_edges.iter().enumerate() {
                if targets.is_empty() {
                    continue;
                }
                let share = damping * rank[source] / targets.len() as f64;
                for &target in targets {
                    next[target] += share;
                }
            }
            rank = next;
        }
        Ok(matrix.nodes.iter().cloned().zip(rank).collect())
    }
}
