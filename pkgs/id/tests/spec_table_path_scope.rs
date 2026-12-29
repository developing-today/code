//! Spec-derived test table: Capability-Scoped Path-Set Source (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/path_scope.rs` (#22904).
//!
//! - `HiddenHops::default()` is `HiddenHops::Invisible` (fail-closed).
//! - `ScopedSource::objects` drops every object whose `LogicalGraphId` is
//!   denied by `GraphReadPolicy`, preserving visible order and propagating
//!   underlying store errors.
//! - Under `HiddenHops::Invisible`, `stubs()` is always empty and two stores
//!   differing only in denied graphs yield identical visible outputs
//!   (paired-world non-interference).
//! - Under `HiddenHops::OpaqueStubs`, lookups that withhold one or more objects
//!   append an `OpaqueStub { subject, predicate, withheld }` in lookup order;
//!   lookups with zero withheld objects record no stub.
//! - `ScopedSource::journal_seq` forwards the inner source's sequence verbatim.
//!
//! Coverage statement: covers `HiddenHops`, `OpaqueStub`, `GraphPathSource`,
//! and `ScopedSource::{new, stubs, objects, journal_seq}`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::path_scope::{GraphPathSource, HiddenHops, OpaqueStub, ScopedSource};
use id_core::graph::path_set::PathSource;
use id_core::graph::query::GraphReadPolicy;
use id_core::graph::term::Term;
use id_core::signed_envelope::LogicalGraphId;

const PUBLIC_G: [u8; 32] = [0x01; 32];
const SECRET_G: [u8; 32] = [0x02; 32];

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

struct AllowSet(BTreeSet<[u8; 32]>);

impl GraphReadPolicy for AllowSet {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.0.contains(graph.as_bytes())
    }
}

struct MemSource {
    triples: Vec<(Term, Term, Term, [u8; 32])>,
    seq: u64,
    fail_on_predicate: Option<Term>,
}

impl GraphPathSource for MemSource {
    fn objects_in(
        &self,
        subject: &Term,
        predicate: &Term,
    ) -> Result<Vec<(Term, LogicalGraphId)>, String> {
        if self.fail_on_predicate.as_ref() == Some(predicate) {
            return Err("store unavailable".to_owned());
        }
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

#[test]
fn default_hidden_hops_is_invisible_and_preserves_non_interference() {
    assert_eq!(HiddenHops::default(), HiddenHops::Invisible);

    let policy = AllowSet(BTreeSet::from([PUBLIC_G]));
    let world_a = MemSource {
        triples: vec![(term("alice"), term("follows"), term("bob"), PUBLIC_G)],
        seq: 42,
        fail_on_predicate: None,
    };
    let world_b = MemSource {
        triples: vec![
            (term("alice"), term("follows"), term("bob"), PUBLIC_G),
            (term("alice"), term("follows"), term("eve"), SECRET_G),
            (term("alice"), term("follows"), term("mallory"), SECRET_G),
        ],
        seq: 42,
        fail_on_predicate: None,
    };

    let scoped_a = ScopedSource::new(&world_a, &policy, HiddenHops::Invisible);
    let scoped_b = ScopedSource::new(&world_b, &policy, HiddenHops::Invisible);

    let out_a = scoped_a.objects(&term("alice"), &term("follows")).unwrap();
    let out_b = scoped_b.objects(&term("alice"), &term("follows")).unwrap();

    assert_eq!(out_a, vec![term("bob")]);
    assert_eq!(out_a, out_b);
    assert!(scoped_a.stubs().is_empty());
    assert!(scoped_b.stubs().is_empty());
    assert_eq!(scoped_a.journal_seq(), 42);
    assert_eq!(scoped_b.journal_seq(), 42);
}

#[test]
fn opaque_stubs_records_only_lookups_with_withheld_objects_and_propagates_errors() {
    let policy = AllowSet(BTreeSet::from([PUBLIC_G]));
    let store = MemSource {
        triples: vec![
            (term("alice"), term("name"), term("Alice"), PUBLIC_G),
            (term("alice"), term("follows"), term("bob"), PUBLIC_G),
            (term("alice"), term("follows"), term("eve"), SECRET_G),
            (term("alice"), term("follows"), term("mallory"), SECRET_G),
        ],
        seq: 77,
        fail_on_predicate: Some(term("broken")),
    };

    let scoped = ScopedSource::new(&store, &policy, HiddenHops::OpaqueStubs);

    // Lookup with zero withheld objects records no stub.
    assert_eq!(
        scoped.objects(&term("alice"), &term("name")).unwrap(),
        vec![term("Alice")]
    );
    assert!(scoped.stubs().is_empty());

    // Lookup with two withheld objects records one OpaqueStub with withheld = 2.
    assert_eq!(
        scoped.objects(&term("alice"), &term("follows")).unwrap(),
        vec![term("bob")]
    );
    assert_eq!(
        scoped.stubs(),
        vec![OpaqueStub {
            subject: term("alice"),
            predicate: term("follows"),
            withheld: 2,
        }]
    );

    // Underlying store error propagates without adding a stub.
    assert_eq!(
        scoped.objects(&term("alice"), &term("broken")),
        Err("store unavailable".to_owned())
    );
    assert_eq!(scoped.stubs().len(), 1);
    assert_eq!(scoped.journal_seq(), 77);
}
