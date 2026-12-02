//! Bounded graph view over query pages (slice A-GRAPH-9126-02, #10235;
//! design part A §5, statements S5.9 and S5.12).
//!
//! A [`GraphView`] is built from the rows of authorized [`QueryPage`]s
//! and nothing else: there is no second graph store, and the view never
//! claims more than the pages hold. Each row of a one-pattern query that
//! names its subject, predicate and object becomes one asserted edge,
//! carrying the record it was signed in and the evidence that record
//! names. Every node and edge is addressed explicitly.
//!
//! The view says what it cannot show:
//!
//! - **Cycles** are legal in asserted data (part A decision 4). A
//!   depth-first walk in the rows' stable order marks each edge that
//!   closes a cycle as a back reference, and the tree rendering shows a
//!   revisit as a reference instead of expanding it again.
//! - **Unresolved references:** an object reference with no assertion
//!   about it in the pages is `NoReadableAssertions` when the result is
//!   complete, and `NotLoaded` when more rows may follow, so an
//!   incomplete page never reads as a dead end.
//! - **Incomplete results:** a page that is not the last, or a query
//!   that stopped over its step budget, leaves the view marked
//!   [`Completeness::Truncated`] or [`Completeness::Stopped`].
//! - **Policy scope:** assertions in graphs the caller may not read are
//!   never visited by the query, so the view states that it shows only
//!   readable rows rather than guessing what is hidden.
//!
//! Layout is best effort and not part of the result: [`GraphView::lines`]
//! is one plain-text rendering a shell can draw.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::query::{Matched, Query, QueryError, QueryPage, TermPattern};
use super::term::{ObjectRef, Term};
use crate::signed_envelope::EnvelopeId;

/// Longest literal shown in a label, in characters.
pub const LABEL_CHARS: usize = 48;

/// A node's index in [`GraphView::nodes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub usize);

/// An edge's address: the assertion it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeRef {
    /// The record the triple was signed in.
    pub record: EnvelopeId,
    /// Its position in that record.
    pub index: u32,
}

/// What the view knows about a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// The pages hold at least one assertion with this node as subject.
    Expanded,
    /// A literal value, which is never the subject of anything.
    Literal,
    /// An object reference the pages hold no assertion about, and the
    /// result is complete: the caller can read none.
    NoReadableAssertions,
    /// An object reference the pages hold no assertion about, but more
    /// rows may follow: unknown, not empty.
    NotLoaded,
}

/// One node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewNode {
    /// The term the node stands for.
    pub term: Term,
    /// What the view knows about it.
    pub state: NodeState,
}

/// One asserted edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewEdge {
    /// The assertion behind it.
    pub id: EdgeRef,
    /// The subject.
    pub source: NodeId,
    /// The relation.
    pub predicate: Term,
    /// The object.
    pub target: NodeId,
    /// The evidence the record names, if any.
    pub source_record: Option<EnvelopeId>,
    /// True when this edge closes a cycle in the walk order.
    pub back_reference: bool,
}

/// Whether the view holds the whole result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completeness {
    /// The last page was read and reported complete.
    Complete,
    /// More rows follow the last page the view holds.
    Truncated,
    /// The query stopped over its step budget; the rows are partial.
    Stopped {
        /// Steps taken before stopping.
        scanned: u64,
    },
}

/// Why pages cannot be viewed as a graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewError {
    /// The query is not one pattern.
    NotOnePattern,
    /// A triple position is a wildcard or an unprojected variable, so
    /// the rows do not say what it is.
    PositionNotShown(&'static str),
    /// A row's values do not fit the query's projection.
    RowShape,
    /// The pages were read at different snapshot frontiers.
    MixedSnapshots,
    /// A page follows one that reported the result complete.
    PageAfterComplete,
}

impl std::fmt::Display for ViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOnePattern => write!(f, "a graph view needs a one-pattern query"),
            Self::PositionNotShown(which) => {
                write!(f, "the query does not report the {which} of each row")
            }
            Self::RowShape => write!(f, "a row does not match the query's projection"),
            Self::MixedSnapshots => write!(f, "pages come from different snapshots"),
            Self::PageAfterComplete => write!(f, "a page follows the complete one"),
        }
    }
}

impl std::error::Error for ViewError {}

/// Where a triple position's term comes from in each row.
#[derive(Debug, Clone)]
enum Source {
    Fixed(Term),
    Column(usize),
}

fn position(
    query: &Query,
    pattern: Option<&TermPattern>,
    which: &'static str,
) -> Result<Source, ViewError> {
    match pattern {
        Some(TermPattern::Exact(term)) => Ok(Source::Fixed(term.clone())),
        Some(TermPattern::Var(var)) => query
            .projection
            .iter()
            .position(|p| p == var)
            .map(Source::Column)
            .ok_or(ViewError::PositionNotShown(which)),
        None => Err(ViewError::PositionNotShown(which)),
    }
}

fn pick(source: &Source, values: &[Term]) -> Result<Term, ViewError> {
    match source {
        Source::Fixed(term) => Ok(term.clone()),
        Source::Column(i) => values.get(*i).cloned().ok_or(ViewError::RowShape),
    }
}

/// A graph drawn from query pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphView {
    /// Nodes in first-seen order over the rows.
    pub nodes: Vec<ViewNode>,
    /// Edges in row order.
    pub edges: Vec<ViewEdge>,
    /// Whether the rows are the whole result.
    pub completeness: Completeness,
}

impl GraphView {
    /// The view of `pages`, read in order for `query`. Pass the error
    /// that ended paging, if any: a budget stop marks the view
    /// [`Completeness::Stopped`]; any other error is the caller's to
    /// report, and the view stays truncated.
    ///
    /// # Errors
    ///
    /// [`ViewError`] when the query does not name an edge in each row,
    /// or the pages do not belong together.
    pub fn build(
        query: &Query,
        pages: &[QueryPage],
        stopped: Option<&QueryError>,
    ) -> Result<Self, ViewError> {
        let [pattern] = query.patterns.as_slice() else {
            return Err(ViewError::NotOnePattern);
        };
        let subject = position(query, pattern.subject.as_ref(), "subject")?;
        let predicate = position(query, pattern.predicate.as_ref(), "predicate")?;
        let object = position(query, pattern.object.as_ref(), "object")?;

        if pages.windows(2).any(|w| w[0].snapshot != w[1].snapshot) {
            return Err(ViewError::MixedSnapshots);
        }
        if let Some(i) = pages.iter().position(|p| p.complete)
            && i + 1 < pages.len()
        {
            return Err(ViewError::PageAfterComplete);
        }

        let mut nodes: Vec<ViewNode> = Vec::new();
        let mut index: BTreeMap<Vec<u8>, NodeId> = BTreeMap::new();
        let mut node_for = |term: Term| -> NodeId {
            let key = term.to_bytes().unwrap_or_default();
            *index.entry(key).or_insert_with(|| {
                nodes.push(ViewNode {
                    term,
                    state: NodeState::Literal,
                });
                NodeId(nodes.len() - 1)
            })
        };

        let mut edges = Vec::new();
        for row in pages.iter().flat_map(|p| &p.rows) {
            let [Matched {
                record,
                index: at,
                source_record,
            }] = row.matched.as_slice()
            else {
                return Err(ViewError::RowShape);
            };
            if row.values.len() != query.projection.len() {
                return Err(ViewError::RowShape);
            }
            let source = node_for(pick(&subject, &row.values)?);
            let target = node_for(pick(&object, &row.values)?);
            edges.push(ViewEdge {
                id: EdgeRef {
                    record: *record,
                    index: *at,
                },
                source,
                predicate: pick(&predicate, &row.values)?,
                target,
                source_record: *source_record,
                back_reference: false,
            });
        }

        let completeness = match (stopped, pages.last()) {
            (Some(QueryError::BudgetExceeded { scanned }), _) => Completeness::Stopped {
                scanned: *scanned,
            },
            (None, Some(last)) if last.complete => Completeness::Complete,
            _ => Completeness::Truncated,
        };
        let unresolved = if completeness == Completeness::Complete {
            NodeState::NoReadableAssertions
        } else {
            NodeState::NotLoaded
        };
        for (i, node) in nodes.iter_mut().enumerate() {
            node.state = if edges.iter().any(|e| e.source == NodeId(i)) {
                NodeState::Expanded
            } else if matches!(node.term, Term::Object(_)) {
                unresolved
            } else {
                NodeState::Literal
            };
        }

        let mut view = Self {
            nodes,
            edges,
            completeness,
        };
        view.mark_back_references();
        Ok(view)
    }

    /// Edge indexes leaving each node, in row order.
    fn out_edges(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.nodes.len()];
        for (i, edge) in self.edges.iter().enumerate() {
            out[edge.source.0].push(i);
        }
        out
    }

    /// Depth-first from each unvisited node in first-seen order; an edge
    /// to a node still on the walk's stack closes a cycle.
    fn mark_back_references(&mut self) {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            New,
            OnStack,
            Done,
        }
        let out = self.out_edges();
        let mut mark = vec![Mark::New; self.nodes.len()];
        for root in 0..self.nodes.len() {
            if mark[root] != Mark::New {
                continue;
            }
            // (node, next out-edge position) frames: no recursion depth.
            let mut stack = vec![(root, 0usize)];
            mark[root] = Mark::OnStack;
            while let Some(frame) = stack.last_mut() {
                let node = frame.0;
                if let Some(&edge) = out[node].get(frame.1) {
                    frame.1 += 1;
                    let target = self.edges[edge].target.0;
                    match mark[target] {
                        Mark::OnStack => self.edges[edge].back_reference = true,
                        Mark::New => {
                            mark[target] = Mark::OnStack;
                            stack.push((target, 0));
                        }
                        Mark::Done => {}
                    }
                } else {
                    mark[node] = Mark::Done;
                    stack.pop();
                }
            }
        }
    }

    /// A short label for a node: literals as text or hex, references by
    /// their content id.
    #[must_use]
    pub fn label(&self, node: NodeId) -> String {
        term_label(&self.nodes[node.0].term)
    }

    /// One plain-text rendering: a header with the view's scope and
    /// completeness, then each tree from a node nothing points at (or
    /// the first unvisited node, for a cycle with no entry), with every
    /// revisit shown as a reference.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "graph view: {} nodes, {} edges, readable rows only",
            self.nodes.len(),
            self.edges.len()
        )];
        lines.push(match self.completeness {
            Completeness::Complete => "complete".to_owned(),
            Completeness::Truncated => "incomplete: more rows follow".to_owned(),
            Completeness::Stopped { scanned } => {
                format!("incomplete: stopped over budget after {scanned} steps")
            }
        });
        let out = self.out_edges();
        let mut pointed_at = vec![false; self.nodes.len()];
        for edge in self.edges.iter().filter(|e| !e.back_reference) {
            pointed_at[edge.target.0] = true;
        }
        let mut shown = vec![false; self.nodes.len()];
        let roots: Vec<usize> = (0..self.nodes.len())
            .filter(|&n| !pointed_at[n] && !out[n].is_empty())
            .chain(0..self.nodes.len())
            .collect();
        for root in roots {
            if shown[root] || out[root].is_empty() {
                continue;
            }
            shown[root] = true;
            lines.push(self.node_text(NodeId(root)));
            let mut stack = vec![(root, 0usize, 1usize)];
            while let Some(frame) = stack.last_mut() {
                let (node, depth) = (frame.0, frame.2);
                let Some(&edge) = out[node].get(frame.1) else {
                    stack.pop();
                    continue;
                };
                frame.1 += 1;
                let e = &self.edges[edge];
                let target = e.target.0;
                let mut line = format!(
                    "{}-{}-> ",
                    "  ".repeat(depth),
                    term_label(&e.predicate)
                );
                if e.back_reference {
                    let _ = write!(line, "cycle back to {}", self.label(e.target));
                } else if shown[target] && !out[target].is_empty() {
                    let _ = write!(line, "see {} above", self.label(e.target));
                } else {
                    line.push_str(&self.node_text(e.target));
                }
                let _ = write!(line, "  {}", provenance(e));
                lines.push(line);
                if !e.back_reference && !shown[target] && !out[target].is_empty() {
                    shown[target] = true;
                    stack.push((target, 0, depth + 1));
                }
            }
        }
        lines
    }

    fn node_text(&self, node: NodeId) -> String {
        let label = self.label(node);
        match self.nodes[node.0].state {
            NodeState::Expanded | NodeState::Literal => label,
            NodeState::NoReadableAssertions => format!("{label} (no readable assertions)"),
            NodeState::NotLoaded => format!("{label} (not loaded)"),
        }
    }
}

fn short(record: &EnvelopeId) -> String {
    record.content_id().digest()[..4]
        .iter()
        .fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn provenance(edge: &ViewEdge) -> String {
    let mut text = format!("[record {}#{}", short(&edge.id.record), edge.id.index);
    if let Some(source) = &edge.source_record {
        let _ = write!(text, ", source {}", short(source));
    }
    text.push(']');
    text
}

/// A label for a term: printable text in quotes, other bytes as hex,
/// object references by their id.
#[must_use]
pub fn term_label(term: &Term) -> String {
    match term {
        Term::Typed { bytes, .. } => match std::str::from_utf8(bytes) {
            Ok(text) if !text.is_empty() => {
                let clean: String = text
                    .chars()
                    .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
                    .collect();
                if clean.chars().count() > LABEL_CHARS {
                    let cut: String = clean.chars().take(LABEL_CHARS - 1).collect();
                    format!("\"{cut}…\"")
                } else {
                    format!("\"{clean}\"")
                }
            }
            _ => {
                let hex = bytes.iter().take(16).fold(String::new(), |mut s, b| {
                    let _ = write!(s, "{b:02x}");
                    s
                });
                let more = if bytes.len() > 16 { "…" } else { "" };
                format!("0x{hex}{more}")
            }
        },
        Term::Object(ObjectRef::Content(id)) => id.to_string(),
        Term::Object(ObjectRef::Envelope(id)) => id.content_id().to_string(),
    }
}
