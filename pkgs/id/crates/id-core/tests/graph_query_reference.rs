//! Bounded triple-pattern queries and cursors (slice A-GRAPH-9126-01,
//! issue #10221; design part A §5.1, statements S5.8, S5.10, S5.11).
//!
//! Oracle: **reference**. An independent pure matcher in this file
//! enumerates every tuple of readable assertions, checks the patterns
//! with its own variable bindings, orders rows by keys built from its own
//! encoding of the terms, and counts the steps the query should take.
//! The paged query must agree with it at a fixed frontier: cursor pages
//! concatenate to exactly the reference rows with no omission or
//! duplication, only the last page reports complete, and unauthorized or
//! over-budget queries fail instead of reporting complete.
//!
//! This suite includes the graph modules and their dependencies by path.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::unnecessary_wraps,
    clippy::missing_const_for_fn
)]

#[path = "../src/canonical_cbor.rs"]
#[allow(dead_code)]
mod canonical_cbor;

#[path = "../src/id_shape.rs"]
#[allow(dead_code)]
mod id_shape;

#[path = "../src/signed_envelope.rs"]
#[allow(dead_code)]
mod signed_envelope;

#[path = "../src/hash_profile.rs"]
#[allow(dead_code)]
mod hash_profile;

#[path = "../src/graph/term.rs"]
#[allow(dead_code)]
mod term;

#[path = "../src/graph/cursor.rs"]
#[allow(dead_code)]
mod cursor;

#[path = "../src/graph/query.rs"]
#[allow(dead_code)]
mod query;

use std::collections::BTreeSet;

use cursor::Cursor;
use id_shape::{ContentId, HashProfile};
use proptest::prelude::*;
use query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use signed_envelope::{EnvelopeId, LogicalGraphId};
use term::{Term, Triple};

// ---------------------------------------------------------------------
// Fixture helpers.

fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn record(n: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn t(tag: u8, byte: u8) -> Term {
    Term::typed(u64::from(tag), vec![byte])
}

fn var(name: &str) -> Variable {
    Variable::new(name).unwrap()
}

fn v(name: &str) -> Option<TermPattern> {
    Some(TermPattern::Var(var(name)))
}

fn exact(term: Term) -> Option<TermPattern> {
    Some(TermPattern::Exact(term))
}

/// Compact assertion: (graph, record, index, s, p, o, source).
type Spec = (u8, u8, u32, (u8, u8), (u8, u8), (u8, u8), Option<u8>);

fn stored(spec: Spec) -> StoredAssertion {
    let (g, r, index, s, p, o, source) = spec;
    StoredAssertion {
        record: record(r),
        index,
        graph: graph(g),
        triple: Triple::new(t(s.0, s.1), t(p.0, p.1), t(o.0, o.1)),
        source_record: source.map(record),
    }
}

struct Readable(BTreeSet<u8>);

impl GraphReadPolicy for Readable {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.0.contains(&g.as_bytes()[0])
    }
}

fn all_graphs() -> Readable {
    Readable((0..=255).collect())
}

fn query(patterns: Vec<TriplePattern>, projection: &[&str], limit: u32) -> Query {
    Query {
        patterns,
        projection: projection.iter().map(|n| var(n)).collect(),
        limit: Some(limit),
        cursor: None,
    }
}

/// Follows cursors to the end and returns every page.
fn all_pages(
    mut q: Query,
    snapshot: &Snapshot,
    policy: &dyn GraphReadPolicy,
    profile: &Profile,
) -> Result<Vec<QueryPage>, QueryError> {
    let mut pages = Vec::new();
    loop {
        let page = run(&q, snapshot, policy, profile)?;
        let next = page.next_cursor.clone();
        pages.push(page);
        match next {
            Some(cursor) => q.cursor = Some(cursor),
            None => return Ok(pages),
        }
    }
}

// ---------------------------------------------------------------------
// Independent reference matcher.

/// Own canonical encoding of a one-byte typed term, `[0, tag, h'byte']`,
/// valid for tags below 24.
fn ref_term_bytes(term: &Term) -> Vec<u8> {
    let Term::Typed { type_tag, bytes } = term else {
        panic!("reference handles typed terms only")
    };
    assert!(*type_tag < 24 && bytes.len() < 24);
    let mut out = vec![0x83, 0x00, *type_tag as u8, 0x40 | bytes.len() as u8];
    out.extend_from_slice(bytes);
    out
}

type RefKey = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>, u32);

fn ref_key(a: &StoredAssertion) -> RefKey {
    (
        a.graph.as_bytes().to_vec(),
        ref_term_bytes(&a.triple.subject),
        ref_term_bytes(&a.triple.predicate),
        ref_term_bytes(&a.triple.object),
        a.record.content_id().digest().to_vec(),
        a.index,
    )
}

fn ref_bind(pos: Option<&TermPattern>, term: &Term, env: &mut Vec<(String, Term)>) -> bool {
    match pos {
        None => true,
        Some(TermPattern::Exact(want)) => want == term,
        Some(TermPattern::Var(name)) => {
            if let Some((_, bound)) = env.iter().find(|(n, _)| n == name.name()) {
                return bound == term;
            }
            env.push((name.name().to_owned(), term.clone()));
            true
        }
    }
}

/// Every consistent tuple for the first `upto` patterns, unordered.
fn ref_tuples(
    patterns: &[TriplePattern],
    upto: usize,
    readable: &[StoredAssertion],
) -> Vec<(Vec<usize>, Vec<(String, Term)>)> {
    let mut out = Vec::new();
    let n = readable.len();
    let total = n.pow(upto as u32);
    for mut code in 0..total {
        let mut chosen = Vec::with_capacity(upto);
        for _ in 0..upto {
            chosen.push(code % n);
            code /= n;
        }
        let mut env = Vec::new();
        let ok = patterns[..upto].iter().zip(&chosen).all(|(p, at)| {
            let a = &readable[*at];
            p.graph.is_none_or(|g| g == a.graph)
                && ref_bind(p.subject.as_ref(), &a.triple.subject, &mut env)
                && ref_bind(p.predicate.as_ref(), &a.triple.predicate, &mut env)
                && ref_bind(p.object.as_ref(), &a.triple.object, &mut env)
        });
        if ok {
            out.push((chosen, env));
        }
    }
    out
}

/// The readable assertions pattern `p` reads for one partial tuple, as
/// indexes into `readable` (sorted by key): for each position whose term
/// `env` or the pattern fixes, in subject, object, predicate order, the
/// readable assertions with that term there (and in the pattern's graph,
/// if it names one); the first of the shortest of those lists, or every
/// readable assertion in the pattern's graph when no term is known.
fn ref_candidates(
    p: &TriplePattern,
    env: &[(String, Term)],
    readable: &[StoredAssertion],
) -> Vec<usize> {
    let in_graph = |a: &StoredAssertion| p.graph.is_none_or(|g| g == a.graph);
    let known = |pos: Option<&TermPattern>| match pos {
        None => None,
        Some(TermPattern::Exact(term)) => Some(term.clone()),
        Some(TermPattern::Var(name)) => env
            .iter()
            .find(|(n, _)| n == name.name())
            .map(|(_, term)| term.clone()),
    };
    let positions: [(Option<Term>, fn(&StoredAssertion) -> &Term); 3] = [
        (known(p.subject.as_ref()), |a| &a.triple.subject),
        (known(p.object.as_ref()), |a| &a.triple.object),
        (known(p.predicate.as_ref()), |a| &a.triple.predicate),
    ];
    let mut best: Option<Vec<usize>> = None;
    for (term, at) in positions {
        let Some(term) = term else { continue };
        let list: Vec<usize> = (0..readable.len())
            .filter(|i| in_graph(&readable[*i]) && *at(&readable[*i]) == term)
            .collect();
        if best.as_ref().is_none_or(|b| list.len() < b.len()) {
            best = Some(list);
        }
    }
    best.unwrap_or_else(|| {
        (0..readable.len())
            .filter(|i| in_graph(&readable[*i]))
            .collect()
    })
}

fn ref_key_order(tuples: &mut [(Vec<usize>, Vec<(String, Term)>)], readable: &[StoredAssertion]) {
    tuples.sort_by(|a, b| {
        let ka: Vec<RefKey> = a.0.iter().map(|i| ref_key(&readable[*i])).collect();
        let kb: Vec<RefKey> = b.0.iter().map(|i| ref_key(&readable[*i])).collect();
        ka.cmp(&kb)
    });
}

/// Steps the page after row `after` takes (the first page when `None`;
/// a row is its tuple of indexes into `readable`, which is sorted by
/// key, so index order is key order). Every pattern but the last reads
/// every candidate of every consistent prefix at or after `after`'s
/// prefix, except that a prefix equal to `after`'s skips, for free, the
/// candidates below `after`'s assertion for that pattern. The last
/// pattern does the same, skipping `after`'s own assertion too, in row
/// order, until it holds `limit + 1` rows or runs out.
fn ref_page_steps(
    patterns: &[TriplePattern],
    readable: &[StoredAssertion],
    after: Option<&[usize]>,
    limit: u32,
) -> u64 {
    let keep = |chosen: &[usize]| after.is_none_or(|row| chosen >= &row[..chosen.len()]);
    let tight = |chosen: &[usize]| after.is_some_and(|row| chosen == &row[..chosen.len()]);
    let last = patterns.len() - 1;
    let mut steps: u64 = (0..last)
        .map(|i| {
            ref_tuples(patterns, i, readable)
                .iter()
                .filter(|(chosen, _)| keep(chosen))
                .map(|(chosen, env)| {
                    let candidates = ref_candidates(&patterns[i], env, readable);
                    let skipped = match after {
                        Some(row) if tight(chosen) => {
                            candidates.iter().filter(|c| **c < row[i]).count()
                        }
                        _ => 0,
                    };
                    (candidates.len() - skipped) as u64
                })
                .sum::<u64>()
        })
        .sum();
    let wanted = u64::from(limit) + 1;
    let mut prefixes = ref_tuples(patterns, last, readable);
    prefixes.retain(|(chosen, _)| keep(chosen));
    ref_key_order(&mut prefixes, readable);
    let mut produced = 0_u64;
    for (chosen, env) in prefixes {
        let floor = match after {
            Some(row) if tight(&chosen) => Some(row[last]),
            _ => None,
        };
        for i in ref_candidates(&patterns[last], &env, readable) {
            if floor.is_some_and(|floor| i <= floor) {
                continue;
            }
            steps += 1;
            let a = &readable[i];
            let mut env = env.clone();
            let p = &patterns[last];
            if ref_bind(p.subject.as_ref(), &a.triple.subject, &mut env)
                && ref_bind(p.predicate.as_ref(), &a.triple.predicate, &mut env)
                && ref_bind(p.object.as_ref(), &a.triple.object, &mut env)
            {
                produced += 1;
                if produced == wanted {
                    return steps;
                }
            }
        }
    }
    steps
}

struct Expected {
    rows: Vec<(Vec<Term>, Vec<(EnvelopeId, u32, Option<EnvelopeId>)>)>,
    /// Steps each page takes, first page first.
    page_steps: Vec<u64>,
}

fn reference(q: &Query, assertions: &[StoredAssertion], policy: &Readable) -> Expected {
    let mut readable: Vec<StoredAssertion> = assertions
        .iter()
        .filter(|a| policy.may_read(&a.graph))
        .cloned()
        .collect();
    readable.sort_by_key(ref_key);
    let mut tuples = ref_tuples(&q.patterns, q.patterns.len(), &readable);
    ref_key_order(&mut tuples, &readable);
    let limit = q.limit.unwrap();
    let total = tuples.len() as u64;
    let mut page_steps = vec![ref_page_steps(&q.patterns, &readable, None, limit)];
    let mut offset = u64::from(limit);
    while offset < total {
        let after = &tuples[usize::try_from(offset).unwrap() - 1].0;
        page_steps.push(ref_page_steps(&q.patterns, &readable, Some(after), limit));
        offset += u64::from(limit);
    }
    let rows = tuples
        .into_iter()
        .map(|(chosen, env)| {
            let values = q
                .projection
                .iter()
                .map(|p| env.iter().find(|(n, _)| n == p.name()).unwrap().1.clone())
                .collect();
            let matched = chosen
                .iter()
                .map(|i| {
                    let a = &readable[*i];
                    (a.record, a.index, a.source_record)
                })
                .collect();
            (values, matched)
        })
        .collect();
    Expected { rows, page_steps }
}

fn flatten(pages: &[QueryPage]) -> Vec<(Vec<Term>, Vec<(EnvelopeId, u32, Option<EnvelopeId>)>)> {
    pages
        .iter()
        .flat_map(|p| &p.rows)
        .map(|r| {
            (
                r.values.clone(),
                r.matched
                    .iter()
                    .map(|m| (m.record, m.index, m.source_record))
                    .collect(),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------
// Fixtures.

fn social() -> Vec<StoredAssertion> {
    // graph 1: alice(1) knows(9) bob(2), bob knows carol(3), alice likes(8) carol.
    // graph 2 (private): carol knows alice.
    [
        (1, 10, 0, (1, 1), (1, 9), (1, 2), None),
        (1, 10, 1, (1, 2), (1, 9), (1, 3), None),
        (1, 11, 0, (1, 1), (1, 8), (1, 3), Some(10)),
        (2, 12, 0, (1, 3), (1, 9), (1, 1), None),
    ]
    .into_iter()
    .map(stored)
    .collect()
}

#[test]
fn two_hop_join_returns_bindings_and_provenance_in_stable_order() {
    let snapshot = Snapshot::new(social());
    let q = query(
        vec![
            TriplePattern {
                subject: v("a"),
                predicate: exact(t(1, 9)),
                object: v("b"),
                ..TriplePattern::default()
            },
            TriplePattern {
                subject: v("b"),
                predicate: exact(t(1, 9)),
                object: v("c"),
                ..TriplePattern::default()
            },
        ],
        &["a", "c"],
        10,
    );
    let page = run(&q, &snapshot, &all_graphs(), &Profile::INITIAL).unwrap();
    // alice→bob→carol, bob→carol→alice (across graphs), carol→alice→bob.
    let got: Vec<Vec<Term>> = page.rows.iter().map(|r| r.values.clone()).collect();
    assert_eq!(
        got,
        vec![
            vec![t(1, 1), t(1, 3)],
            vec![t(1, 2), t(1, 1)],
            vec![t(1, 3), t(1, 2)],
        ]
    );
    assert!(page.complete);
    assert!(page.next_cursor.is_none());
    assert_eq!(page.cost.returned, 3);
    // The first pattern reads the three "knows" assertions; the second
    // reads, per row, the assertions whose subject is that row's `b`:
    // bob 1, carol 1, alice 2.
    assert_eq!(page.cost.scanned, 3 + (1 + 1 + 2));
    assert_eq!(page.snapshot, snapshot.frontier());

    // Provenance: the "likes" row cites its source record.
    let likes = query(
        vec![TriplePattern {
            predicate: exact(t(1, 8)),
            ..TriplePattern::default()
        }],
        &[],
        10,
    );
    let page = run(&likes, &snapshot, &all_graphs(), &Profile::INITIAL).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].matched[0].record, record(11));
    assert_eq!(page.rows[0].matched[0].source_record, Some(record(10)));
}

#[test]
fn unreadable_graphs_are_refused_by_name_and_invisible_otherwise() {
    let snapshot = Snapshot::new(social());
    let public = Readable(BTreeSet::from([1]));
    let named = query(
        vec![TriplePattern {
            graph: Some(graph(2)),
            ..TriplePattern::default()
        }],
        &[],
        10,
    );
    assert_eq!(
        run(&named, &snapshot, &public, &Profile::INITIAL),
        Err(QueryError::UnauthorizedGraph)
    );
    let any = query(
        vec![TriplePattern {
            subject: v("s"),
            ..TriplePattern::default()
        }],
        &["s"],
        10,
    );
    let page = run(&any, &snapshot, &public, &Profile::INITIAL).unwrap();
    assert_eq!(page.rows.len(), 3);
    // The hidden assertion does not show up in the cost either.
    assert_eq!(page.cost.scanned, 3);
}

#[test]
fn resume_after_revocation_serves_nothing_from_the_revoked_graph() {
    // Acceptance floor for #18874 (IDEA-0501): a cursor carries no
    // authority of its own. The policy passed at resume time is the
    // authority of record, so a graph revoked between page 1 and the
    // resume contributes nothing to the resumed page, and a resume that
    // names the revoked graph is refused outright.
    //
    // Oracle: the fixture itself — every matched assertion lives in
    // graph 7, so under a policy that no longer reads graph 7 the only
    // correct resumed page is empty, and the only correct named-graph
    // answer is UnauthorizedGraph.
    let only_seven: Vec<StoredAssertion> = [
        (7, 20, 0, (1, 1), (1, 9), (1, 2), None),
        (7, 20, 1, (1, 2), (1, 9), (1, 3), None),
        (7, 20, 2, (1, 3), (1, 9), (1, 1), None),
    ]
    .into_iter()
    .map(stored)
    .collect();
    let snapshot = Snapshot::new(only_seven);
    let before = Readable(BTreeSet::from([7]));

    let knows = |graph: Option<LogicalGraphId>| {
        query(
            vec![TriplePattern {
                graph,
                subject: v("a"),
                predicate: exact(t(1, 9)),
                object: v("b"),
                ..TriplePattern::default()
            }],
            &["a", "b"],
            1,
        )
    };

    // Page 1 under the pre-revocation policy, unnamed and named.
    let first = run(&knows(None), &snapshot, &before, &Profile::INITIAL).unwrap();
    assert_eq!(first.rows.len(), 1);
    assert!(!first.complete);
    let first_named = run(
        &knows(Some(graph(7))),
        &snapshot,
        &before,
        &Profile::INITIAL,
    )
    .unwrap();
    assert_eq!(first_named.rows.len(), 1);
    assert!(!first_named.complete);

    // Revocation: the resume-time policy no longer reads graph 7.
    let after = Readable(BTreeSet::new());

    let mut resumed = knows(None);
    resumed.cursor = first.next_cursor.clone();
    // Revoking graph 7 changes the caller's visible frontier, so the
    // pre-revocation cursor now fails closed as expired.
    assert_eq!(
        run(&resumed, &snapshot, &after, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );

    let mut resumed_named = knows(Some(graph(7)));
    resumed_named.cursor = first_named.next_cursor.clone();
    assert_eq!(
        run(&resumed_named, &snapshot, &after, &Profile::INITIAL),
        Err(QueryError::UnauthorizedGraph)
    );
}

#[test]
fn budget_and_limits_are_enforced_without_claiming_completeness() {
    let snapshot = Snapshot::new(social());
    let q = query(
        vec![TriplePattern::default(), TriplePattern::default()],
        &[],
        10,
    );
    // 4 steps bind the first pattern; the second stops at its eleventh
    // row (page of 10 plus one), the third candidate of the third
    // prefix: 4 + 4 + 3 more steps.
    let tight = Profile {
        max_steps: 14,
        ..Profile::INITIAL
    };
    assert_eq!(
        run(&q, &snapshot, &all_graphs(), &tight),
        Err(QueryError::BudgetExceeded { scanned: 15 })
    );
    let exact_fit = Profile {
        max_steps: 15,
        ..Profile::INITIAL
    };
    assert!(run(&q, &snapshot, &all_graphs(), &exact_fit).is_ok());

    let mut over = q.clone();
    over.limit = Some(Profile::INITIAL.row_ceiling + 1);
    assert_eq!(
        run(&over, &snapshot, &all_graphs(), &Profile::INITIAL)
            .unwrap_err()
            .class(),
        "invalid_pattern"
    );
    let mut zero = q.clone();
    zero.limit = Some(0);
    assert!(run(&zero, &snapshot, &all_graphs(), &Profile::INITIAL).is_err());
    let mut default = q;
    default.limit = None;
    let small = Profile {
        page_default: 5,
        ..Profile::INITIAL
    };
    let page = run(&default, &snapshot, &all_graphs(), &small).unwrap();
    assert_eq!(page.rows.len(), 5);
    assert!(!page.complete);
}

#[test]
fn malformed_queries_reject() {
    let snapshot = Snapshot::new(social());
    let empty = query(vec![], &[], 10);
    assert_eq!(
        run(&empty, &snapshot, &all_graphs(), &Profile::INITIAL)
            .unwrap_err()
            .class(),
        "invalid_pattern"
    );
    let unbound = query(vec![TriplePattern::default()], &["x"], 10);
    assert!(run(&unbound, &snapshot, &all_graphs(), &Profile::INITIAL).is_err());
    let too_many = query(vec![TriplePattern::default(); 9], &[], 10);
    assert!(run(&too_many, &snapshot, &all_graphs(), &Profile::INITIAL).is_err());
    for good in ["a_b", "_", "X9", &"x".repeat(64)] {
        assert!(Variable::new(good).is_ok(), "{good:?}");
    }
    for bad in ["", "has space", "dash-ed", &"x".repeat(65)] {
        assert!(Variable::new(bad).is_err(), "{bad:?}");
    }
}

/// A policy whose authority carries a generation (#18874, format v2).
struct Generational {
    readable: Readable,
    generation: u64,
}

impl GraphReadPolicy for Generational {
    fn may_read(&self, g: &LogicalGraphId) -> bool {
        self.readable.may_read(g)
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

#[test]
fn resume_after_authority_generation_advances_is_refused() {
    // Cursor format v2 (#18874): a cursor binds the authority generation
    // it was issued under. Same graphs, same query, same frontier — but
    // the resume-time policy speaks for a newer generation, so the
    // resume is refused as expired instead of serving the next page
    // under stale authority.
    let snapshot = Snapshot::new(social());
    let q = query(vec![TriplePattern::default()], &[], 1);
    let issued = Generational {
        readable: all_graphs(),
        generation: 7,
    };
    let first = run(&q, &snapshot, &issued, &Profile::INITIAL).unwrap();
    assert!(!first.complete);
    let cursor = first.next_cursor.unwrap();

    // Stable generation: the resume serves the next page.
    let mut resumed = q.clone();
    resumed.cursor = Some(cursor.clone());
    let page = run(&resumed, &snapshot, &issued, &Profile::INITIAL).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert!(!page.complete);

    // Advanced generation: the same cursor is refused.
    let advanced = Generational {
        readable: all_graphs(),
        generation: 8,
    };
    let mut stale = q;
    stale.cursor = Some(cursor);
    assert_eq!(
        run(&stale, &snapshot, &advanced, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
}

#[test]
fn version_1_cursor_bytes_are_refused() {
    // Format v1 carried no generation; a v1 byte string is refused as a
    // mismatch, never upgraded (cursors are single-frontier page tokens,
    // so refuse-loudly costs nothing).
    let snapshot = Snapshot::new(social());
    let q = query(vec![TriplePattern::default()], &[], 1);
    let v1 = canonical_cbor::encode_canonical(&canonical_cbor::Value::Array(vec![
        canonical_cbor::Value::UInt(1),
        canonical_cbor::Value::Bytes(snapshot.frontier().0.to_vec()),
        canonical_cbor::Value::Bytes(q.digest().to_vec()),
        canonical_cbor::Value::UInt(0),
    ]))
    .unwrap();
    let mut forged = q;
    forged.cursor = Some(Cursor::from_bytes(v1));
    assert_eq!(
        run(&forged, &snapshot, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );
}

#[test]
fn cursors_are_bound_to_their_query_and_frontier() {
    let snapshot = Snapshot::new(social());
    let q = query(vec![TriplePattern::default()], &[], 1);
    let first = run(&q, &snapshot, &all_graphs(), &Profile::INITIAL).unwrap();
    let cursor = first.next_cursor.unwrap();
    assert!(!first.complete);

    let mut other = query(
        vec![TriplePattern {
            subject: v("s"),
            ..TriplePattern::default()
        }],
        &[],
        1,
    );
    other.cursor = Some(cursor.clone());
    assert_eq!(
        run(&other, &snapshot, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );

    let mut grown = social();
    grown.push(stored((1, 13, 0, (1, 4), (1, 9), (1, 1), None)));
    let newer = Snapshot::new(grown);
    let mut resumed = q.clone();
    resumed.cursor = Some(cursor.clone());
    assert_eq!(
        run(&resumed, &newer, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );

    let mut forged = q.clone();
    forged.cursor = Some(Cursor::from_bytes(vec![0x01, 0x02]));
    assert_eq!(
        run(&forged, &snapshot, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );
    // Editing a real cursor's bytes does not move it to another query.
    let mut edited = cursor.as_bytes().to_vec();
    let last = edited.len() - 1;
    edited[last] ^= 0xff;
    forged.cursor = Some(Cursor::from_bytes(edited));
    assert_eq!(
        run(&forged, &snapshot, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );

    // The graph a pattern names is part of the query a cursor is for.
    let in_graph = |g: u8| {
        query(
            vec![TriplePattern {
                graph: Some(graph(g)),
                ..TriplePattern::default()
            }],
            &[],
            1,
        )
    };
    let g1_cursor = run(&in_graph(1), &snapshot, &all_graphs(), &Profile::INITIAL)
        .unwrap()
        .next_cursor
        .unwrap();
    let mut g2 = in_graph(2);
    g2.cursor = Some(g1_cursor);
    assert_eq!(
        run(&g2, &snapshot, &all_graphs(), &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );

    // A different page size may continue the same query.
    let mut wider = q;
    wider.limit = Some(10);
    wider.cursor = Some(cursor);
    let rest = run(&wider, &snapshot, &all_graphs(), &Profile::INITIAL).unwrap();
    assert_eq!(rest.rows.len(), 3);
    assert!(rest.complete);
}

#[test]
fn frontier_ignores_arrival_order_and_duplicates() {
    let mut shuffled = social();
    shuffled.reverse();
    shuffled.push(social()[0].clone());
    let a = Snapshot::new(social());
    let b = Snapshot::new(shuffled);
    assert_eq!(a.frontier(), b.frontier());
    assert_eq!(b.len(), 4);
    assert!(!b.is_empty() && Snapshot::new(Vec::new()).is_empty());
    assert_ne!(
        a.frontier(),
        Snapshot::new(social()[..3].to_vec()).frontier()
    );
    // The frontier covers each assertion's index, not only its record.
    let mut moved = social();
    moved[0].index = 7;
    assert_ne!(a.frontier(), Snapshot::new(moved).frontier());
}

// ---------------------------------------------------------------------
// Property test against the reference matcher.

fn term_strategy() -> impl Strategy<Value = (u8, u8)> {
    (0_u8..2, 0_u8..2)
}

fn assertion_strategy() -> impl Strategy<Value = Spec> {
    (
        1_u8..3,
        0_u8..4,
        0_u32..3,
        term_strategy(),
        term_strategy(),
        term_strategy(),
        prop::option::of(0_u8..4),
    )
}

fn position_strategy() -> impl Strategy<Value = Option<TermPattern>> {
    prop_oneof![
        2 => Just(None),
        1 => term_strategy().prop_map(|(a, b)| exact(t(a, b))),
        3 => prop::sample::select(vec!["x", "y", "z"]).prop_map(v),
    ]
}

fn pattern_strategy() -> impl Strategy<Value = TriplePattern> {
    (
        prop::option::weighted(0.2, 1_u8..4),
        position_strategy(),
        position_strategy(),
        position_strategy(),
    )
        .prop_map(|(g, subject, predicate, object)| TriplePattern {
            graph: g.map(graph),
            subject,
            predicate,
            object,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn paged_query_matches_the_reference(
        specs in prop::collection::vec(assertion_strategy(), 3..12),
        patterns in prop::collection::vec(pattern_strategy(), 1..4),
        projection in prop::sample::subsequence(vec!["x", "y", "z"], 0..=3),
        readable in prop::collection::btree_set(1_u8..4, 1..=3),
        limit in 1_u32..5,
        max_steps in prop_oneof![1 => 0_u64..60, 3 => Just(u64::MAX)],
    ) {
        // Assertion ids are unique in a real store.
        let mut ids = BTreeSet::new();
        let assertions: Vec<StoredAssertion> = specs
            .into_iter()
            .filter(|s| ids.insert((s.1, s.2)))
            .map(stored)
            .collect();
        let snapshot = Snapshot::new(assertions.clone());
        let policy = Readable(readable);
        let profile = Profile { page_default: 3, row_ceiling: 4, max_steps };
        let mut q = query(patterns, &projection, limit);
        q.projection.retain(|p| {
            q.patterns.iter().any(|pat| {
                [&pat.subject, &pat.predicate, &pat.object]
                    .into_iter()
                    .any(|pos| matches!(pos, Some(TermPattern::Var(x)) if x == p))
            })
        });

        let named_hidden = q
            .patterns
            .iter()
            .filter_map(|p| p.graph.as_ref())
            .any(|g| !policy.may_read(g));
        let got = all_pages(q.clone(), &snapshot, &policy, &profile);
        if named_hidden {
            prop_assert_eq!(got.unwrap_err(), QueryError::UnauthorizedGraph);
            return Ok(());
        }
        let want = reference(&q, &assertions, &policy);
        if want.page_steps.iter().any(|steps| *steps > max_steps) {
            prop_assert_eq!(
                got.unwrap_err(),
                QueryError::BudgetExceeded { scanned: max_steps + 1 }
            );
            return Ok(());
        }
        let pages = got.unwrap();
        prop_assert_eq!(flatten(&pages), want.rows);
        for (i, page) in pages.iter().enumerate() {
            let last = i + 1 == pages.len();
            prop_assert_eq!(page.complete, last);
            prop_assert_eq!(page.next_cursor.is_none(), last);
            prop_assert!(page.rows.len() <= limit as usize);
            prop_assert_eq!(page.cost.returned as usize, page.rows.len());
            prop_assert_eq!(page.cost.scanned, want.page_steps[i]);
            prop_assert_eq!(page.snapshot, snapshot.visible_frontier(&policy));
            if !last {
                prop_assert_eq!(page.rows.len(), limit as usize);
            }
        }
    }
}
