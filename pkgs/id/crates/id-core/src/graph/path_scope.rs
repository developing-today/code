//! Capability-scoped path-set reads (IDEA-0571 path-set part, refs #22904).
//!
//! [`resolve`](super::path_set::resolve) reads whatever its source returns. A path-set read under
//! a capability has to see only the graphs the capability lets it read, and the answer must not
//! reveal what it could not see. This module holds that line for the Falcor-shape read:
//!
//! - **Filtered at the leaf.** [`ScopedSource`] wraps a [`GraphPathSource`], whose lookups carry
//!   each object's logical graph, and drops every object in a graph the
//!   [`GraphReadPolicy`] denies before path resolution sees it. Deduplication, fan-out and the
//!   next hop all run over visible objects only.
//! - **Hidden hops are invisible by default.** A hidden object is never a value and never the
//!   subject of a next hop, so nothing is looked up through it. The fan-out bound counts visible
//!   objects only, so a [`PathFailure::FanOut`](super::path_set::PathFailure::FanOut) cannot be
//!   set off by objects the caller cannot see. The lookup count only covers visible subjects.
//!   Under [`HiddenHops::Invisible`] the whole response is the same for two stores that differ
//!   only in denied graphs (paired-world non-interference, NI-1).
//! - **Opaque stubs only by choice.** [`HiddenHops::OpaqueStubs`] keeps the same answer and also
//!   counts, per lookup, how many objects were withheld, without naming them or their graphs.
//!   That count reveals that something exists, so a caller opts in only where the grantor
//!   allows existence to show.

use std::cell::RefCell;

use super::path_set::PathSource;
use super::query::GraphReadPolicy;
use super::term::Term;
use crate::signed_envelope::LogicalGraphId;

/// A host's store, where each lookup also names each object's logical graph.
pub trait GraphPathSource {
    /// Every object of `(subject, predicate)`, with the graph its triple is in.
    ///
    /// # Errors
    ///
    /// A description of why the store could not answer.
    fn objects_in(
        &self,
        subject: &Term,
        predicate: &Term,
    ) -> Result<Vec<(Term, LogicalGraphId)>, String>;

    /// The journal sequence the store reflects.
    fn journal_seq(&self) -> u64;
}

/// What a scoped read does with objects in denied graphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HiddenHops {
    /// Drop them and record nothing (the fail-closed default).
    #[default]
    Invisible,
    /// Drop them, and count per lookup how many were withheld.
    OpaqueStubs,
}

/// Objects withheld from one lookup, under [`HiddenHops::OpaqueStubs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueStub {
    /// The subject looked up.
    pub subject: Term,
    /// The predicate looked up.
    pub predicate: Term,
    /// How many objects were withheld.
    pub withheld: usize,
}

/// A [`PathSource`] that shows only the objects `policy` lets the caller read.
#[derive(Debug)]
pub struct ScopedSource<'a, S, P> {
    inner: &'a S,
    policy: &'a P,
    hidden: HiddenHops,
    stubs: RefCell<Vec<OpaqueStub>>,
}

impl<'a, S: GraphPathSource, P: GraphReadPolicy> ScopedSource<'a, S, P> {
    /// Wraps `inner` so that reads see only what `policy` allows.
    pub const fn new(inner: &'a S, policy: &'a P, hidden: HiddenHops) -> Self {
        Self {
            inner,
            policy,
            hidden,
            stubs: RefCell::new(Vec::new()),
        }
    }

    /// The opaque stubs recorded so far, in lookup order. Always empty under
    /// [`HiddenHops::Invisible`].
    pub fn stubs(&self) -> Vec<OpaqueStub> {
        self.stubs.borrow().clone()
    }
}

impl<S: GraphPathSource, P: GraphReadPolicy> PathSource for ScopedSource<'_, S, P> {
    fn objects(&self, subject: &Term, predicate: &Term) -> Result<Vec<Term>, String> {
        let found = self.inner.objects_in(subject, predicate)?;
        let total = found.len();
        let visible: Vec<Term> = found
            .into_iter()
            .filter(|(_, graph)| self.policy.may_read(graph))
            .map(|(object, _)| object)
            .collect();
        let withheld = total - visible.len();
        if self.hidden == HiddenHops::OpaqueStubs && withheld > 0 {
            self.stubs.borrow_mut().push(OpaqueStub {
                subject: subject.clone(),
                predicate: predicate.clone(),
                withheld,
            });
        }
        Ok(visible)
    }

    fn journal_seq(&self) -> u64 {
        self.inner.journal_seq()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::path_set::{
        GraphPath, MAX_FAN_OUT, PathFailure, PathOutcome, PathSetRequest, resolve,
    };
    use super::*;

    const OPEN: [u8; 32] = [1; 32];
    const SECRET: [u8; 32] = [2; 32];

    fn t(text: &str) -> Term {
        Term::Typed {
            type_tag: 1,
            bytes: text.as_bytes().to_vec(),
        }
    }

    struct Policy(BTreeSet<[u8; 32]>);

    impl GraphReadPolicy for Policy {
        fn may_read(&self, graph: &LogicalGraphId) -> bool {
            self.0.contains(graph.as_bytes())
        }
    }

    fn open_only() -> Policy {
        Policy(BTreeSet::from([OPEN]))
    }

    #[derive(Clone)]
    struct Store {
        triples: Vec<(Term, Term, Term, [u8; 32])>,
        seq: u64,
    }

    impl Store {
        fn new(triples: &[(&str, &str, &str, [u8; 32])]) -> Self {
            Self {
                triples: triples
                    .iter()
                    .map(|(s, p, o, g)| (t(s), t(p), t(o), *g))
                    .collect(),
                seq: 9,
            }
        }

        fn with(&self, extra: &[(&str, &str, &str, [u8; 32])]) -> Self {
            let mut more = self.clone();
            more.triples
                .extend(extra.iter().map(|(s, p, o, g)| (t(s), t(p), t(o), *g)));
            more
        }
    }

    impl GraphPathSource for Store {
        fn objects_in(
            &self,
            subject: &Term,
            predicate: &Term,
        ) -> Result<Vec<(Term, LogicalGraphId)>, String> {
            Ok(self
                .triples
                .iter()
                .filter(|(s, p, _, _)| s == subject && p == predicate)
                .map(|(_, _, o, g)| (o.clone(), LogicalGraphId::new(*g)))
                .collect())
        }

        fn journal_seq(&self) -> u64 {
            self.seq
        }
    }

    fn public_world() -> Store {
        Store::new(&[
            ("alice", "follows", "bob", OPEN),
            ("bob", "follows", "carol", OPEN),
            ("carol", "name", "Carol", OPEN),
        ])
    }

    fn request() -> PathSetRequest {
        PathSetRequest::new(vec![
            GraphPath {
                start: t("alice"),
                hops: vec![t("follows"), t("follows"), t("name")],
            },
            GraphPath {
                start: t("alice"),
                hops: vec![t("follows")],
            },
        ])
        .unwrap()
    }

    fn scoped(
        store: &Store,
        hidden: HiddenHops,
    ) -> (super::super::path_set::PathSetResponse, Vec<OpaqueStub>) {
        let policy = open_only();
        let source = ScopedSource::new(store, &policy, hidden);
        let response = resolve(&request(), &source);
        (response, source.stubs())
    }

    #[test]
    fn worlds_that_differ_only_in_denied_graphs_answer_alike() {
        let public = public_world();
        let private = public.with(&[
            ("alice", "follows", "mallory", SECRET),
            ("mallory", "follows", "carol", SECRET),
            ("mallory", "follows", "dave", SECRET),
            ("dave", "name", "Dave", OPEN),
            ("bob", "follows", "erin", SECRET),
        ]);
        let (a, stubs_a) = scoped(&public, HiddenHops::Invisible);
        let (b, stubs_b) = scoped(&private, HiddenHops::Invisible);
        assert_eq!(
            a, b,
            "the response, lookups included, must not depend on denied graphs"
        );
        assert!(stubs_a.is_empty() && stubs_b.is_empty());
        assert_eq!(
            b.outcomes[0],
            PathOutcome::Values(vec![t("Carol")]),
            "a value reachable only through a hidden hop does not appear"
        );
    }

    #[test]
    fn hidden_objects_do_not_trip_the_fan_out_bound() {
        let public = public_world();
        let crowd: Vec<(String, [u8; 32])> = (0..=MAX_FAN_OUT)
            .map(|i| (format!("hidden-{i}"), SECRET))
            .collect();
        let extra: Vec<(&str, &str, &str, [u8; 32])> = crowd
            .iter()
            .map(|(name, g)| ("alice", "follows", name.as_str(), *g))
            .collect();
        let private = public.with(&extra);
        let (a, _) = scoped(&public, HiddenHops::Invisible);
        let (b, _) = scoped(&private, HiddenHops::Invisible);
        assert_eq!(a, b);
        assert!(
            !b.outcomes
                .contains(&PathOutcome::Failed(PathFailure::FanOut))
        );

        let open = Policy(BTreeSet::from([OPEN, SECRET]));
        let unscoped = resolve(
            &request(),
            &ScopedSource::new(&private, &open, HiddenHops::Invisible),
        );
        assert_eq!(
            unscoped.outcomes[1],
            PathOutcome::Failed(PathFailure::FanOut),
            "a reader of both graphs does hit the bound"
        );
    }

    #[test]
    fn opaque_stubs_count_withheld_objects_without_naming_them() {
        let private = public_world().with(&[
            ("alice", "follows", "mallory", SECRET),
            ("alice", "follows", "trent", SECRET),
        ]);
        let (invisible, _) = scoped(&private, HiddenHops::Invisible);
        let (stubbed, stubs) = scoped(&private, HiddenHops::OpaqueStubs);
        assert_eq!(invisible, stubbed, "stubs change no value");
        assert_eq!(
            stubs,
            vec![OpaqueStub {
                subject: t("alice"),
                predicate: t("follows"),
                withheld: 2,
            }],
            "one lookup, two withheld objects, and no names or graphs"
        );
    }

    #[test]
    fn a_reader_of_every_graph_sees_what_an_unscoped_read_sees() {
        let private = public_world().with(&[("alice", "follows", "mallory", SECRET)]);
        let all = Policy(BTreeSet::from([OPEN, SECRET]));
        let scoped = resolve(
            &request(),
            &ScopedSource::new(&private, &all, HiddenHops::Invisible),
        );
        assert_eq!(
            scoped.outcomes[1],
            PathOutcome::Values(vec![t("bob"), t("mallory")])
        );
    }
}
