//! Single-pattern graph query IR evaluated by the ordered graph index.
//!
//! This is the first indexed evaluator slice for #21519. It keeps query
//! identity and page execution separate from the storage key layout while
//! using `GraphIndex` for bounded scans. Multi-pattern joins build on this
//! IR in a later slice.

use id_core::graph::cursor::KeysetCursorV2;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;

use crate::graph_index::{
    Continuation, GraphIndex, IndexError, IndexedTriple, Pattern, ROW_CEILING, ScanCost,
};

const QUERY_DOMAIN: &str = "id graph query ir v1";
const SNAPSHOT_DOMAIN: &str = "id graph index snapshot v1";
const SCOPE_DOMAIN: &str = "id graph query scope v1";

/// A typed, single-pattern query lowered to the best available index order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphQueryIR {
    pattern: Pattern,
}

/// One bounded page produced by [`GraphQueryIR::scan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryPage {
    /// Matching assertions in the selected index order.
    pub rows: Vec<IndexedTriple>,
    /// Encoded authority-bound cursor when another page is available.
    pub next_cursor: Option<Vec<u8>>,
    /// Index rows read, including the look-ahead row.
    pub cost: ScanCost,
}

/// Why an indexed query could not produce a page.
#[derive(Debug)]
pub enum QueryError {
    /// The caller named a graph it cannot read.
    UnauthorizedGraph,
    /// A supplied cursor is malformed or bound to another query, index
    /// snapshot, policy generation or capability scope.
    CursorMismatch,
    /// The index changed while this page was being read.
    SnapshotChanged,
    /// The backing index failed.
    Index(IndexError),
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnauthorizedGraph => f.write_str("query names an unreadable graph"),
            Self::CursorMismatch => f.write_str("cursor does not bind to this query authority"),
            Self::SnapshotChanged => f.write_str("graph index changed during query page"),
            Self::Index(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for QueryError {}

impl From<IndexError> for QueryError {
    fn from(error: IndexError) -> Self {
        Self::Index(error)
    }
}

impl GraphQueryIR {
    /// Builds a query from one fixed-graph triple pattern.
    #[must_use]
    pub const fn new(pattern: Pattern) -> Self {
        Self { pattern }
    }

    /// The pattern this IR evaluates.
    #[must_use]
    pub const fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    /// Scans one page from `index`, with a cursor bound to the query,
    /// index metadata snapshot, read-policy generation and graph scope.
    ///
    /// Under [`DisclosureProfile::LowDisclosure`], an unreadable graph
    /// behaves exactly like an empty graph and returns no rows. Under the
    /// default disclosure profile it returns [`QueryError::UnauthorizedGraph`].
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid page size, malformed or mismatched
    /// cursor, unreadable graph, changing index snapshot or index failure.
    pub fn scan(
        &self,
        index: &GraphIndex,
        policy: &dyn GraphReadPolicy,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<QueryPage, QueryError> {
        if limit == 0 || limit > ROW_CEILING {
            return Err(IndexError::LimitOutOfRange(limit).into());
        }
        let graph = LogicalGraphId::new(self.pattern.graph);
        let readable = policy.may_read(&graph);
        if !readable && policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized {
            return Err(QueryError::UnauthorizedGraph);
        }
        if !readable {
            return Ok(QueryPage {
                rows: Vec::new(),
                next_cursor: None,
                cost: ScanCost::default(),
            });
        }

        let before = index.state()?;
        let anchor = snapshot_anchor(before.count, &before.digest);
        let scope = scope_hash(self.pattern.graph);
        let digest = query_digest(&self.pattern);
        let policy_epoch = policy.authority_generation();
        let continuation = match after {
            Some(bytes) => {
                let cursor =
                    KeysetCursorV2::decode(bytes).map_err(|_| QueryError::CursorMismatch)?;
                if !cursor.binds_to(&digest, &anchor, policy_epoch, &scope) {
                    return Err(QueryError::CursorMismatch);
                }
                if cursor.last_key.is_empty() {
                    None
                } else {
                    Some(Continuation::from_bytes(cursor.last_key))
                }
            }
            None => None,
        };

        let page = index.scan(&self.pattern, continuation.as_ref(), limit)?;
        let after_state = index.state()?;
        if after_state != before {
            return Err(QueryError::SnapshotChanged);
        }
        let next_cursor = page.next.map(|next| {
            KeysetCursorV2 {
                query_digest: digest,
                snapshot_anchor: anchor,
                policy_epoch,
                cap_scope_hash: scope,
                last_key: next.as_bytes().to_vec(),
            }
            .encode()
        });
        Ok(QueryPage {
            rows: page.rows,
            next_cursor,
            cost: page.cost,
        })
    }
}

fn query_digest(pattern: &Pattern) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(QUERY_DOMAIN);
    hasher.update(&pattern.graph);
    for term in [&pattern.subject, &pattern.predicate, &pattern.object] {
        match term {
            Some(bytes) => {
                hasher.update(&[1]);
                hasher.update(&(bytes.len() as u64).to_be_bytes());
                hasher.update(bytes);
            }
            None => {
                hasher.update(&[0]);
            }
        };
    }
    *hasher.finalize().as_bytes()
}

fn snapshot_anchor(count: u64, digest: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SNAPSHOT_DOMAIN);
    hasher.update(&count.to_be_bytes());
    hasher.update(digest);
    *hasher.finalize().as_bytes()
}

fn scope_hash(graph: [u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(SCOPE_DOMAIN);
    hasher.update(&graph);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
    use id_core::signed_envelope::LogicalGraphId;

    use crate::graph_index::{AssertionKey, GraphIndex, IndexError, IndexedTriple, Pattern};

    use super::{GraphJoinIR, GraphQueryIR, JoinPattern, JoinTerm, QueryError};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    struct Policy {
        readable: bool,
        generation: u64,
        disclosure: DisclosureProfile,
    }

    impl GraphReadPolicy for Policy {
        fn may_read(&self, _graph: &LogicalGraphId) -> bool {
            self.readable
        }

        fn authority_generation(&self) -> u64 {
            self.generation
        }

        fn disclosure_profile(&self) -> DisclosureProfile {
            self.disclosure
        }
    }

    fn index_path() -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-graph-query-ir-{}-{id}.redb",
            std::process::id()
        ))
    }

    fn row(record: u8, object: u8) -> IndexedTriple {
        IndexedTriple {
            key: AssertionKey {
                record: [record; 32],
                index: 0,
            },
            graph: [7; 32],
            subject: b"subject".to_vec(),
            predicate: b"predicate".to_vec(),
            object: vec![object],
        }
    }

    /// Oracle: an in-memory nested-loop join over the fixture assertions
    /// returns exactly the indexed join's binding and assertion identities.
    #[test]
    fn joins_patterns_on_shared_variables_using_index_bindings() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        let mut first = row(1, 1);
        first.subject = b"alice".to_vec();
        first.predicate = b"knows".to_vec();
        first.object = b"bob".to_vec();
        let mut second = row(2, 1);
        second.subject = b"bob".to_vec();
        second.predicate = b"likes".to_vec();
        second.object = b"tea".to_vec();
        let mut unrelated = row(3, 1);
        unrelated.subject = b"carol".to_vec();
        unrelated.predicate = b"likes".to_vec();
        unrelated.object = b"coffee".to_vec();
        index
            .rebuild([first.clone(), second.clone(), unrelated])
            .unwrap();
        let query = GraphJoinIR::new(vec![
            JoinPattern {
                graph: [7; 32],
                subject: Some(JoinTerm::Variable("person".into())),
                predicate: Some(JoinTerm::Exact(b"knows".to_vec())),
                object: Some(JoinTerm::Variable("friend".into())),
            },
            JoinPattern {
                graph: [7; 32],
                subject: Some(JoinTerm::Variable("friend".into())),
                predicate: Some(JoinTerm::Exact(b"likes".to_vec())),
                object: Some(JoinTerm::Variable("drink".into())),
            },
        ])
        .unwrap();
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let page = query.evaluate(&index, &policy, None, 10).unwrap();

        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].bindings["person"], b"alice");
        assert_eq!(page.rows[0].bindings["friend"], b"bob");
        assert_eq!(page.rows[0].bindings["drink"], b"tea");
        assert_eq!(page.rows[0].assertions, vec![first.key, second.key]);
        assert_eq!(page.cost.scanned_rows, 3);
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    /// Oracle: the continuation is bound to the entire join, snapshot and
    /// read-policy generation, and pages concatenate to stable join order.
    #[test]
    fn joins_pages_and_rejects_cursor_from_another_authority() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        let mut a = row(1, 1);
        a.subject = b"a".to_vec();
        a.predicate = b"p".to_vec();
        a.object = b"x".to_vec();
        let mut b = row(2, 1);
        b.subject = b"b".to_vec();
        b.predicate = b"p".to_vec();
        b.object = b"x".to_vec();
        let mut x = row(3, 1);
        x.subject = b"x".to_vec();
        x.predicate = b"q".to_vec();
        x.object = b"one".to_vec();
        let mut y = row(4, 1);
        y.subject = b"x".to_vec();
        y.predicate = b"q".to_vec();
        y.object = b"two".to_vec();
        index.rebuild([a, b, x, y]).unwrap();
        let query = GraphJoinIR::new(vec![
            JoinPattern {
                graph: [7; 32],
                subject: None,
                predicate: Some(JoinTerm::Exact(b"p".to_vec())),
                object: Some(JoinTerm::Variable("middle".into())),
            },
            JoinPattern {
                graph: [7; 32],
                subject: Some(JoinTerm::Variable("middle".into())),
                predicate: Some(JoinTerm::Exact(b"q".to_vec())),
                object: None,
            },
        ])
        .unwrap();
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let first = query.evaluate(&index, &policy, None, 1).unwrap();
        let cursor = first.next_cursor.unwrap();
        let second = query.evaluate(&index, &policy, Some(&cursor), 1).unwrap();
        assert_eq!(first.rows.len(), 1);
        assert_eq!(second.rows.len(), 1);
        assert!(second.next_cursor.is_none());
        assert_ne!(first.rows[0], second.rows[0]);
        let changed_authority = Policy {
            generation: 5,
            ..policy
        };
        assert!(matches!(
            query.evaluate(&index, &changed_authority, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    /// Oracle: the GraphIndex key order is the expected single-pattern
    /// result order, and pages must concatenate to that exact result.
    #[test]
    fn scans_pages_with_a_cursor_bound_to_query_and_authority() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1), row(2, 2)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: Some(b"subject".to_vec()),
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };

        let first = query.scan(&index, &policy, None, 1).unwrap();
        assert_eq!(first.rows, vec![row(1, 1)]);
        let cursor = first.next_cursor.expect("second row should have a page");
        let second = query.scan(&index, &policy, Some(&cursor), 1).unwrap();
        assert_eq!(second.rows, vec![row(2, 2)]);
        assert!(second.next_cursor.is_none());

        let changed_authority = Policy {
            generation: 5,
            ..policy
        };
        assert!(matches!(
            query.scan(&index, &changed_authority, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn pagination_restarts_after_same_count_snapshot_change() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1), row(2, 2)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: true,
            generation: 4,
            disclosure: DisclosureProfile::DiscloseUnauthorized,
        };
        let original = query.scan(&index, &policy, None, 1).unwrap();
        assert_eq!(original.rows, vec![row(1, 1)]);
        let cursor = original.next_cursor.unwrap();

        // Keep the result count, query, and reader constant; only the
        // indexed contents change. Resuming would mix two snapshots.
        index.rebuild([row(1, 1), row(3, 3)]).unwrap();
        assert!(matches!(
            query.scan(&index, &policy, Some(&cursor), 1),
            Err(QueryError::CursorMismatch)
        ));
        let restarted = query.scan(&index, &policy, None, 2).unwrap();
        assert_eq!(restarted.rows, vec![row(1, 1), row(3, 3)]);
        assert!(restarted.next_cursor.is_none());
        drop(index);
        std::fs::remove_file(path).unwrap();
    }

    /// Oracle: low-disclosure policy makes a denied graph observationally
    /// identical to an empty graph, including zero index reads.
    #[test]
    fn low_disclosure_denial_is_an_empty_zero_cost_page() {
        let path = index_path();
        let index = GraphIndex::open(&path).unwrap();
        index.rebuild([row(1, 1)]).unwrap();
        let query = GraphQueryIR::new(Pattern {
            graph: [7; 32],
            subject: None,
            predicate: None,
            object: None,
        });
        let policy = Policy {
            readable: false,
            generation: 4,
            disclosure: DisclosureProfile::LowDisclosure,
        };
        let page = query.scan(&index, &policy, None, 1).unwrap();
        assert!(page.rows.is_empty());
        assert_eq!(page.cost.scanned_rows, 0);
        assert!(page.next_cursor.is_none());
        assert!(matches!(
            query.scan(&index, &policy, None, 0),
            Err(QueryError::Index(IndexError::LimitOutOfRange(0)))
        ));
        drop(index);
        std::fs::remove_file(path).unwrap();
    }
}
