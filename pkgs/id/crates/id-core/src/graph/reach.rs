//! Bounded transitive closure over a graph snapshot (#21524, IDEA-0570,
//! first slice).
//!
//! [`reach`] evaluates the linear recursive Datalog program
//!
//! ```text
//! reach(Y, 1) :- edge(start, Y).
//! reach(Y, H + 1) :- reach(X, H), H < max_hops, edge(X, Y).
//! ```
//!
//! where `edge(X, Y)` is an assertion `X predicate Y` (forward) or
//! `Y predicate X` (backward) in a readable graph, optionally restricted
//! to one named graph. It answers transitive-closure questions such as
//! `succeeds*`, `contains*` or a dependency or delegation DAG walk
//! without the caller issuing one query per hop.
//!
//! The base relation is capability-filtered exactly as [`super::query`]
//! filters it: assertions in graphs the policy cannot read are never
//! visited, so they change neither the result, nor its frontier, nor its
//! cost. A named graph the policy denies is refused under
//! [`DisclosureProfile::DiscloseUnauthorized`] and treated as empty under
//! [`DisclosureProfile::LowDisclosure`].
//!
//! Evaluation is bounded three ways, each capped by an operator
//! [`ReachLimits`] the request cannot raise:
//!
//! - `max_hops` bounds recursion depth. Stopping at the bound is part of
//!   the answer: [`Reach::closed`] says whether the closure was exhausted
//!   before it, so a caller can tell "nothing further" from "not looked";
//! - `max_derived` bounds how many nodes may be derived; deriving more
//!   fails with [`ReachError::DerivedExceeded`];
//! - `max_steps` bounds index steps (one per candidate assertion read);
//!   running past it fails with [`ReachError::BudgetExceeded`].
//!
//! Neither failure returns a partial result that could look complete.
//!
//! Evaluation is semi-naive breadth-first search: each hop expands only
//! the nodes first derived at the previous hop, so every node is
//! expanded once and a cycle cannot loop. Nodes come out in one stable
//! order: by hop, then in the order they were derived, where each node's
//! candidates are read in assertion-key order. Every derived node carries
//! the hop it was first reached at and the assertion that first reached
//! it, with its provenance.

use std::collections::HashSet;
use std::fmt;

use super::cursor::Frontier;
use super::query::{Cost, DisclosureProfile, GraphReadPolicy, Matched, OBJECT, SUBJECT, Snapshot};
use super::term::Term;
use crate::signed_envelope::LogicalGraphId;

/// Which way edges are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReachDirection {
    /// From subject to object: what `start` reaches.
    Forward,
    /// From object to subject: what reaches `start`.
    Backward,
}

/// Operator-validated recursion ceilings. Requests cannot raise them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReachLimits {
    /// Deepest recursion, in hops.
    pub max_hops: u32,
    /// Most nodes one evaluation may derive.
    pub max_derived: u32,
    /// Most index steps one evaluation may take.
    pub max_steps: u64,
}

impl ReachLimits {
    /// The initial deployment ceilings.
    pub const INITIAL: Self = Self {
        max_hops: 32,
        max_derived: 10_000,
        max_steps: 1_000_000,
    };
}

/// One reachability request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachQuery {
    /// The node the closure starts from. It is never itself reported,
    /// even when a cycle leads back to it.
    pub start: Term,
    /// The edge predicate followed at every hop.
    pub predicate: Term,
    /// Restricts edges to one logical graph.
    pub graph: Option<LogicalGraphId>,
    /// Which way edges are followed.
    pub direction: ReachDirection,
    /// Deepest recursion asked for; `None` takes the ceiling.
    pub max_hops: Option<u32>,
}

/// One derived node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reached {
    /// The node.
    pub node: Term,
    /// The fewest hops from `start`.
    pub hops: u32,
    /// The assertion that first derived it.
    pub via: Matched,
}

/// The closure, as far as it was evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    /// Every derived node, by hop and then derivation order.
    pub reached: Vec<Reached>,
    /// True when the closure was exhausted within the hop bound; false
    /// when nodes derived at the bound were left unexpanded, so more
    /// nodes may lie beyond it.
    pub closed: bool,
    /// The frontier of the readable subgraph it was read at.
    pub snapshot: Frontier,
    /// What it cost; `returned` counts derived nodes.
    pub cost: Cost,
}

/// Why a reachability request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachError {
    /// The request asks for zero hops or more than the ceiling allows.
    InvalidRequest(&'static str),
    /// The request names a graph the caller may not read.
    UnauthorizedGraph,
    /// Evaluation derived more nodes than the ceiling allows.
    DerivedExceeded {
        /// Nodes derived before stopping.
        derived: u32,
    },
    /// Evaluation ran past the step budget.
    BudgetExceeded {
        /// Steps taken before stopping.
        scanned: u64,
    },
}

impl ReachError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_request",
            Self::UnauthorizedGraph => "unauthorized_graph",
            Self::DerivedExceeded { .. } => "derived_exceeded",
            Self::BudgetExceeded { .. } => "budget_exceeded",
        }
    }
}

impl fmt::Display for ReachError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRequest(why) => write!(f, "invalid reachability request: {why}"),
            Self::UnauthorizedGraph => {
                write!(f, "reachability names a graph the caller may not read")
            }
            Self::DerivedExceeded { derived } => {
                write!(
                    f,
                    "reachability stopped after deriving {derived} nodes, over the ceiling"
                )
            }
            Self::BudgetExceeded { scanned } => {
                write!(f, "reachability stopped after {scanned} steps, over budget")
            }
        }
    }
}

impl std::error::Error for ReachError {}

/// Evaluates the bounded closure of `query` over `snapshot`.
///
/// # Errors
///
/// [`ReachError`] for a hop bound of zero or over the ceiling, an
/// unreadable named graph, or a blown derivation or step ceiling.
pub fn reach(
    query: &ReachQuery,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    limits: &ReachLimits,
) -> Result<Reach, ReachError> {
    let max_hops = query.max_hops.unwrap_or(limits.max_hops);
    if max_hops == 0 || max_hops > limits.max_hops {
        return Err(ReachError::InvalidRequest(
            "max_hops must be 1 to the ceiling",
        ));
    }
    let named_unreadable = query.graph.as_ref().is_some_and(|g| !policy.may_read(g));
    if named_unreadable && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
        return Err(ReachError::UnauthorizedGraph);
    }
    let readable = snapshot.readable_graphs(policy);
    let frontier = snapshot.frontier_for_graphs(&readable);
    let graphs: Vec<[u8; 32]> = match &query.graph {
        _ if named_unreadable => Vec::new(),
        Some(graph) => readable
            .iter()
            .copied()
            .filter(|g| g == graph.as_bytes())
            .collect(),
        None => readable,
    };
    let from = match query.direction {
        ReachDirection::Forward => SUBJECT,
        ReachDirection::Backward => OBJECT,
    };
    let start = query.start.to_bytes().unwrap_or_default();

    let mut seen: HashSet<Vec<u8>> = HashSet::from([start.clone()]);
    let mut reached: Vec<Reached> = Vec::new();
    let mut layer: Vec<Vec<u8>> = vec![start];
    let mut scanned = 0_u64;
    let mut hops = 0_u32;
    while !layer.is_empty() && hops < max_hops {
        hops += 1;
        let mut next = Vec::new();
        for node in &layer {
            for &at in snapshot
                .term_lists(from, node, &graphs)
                .into_iter()
                .flatten()
            {
                scanned += 1;
                if scanned > limits.max_steps {
                    return Err(ReachError::BudgetExceeded { scanned });
                }
                let assertion = snapshot.assertion_at(at);
                if assertion.triple.predicate != query.predicate {
                    continue;
                }
                let target = match query.direction {
                    ReachDirection::Forward => &assertion.triple.object,
                    ReachDirection::Backward => &assertion.triple.subject,
                };
                let bytes = target.to_bytes().unwrap_or_default();
                if !seen.insert(bytes.clone()) {
                    continue;
                }
                let derived = u32::try_from(reached.len()).unwrap_or(u32::MAX);
                if derived >= limits.max_derived {
                    return Err(ReachError::DerivedExceeded {
                        derived: derived.saturating_add(1),
                    });
                }
                reached.push(Reached {
                    node: target.clone(),
                    hops,
                    via: Matched {
                        record: assertion.record,
                        index: assertion.index,
                        source_record: assertion.source_record,
                    },
                });
                next.push(bytes);
            }
        }
        layer = next;
    }
    Ok(Reach {
        closed: layer.is_empty(),
        snapshot: frontier,
        cost: Cost {
            scanned,
            returned: u32::try_from(reached.len()).unwrap_or(u32::MAX),
        },
        reached,
    })
}
