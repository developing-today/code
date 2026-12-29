//! Optional graph viewer command (slice A-GRAPH-9126-02, issue #10235;
//! design part A §5, statements S5.9 and S5.12).
//!
//! The command reads a neighbourhood through the authorized paged query
//! API ([`id_core::graph::query::run`]) and builds an
//! [`id_core::graph::view::GraphView`] from those pages alone, so the shell
//! keeps no second graph store. It reads at most a caller-chosen number
//! of pages: when more rows remain the view says it is truncated, and
//! when the query stops over its step budget the view says so instead
//! of showing a partial picture as the whole graph. Cycles, provenance
//! and references nothing readable describes are marked by the view;
//! [`GraphViewReport::lines`] is the text the shell draws.

use std::fmt;

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, run,
};
use id_core::graph::view::{Completeness, GraphView, ViewError};

/// Fewest pages a command may read; one page is always needed.
pub const MIN_PAGES: usize = 1;

/// Why the graph viewer could not show a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphViewCommandError {
    /// The page budget was zero.
    NoPages,
    /// The query API refused the query (not a budget stop, which is
    /// shown as an incomplete view).
    Query(QueryError),
    /// The pages cannot be drawn as a graph.
    View(ViewError),
}

impl fmt::Display for GraphViewCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPages => write!(f, "the graph viewer needs a budget of at least one page"),
            Self::Query(err) => write!(f, "graph query refused: {err}"),
            Self::View(err) => write!(f, "graph view refused: {err}"),
        }
    }
}

impl GraphViewCommandError {
    /// Whether the command failed because the caller supplied a zero page budget.
    #[must_use]
    pub const fn is_no_pages(&self) -> bool {
        matches!(self, Self::NoPages)
    }
}

impl std::error::Error for GraphViewCommandError {}

/// What the command read and the view built from it.
#[derive(Debug, Clone)]
pub struct GraphViewReport {
    /// The view, built from the pages read and nothing else.
    pub view: GraphView,
    /// The authorized pages the view was built from, in order.
    pub pages: Vec<QueryPage>,
}

impl GraphViewReport {
    /// The plain-text rendering the shell draws.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.view.lines()
    }

    /// Whether the view holds every readable row of the query.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        matches!(self.view.completeness, Completeness::Complete)
    }

    /// Whether the view was truncated by the page cap or query step budget.
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        !self.is_complete()
    }

    /// Number of authorized query pages read to construct this view.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether the final read page still advertised a continuation cursor.
    #[must_use]
    pub fn has_more_pages(&self) -> bool {
        self.pages
            .last()
            .is_some_and(|page| page.next_cursor.is_some())
    }
}

/// Read up to `max_pages` pages of `query` and build the view.
///
/// # Errors
///
/// [`GraphViewCommandError::NoPages`] for a zero page budget,
/// [`GraphViewCommandError::Query`] when the query API refuses the
/// query for any reason other than its step budget, and
/// [`GraphViewCommandError::View`] when the query does not name edges.
pub fn run_graph_view(
    query: &Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
    max_pages: usize,
) -> Result<GraphViewReport, GraphViewCommandError> {
    if max_pages < MIN_PAGES {
        return Err(GraphViewCommandError::NoPages);
    }
    let mut pages: Vec<QueryPage> = Vec::new();
    let mut stopped: Option<QueryError> = None;
    let mut request = query.clone();
    while pages.len() < max_pages {
        match run(&request, snapshot, policy, profile) {
            Ok(page) => {
                let next = page.next_cursor.clone();
                pages.push(page);
                match next {
                    Some(cursor) => request.cursor = Some(cursor),
                    None => break,
                }
            }
            Err(err @ QueryError::BudgetExceeded { .. }) => {
                stopped = Some(err);
                break;
            }
            Err(err) => return Err(GraphViewCommandError::Query(err)),
        }
    }
    let view =
        GraphView::build(query, &pages, stopped.as_ref()).map_err(GraphViewCommandError::View)?;
    Ok(GraphViewReport { view, pages })
}

#[cfg(test)]
mod tests {
    use super::{GraphViewCommandError, MIN_PAGES};

    #[test]
    fn min_pages_and_no_pages_error_helper_match_contract() {
        assert_eq!(MIN_PAGES, 1);
        let err = GraphViewCommandError::NoPages;
        assert!(err.is_no_pages());
        assert!(err.to_string().contains("at least one page"));
    }
}
