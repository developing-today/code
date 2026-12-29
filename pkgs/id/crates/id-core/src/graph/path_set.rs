//! Path-set graph reads across hosts (IDEA-0498, refs #23395).
//!
//! This borrows the request shape from Falcor, not the library. A client
//! asks for a set of paths. Each host resolves every path against its own
//! store. Failure is per path, and staleness is answered by journal
//! sequence. That is the shape for what a disconnected or federated node
//! can say about a graph:
//!
//! - **Paths.** A [`GraphPath`] starts at a term and follows predicates
//!   one hop at a time, each hop fanning out to every object of
//!   `(subject, predicate)`. [`PathSetRequest::new`] bounds the number of
//!   paths, hops per path and values per hop.
//! - **Batched and deduplicated.** [`resolve`] looks each distinct
//!   `(subject, predicate)` pair up once per request, however many paths
//!   or fan-out branches reach it. [`PathSetResponse::lookups`] reports how
//!   many lookups the request cost.
//! - **Per-path failure.** A path whose lookup fails, or whose fan-out
//!   exceeds the bound, gets its own [`PathOutcome::Failed`]. The other
//!   paths still answer.
//! - **Journal-sequence staleness.** Every response carries the journal
//!   sequence it was read at. [`merge`] combines answers from several
//!   hosts by taking, for each path, the success read at the highest
//!   sequence. [`PathSetResponse::is_stale`] tells a client whether a
//!   cached answer is behind a sequence it has since seen.

use std::collections::HashMap;

use super::term::Term;

/// Most paths in one request.
pub const MAX_PATHS: usize = 256;
/// Most hops in one path.
pub const MAX_HOPS: usize = 16;
/// Most values one hop may fan out to.
pub const MAX_FAN_OUT: usize = 1024;

/// One path: a start term and the predicates to follow from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GraphPath {
    /// Where the path starts.
    pub start: Term,
    /// The predicates to follow, in order.
    pub hops: Vec<Term>,
}

/// Why a request was refused before any lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSetError {
    /// No paths.
    Empty,
    /// More than [`MAX_PATHS`] paths.
    TooManyPaths,
    /// A path with no hops, or more than [`MAX_HOPS`].
    BadHops,
}

/// A bounded set of paths to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSetRequest {
    paths: Vec<GraphPath>,
}

impl PathSetRequest {
    /// A request for `paths`.
    ///
    /// # Errors
    ///
    /// [`PathSetError`] when the set is empty, too large, or a path's hop
    /// count is out of bounds.
    pub fn new(paths: Vec<GraphPath>) -> Result<Self, PathSetError> {
        if paths.is_empty() {
            return Err(PathSetError::Empty);
        }
        if paths.len() > MAX_PATHS {
            return Err(PathSetError::TooManyPaths);
        }
        if paths
            .iter()
            .any(|path| path.hops.is_empty() || path.hops.len() > MAX_HOPS)
        {
            return Err(PathSetError::BadHops);
        }
        Ok(Self { paths })
    }

    /// The paths, in request order.
    #[must_use]
    pub fn paths(&self) -> &[GraphPath] {
        &self.paths
    }
}

/// Why one path did not resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathFailure {
    /// The store could not answer a lookup on this path.
    Lookup(String),
    /// A hop fanned out past [`MAX_FAN_OUT`] values.
    FanOut,
}

/// What one path resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathOutcome {
    /// The terms at the end of the path, in the order found, without
    /// duplicates. Empty when the path leads nowhere.
    Values(Vec<Term>),
    /// The path failed; other paths are unaffected.
    Failed(PathFailure),
}

/// A host's store, as path resolution sees it.
pub trait PathSource {
    /// Every object of `(subject, predicate)`.
    ///
    /// # Errors
    ///
    /// A description of why the store could not answer.
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String>;

    /// The journal sequence the store reflects.
    fn journal_seq(&self) -> u64;
}

/// One host's answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSetResponse {
    /// The journal sequence the answer was read at. When `consistent` is
    /// false this is a lower bound: the reads began at it and the journal
    /// moved while they ran.
    pub as_of_seq: u64,
    /// One outcome per requested path, in request order.
    pub outcomes: Vec<PathOutcome>,
    /// Lookups the request cost, across every attempt.
    pub lookups: usize,
    /// Whether every lookup saw one journal state, the one `as_of_seq`
    /// names (#31663). A source must advance its journal sequence whenever
    /// a write could change what `objects` returns; [`resolve`] reads the
    /// sequence before and after, and retries once when it moved.
    pub consistent: bool,
}

impl PathSetResponse {
    /// Whether this answer is behind `known_seq`, a sequence the client has
    /// since seen from any host.
    #[must_use]
    pub const fn is_stale(&self, known_seq: u64) -> bool {
        self.as_of_seq < known_seq
    }
}

type Lookup = Result<Vec<Term>, String>;

/// How many times [`resolve`] reads a request before it reports the
/// answer as inconsistent.
pub const MAX_ATTEMPTS: usize = 2;

/// Resolves every path in `request` against `source`.
///
/// The journal sequence is read before and after the lookups. When it
/// did not move, every lookup saw that one state and the response is
/// `consistent`. When it moved, the request is read again from scratch,
/// up to [`MAX_ATTEMPTS`] times; if it moved on the last attempt too, the
/// last answer is returned with `consistent: false` and the sequence it
/// started at, so a client never takes a mixed answer for a current one.
#[must_use]
pub fn resolve(request: &PathSetRequest, source: &impl PathSource) -> PathSetResponse {
    let mut lookups = 0;
    let mut attempt = 0;
    loop {
        attempt += 1;
        let before = source.journal_seq();
        let mut cache: HashMap<(Term, Term), Lookup> = HashMap::new();
        let outcomes = request
            .paths
            .iter()
            .map(|path| resolve_path(path, source, &mut cache))
            .collect();
        lookups += cache.len();
        let consistent = source.journal_seq() == before;
        if consistent || attempt >= MAX_ATTEMPTS {
            return PathSetResponse {
                as_of_seq: before,
                outcomes,
                lookups,
                consistent,
            };
        }
    }
}

fn resolve_path(
    path: &GraphPath,
    source: &impl PathSource,
    cache: &mut HashMap<(Term, Term), Lookup>,
) -> PathOutcome {
    let mut frontier = vec![path.start.clone()];
    for predicate in &path.hops {
        let mut next: Vec<Term> = Vec::new();
        for subject in &frontier {
            let key = (subject.clone(), predicate.clone());
            let found = cache
                .entry(key)
                .or_insert_with(|| source.objects(subject, predicate));
            match found {
                Ok(objects) => {
                    for object in &*objects {
                        if !next.contains(object) {
                            if next.len() == MAX_FAN_OUT {
                                return PathOutcome::Failed(PathFailure::FanOut);
                            }
                            next.push(object.clone());
                        }
                    }
                }
                Err(why) => return PathOutcome::Failed(PathFailure::Lookup(why.clone())),
            }
        }
        frontier = next;
        if frontier.is_empty() {
            break;
        }
    }
    PathOutcome::Values(frontier)
}

/// Combines several hosts' answers to one request.
///
/// For each path it takes a success over a failure, a consistent answer
/// over an inconsistent one, and then the one read at the highest journal
/// sequence. The merged answer's sequence is the highest any host read
/// at, and it is consistent only when every outcome it took came from a
/// consistent answer. Returns `None` for no responses or responses of
/// different shapes.
#[must_use]
pub fn merge(responses: &[PathSetResponse]) -> Option<PathSetResponse> {
    let first = responses.first()?;
    let width = first.outcomes.len();
    if responses
        .iter()
        .any(|response| response.outcomes.len() != width)
    {
        return None;
    }
    let as_of_seq = responses.iter().map(|response| response.as_of_seq).max()?;
    let picks = (0..width)
        .map(|index| {
            let pick = |successes: bool| {
                responses
                    .iter()
                    .filter(|response| {
                        matches!(response.outcomes[index], PathOutcome::Values(_)) == successes
                    })
                    .max_by_key(|response| (response.consistent, response.as_of_seq))
                    .map(|response| (response.outcomes[index].clone(), response.consistent))
            };
            pick(true).or_else(|| pick(false))
        })
        .collect::<Option<Vec<_>>>()?;
    let consistent = picks.iter().all(|(_, consistent)| *consistent);
    Some(PathSetResponse {
        as_of_seq,
        outcomes: picks.into_iter().map(|(outcome, _)| outcome).collect(),
        lookups: responses.iter().map(|response| response.lookups).sum(),
        consistent,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn t(text: &str) -> Term {
        Term::Typed {
            type_tag: 1,
            bytes: text.as_bytes().to_vec(),
        }
    }

    struct Store {
        triples: Vec<(Term, Term, Term)>,
        broken: Option<Term>,
        seq: u64,
        calls: Cell<usize>,
    }

    impl Store {
        fn new(seq: u64, triples: &[(&str, &str, &str)]) -> Self {
            Self {
                triples: triples.iter().map(|(s, p, o)| (t(s), t(p), t(o))).collect(),
                broken: None,
                seq,
                calls: Cell::new(0),
            }
        }
    }

    impl PathSource for Store {
        fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
            self.calls.set(self.calls.get() + 1);
            if self.broken.as_ref() == Some(subject) {
                return Err("store offline".to_owned());
            }
            Ok(self
                .triples
                .iter()
                .filter(|(s, p, _)| s == subject && p == predicate)
                .map(|(_, _, o)| o.clone())
                .collect())
        }

        fn journal_seq(&self) -> u64 {
            self.seq
        }
    }

    fn path(start: &str, hops: &[&str]) -> GraphPath {
        GraphPath {
            start: t(start),
            hops: hops.iter().map(|hop| t(hop)).collect(),
        }
    }

    fn world(seq: u64) -> Store {
        Store::new(
            seq,
            &[
                ("alice", "follows", "bob"),
                ("alice", "follows", "carol"),
                ("bob", "name", "Bob"),
                ("carol", "name", "Carol"),
                ("bob", "follows", "carol"),
            ],
        )
    }

    #[test]
    fn paths_fan_out_and_dedupe_lookups() {
        let store = world(7);
        let request = PathSetRequest::new(vec![
            path("alice", &["follows", "name"]),
            path("alice", &["follows", "follows", "name"]),
            path("alice", &["follows"]),
        ])
        .unwrap();
        let response = resolve(&request, &store);
        assert_eq!(response.as_of_seq, 7);
        assert_eq!(
            response.outcomes[0],
            PathOutcome::Values(vec![t("Bob"), t("Carol")])
        );
        assert_eq!(response.outcomes[1], PathOutcome::Values(vec![t("Carol")]));
        assert_eq!(
            response.outcomes[2],
            PathOutcome::Values(vec![t("bob"), t("carol")])
        );
        // (alice,follows), (bob,name), (carol,name), (bob,follows),
        // (carol,follows): each looked up once across all three paths.
        assert_eq!(response.lookups, 5);
        assert_eq!(store.calls.get(), 5);
    }

    #[test]
    fn failure_is_per_path() {
        let mut store = world(3);
        store.broken = Some(t("carol"));
        let request = PathSetRequest::new(vec![
            path("bob", &["name"]),
            path("alice", &["follows", "name"]),
            path("nobody", &["name"]),
        ])
        .unwrap();
        let response = resolve(&request, &store);
        assert_eq!(response.outcomes[0], PathOutcome::Values(vec![t("Bob")]));
        assert_eq!(
            response.outcomes[1],
            PathOutcome::Failed(PathFailure::Lookup("store offline".to_owned()))
        );
        assert_eq!(response.outcomes[2], PathOutcome::Values(vec![]));
    }

    #[test]
    fn fan_out_is_bounded() {
        let triples: Vec<(String, String, String)> = (0..=MAX_FAN_OUT)
            .map(|n| ("hub".to_owned(), "links".to_owned(), format!("leaf-{n}")))
            .collect();
        let refs: Vec<(&str, &str, &str)> = triples
            .iter()
            .map(|(s, p, o)| (s.as_str(), p.as_str(), o.as_str()))
            .collect();
        let store = Store::new(1, &refs);
        let request = PathSetRequest::new(vec![path("hub", &["links"])]).unwrap();
        assert_eq!(
            resolve(&request, &store).outcomes[0],
            PathOutcome::Failed(PathFailure::FanOut)
        );
    }

    #[test]
    fn requests_are_bounded() {
        assert_eq!(PathSetRequest::new(vec![]), Err(PathSetError::Empty));
        assert_eq!(
            PathSetRequest::new(vec![path("a", &[])]),
            Err(PathSetError::BadHops)
        );
        let long: Vec<&str> = vec!["p"; MAX_HOPS + 1];
        assert_eq!(
            PathSetRequest::new(vec![path("a", &long)]),
            Err(PathSetError::BadHops)
        );
        let many = vec![path("a", &["p"]); MAX_PATHS + 1];
        assert_eq!(PathSetRequest::new(many), Err(PathSetError::TooManyPaths));
    }

    #[test]
    fn merge_prefers_the_freshest_success() {
        let request = PathSetRequest::new(vec![
            path("bob", &["name"]),
            path("alice", &["follows", "name"]),
        ])
        .unwrap();
        let old = resolve(&request, &Store::new(2, &[("bob", "name", "Robert")]));
        let mut fresh_store = world(9);
        fresh_store.broken = Some(t("alice"));
        let fresh = resolve(&request, &fresh_store);
        let merged = merge(&[old.clone(), fresh]).unwrap();
        assert_eq!(merged.as_of_seq, 9);
        assert_eq!(merged.outcomes[0], PathOutcome::Values(vec![t("Bob")]));
        // Only the old host answered the second path.
        assert_eq!(merged.outcomes[1], PathOutcome::Values(vec![]));
        assert!(old.is_stale(merged.as_of_seq));
        assert!(!merged.is_stale(9));
        assert!(merged.consistent);
        assert_eq!(merge(&[]), None);
    }

    /// A store whose journal advances after its `writes_after`-th lookup,
    /// and on every lookup after that when `keeps_writing`, with the write
    /// changing what `alice follows`.
    struct Moving {
        calls: Cell<usize>,
        seq: Cell<u64>,
        writes_after: usize,
        keeps_writing: bool,
    }

    impl PathSource for Moving {
        fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
            let call = self.calls.get() + 1;
            self.calls.set(call);
            let answer = if subject == &t("alice") && predicate == &t("follows") {
                vec![t(&format!("friend-at-{}", self.seq.get()))]
            } else {
                vec![]
            };
            if call == self.writes_after || (self.keeps_writing && call > self.writes_after) {
                self.seq.set(self.seq.get() + 1);
            }
            Ok(answer)
        }

        fn journal_seq(&self) -> u64 {
            self.seq.get()
        }
    }

    fn two_hop() -> PathSetRequest {
        PathSetRequest::new(vec![path("alice", &["follows", "name"])]).unwrap()
    }

    #[test]
    fn a_write_during_the_read_is_retried_onto_one_state() {
        let store = Moving {
            calls: Cell::new(0),
            seq: Cell::new(5),
            writes_after: 1,
            keeps_writing: false,
        };
        let response = resolve(&two_hop(), &store);
        assert!(response.consistent);
        assert_eq!(
            response.as_of_seq, 6,
            "the retry reads the state after the write"
        );
        assert_eq!(response.lookups, 4, "both attempts are counted");
        assert_eq!(store.calls.get(), 4);
    }

    #[test]
    fn a_journal_that_keeps_moving_is_reported_not_passed_off_as_current() {
        let store = Moving {
            calls: Cell::new(0),
            seq: Cell::new(5),
            writes_after: 1,
            keeps_writing: true,
        };
        let response = resolve(&two_hop(), &store);
        assert!(!response.consistent);
        assert!(
            response.as_of_seq < store.journal_seq(),
            "the sequence is the lower bound the last attempt started at"
        );
        assert_eq!(store.calls.get(), 2 * MAX_ATTEMPTS);
        // A consistent answer from another host wins the merge, even read
        // at a lower sequence.
        let steady = resolve(&two_hop(), &world(3));
        let merged = merge(&[response.clone(), steady.clone()]).unwrap();
        assert_eq!(merged.outcomes, steady.outcomes);
        assert!(merged.consistent);
        // Alone, the inconsistent answer keeps its mark through a merge.
        assert!(!merge(&[response]).unwrap().consistent);
    }
}
