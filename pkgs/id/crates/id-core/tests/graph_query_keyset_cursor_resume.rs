//! Keyset cursors for graph queries (#21519): a resumed page seeks just
//! past the previous page's last row, so it costs about its page size,
//! and the cursor is bound to the query, frontier, authority generation,
//! capability scope and the last row's assertion identities.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::cursor::{
    AssertionRef, CURSOR_VERSION, Cursor, CursorError, Frontier, KEYSET_CURSOR_VERSION,
};
use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, QueryPage, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct Reads(BTreeSet<u8>);
impl GraphReadPolicy for Reads {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.0.contains(&graph.as_bytes()[0])
    }
}

const fn graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

fn assertion(g: u8, subject: &str, i: u32) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(
                HashProfile::RawBlake3_256,
                &[&[g][..], &i.to_be_bytes()].concat(),
            )
            .unwrap(),
        ),
        index: i,
        graph: graph(g),
        triple: Triple {
            subject: term(subject),
            predicate: term("item"),
            object: term(&format!("v{i:03}")),
        },
        source_record: None,
    }
}

/// A hot node: `hub` has `n` objects in graph 1, plus noise in graph 2.
fn hot(n: u32) -> Snapshot {
    let mut all: Vec<StoredAssertion> = (0..n).map(|i| assertion(1, "hub", i)).collect();
    all.extend((0..n).map(|i| assertion(2, "hub", i)));
    all.extend((0..n).map(|i| assertion(1, "cold", i)));
    Snapshot::new(all)
}

fn hub_query(limit: u32) -> Query {
    let o = Variable::new("o").unwrap();
    Query {
        patterns: vec![TriplePattern {
            subject: Some(TermPattern::Exact(term("hub"))),
            object: Some(TermPattern::Var(o.clone())),
            ..TriplePattern::default()
        }],
        projection: vec![o],
        limit: Some(limit),
        cursor: None,
    }
}

fn pages(mut q: Query, snapshot: &Snapshot, policy: &Reads) -> Vec<QueryPage> {
    let mut out = Vec::new();
    loop {
        let page = run(&q, snapshot, policy, &Profile::INITIAL).unwrap();
        let next = page.next_cursor.clone();
        out.push(page);
        match next {
            Some(cursor) => q.cursor = Some(cursor),
            None => return out,
        }
    }
}

fn items(cursor: &Cursor) -> Vec<Value> {
    let Value::Array(items) = decode_canonical(cursor.as_bytes()).unwrap() else {
        panic!("a cursor is a CBOR array");
    };
    items
}

fn rebuilt(items: Vec<Value>) -> Cursor {
    Cursor::from_bytes(encode_canonical(&Value::Array(items)).unwrap())
}

#[test]
fn every_resumed_page_over_a_hot_node_costs_its_page_size() {
    let snapshot = hot(200);
    let policy = Reads(BTreeSet::from([1]));
    let got = pages(hub_query(10), &snapshot, &policy);
    assert_eq!(got.len(), 20);
    for (i, page) in got.iter().enumerate() {
        let last = i + 1 == got.len();
        assert_eq!(page.rows.len(), 10);
        assert_eq!(page.complete, last);
        // A full page plus one look-ahead row, or exactly the rest.
        assert_eq!(page.cost.scanned, if last { 10 } else { 11 }, "page {i}");
    }
    let objects: Vec<Term> = got
        .iter()
        .flat_map(|page| page.rows.iter().map(|row| row.values[0].clone()))
        .collect();
    let want: Vec<Term> = (0..200).map(|i| term(&format!("v{i:03}"))).collect();
    assert_eq!(objects, want);
}

#[test]
fn joins_resume_without_omission_or_duplication_at_any_page_size() {
    // hub -item-> vNNN, and each vNNN -item-> two leaves.
    let mut all: Vec<StoredAssertion> = (0..12).map(|i| assertion(1, "hub", i)).collect();
    for i in 0..12 {
        for leaf in 0..2 {
            all.push(assertion(1, &format!("v{i:03}"), 100 + i * 2 + leaf));
        }
    }
    let snapshot = Snapshot::new(all);
    let policy = Reads(BTreeSet::from([1]));
    let (o, leaf) = (Variable::new("o").unwrap(), Variable::new("leaf").unwrap());
    let q = |limit| Query {
        patterns: vec![
            TriplePattern {
                subject: Some(TermPattern::Exact(term("hub"))),
                object: Some(TermPattern::Var(o.clone())),
                ..TriplePattern::default()
            },
            TriplePattern {
                subject: Some(TermPattern::Var(o.clone())),
                object: Some(TermPattern::Var(leaf.clone())),
                ..TriplePattern::default()
            },
        ],
        projection: vec![o.clone(), leaf.clone()],
        limit: Some(limit),
        cursor: None,
    };
    let whole: Vec<_> = pages(q(1_000), &snapshot, &policy)
        .into_iter()
        .flat_map(|page| page.rows)
        .collect();
    assert_eq!(whole.len(), 24);
    for limit in 1..=7 {
        let paged: Vec<_> = pages(q(limit), &snapshot, &policy)
            .into_iter()
            .flat_map(|page| page.rows)
            .collect();
        assert_eq!(paged, whole, "limit {limit}");
    }
}

#[test]
fn keyset_cursors_bind_scope_and_refuse_forged_or_offset_positions() {
    let snapshot = hot(6);
    let policy = Reads(BTreeSet::from([1]));
    let mut q = hub_query(2);
    let first = run(&q, &snapshot, &policy, &Profile::INITIAL).unwrap();
    let cursor = first.next_cursor.unwrap();
    let real = items(&cursor);
    assert_eq!(real.len(), 6);
    assert_eq!(real[0], Value::UInt(KEYSET_CURSOR_VERSION));

    // Another capability scope: Expired.
    let mut other_scope = real.clone();
    other_scope[4] = Value::Bytes(vec![0x5c; 32]);
    q.cursor = Some(rebuilt(other_scope));
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );

    // An identity in a graph the caller cannot read, though it exists:
    // Mismatch, the same as an identity that names nothing.
    let Value::Array(last) = &real[5] else {
        panic!("last row identities")
    };
    let Value::Array(entry) = &last[0] else {
        panic!("one identity")
    };
    for graph_bytes in [[2_u8; 32], [9; 32]] {
        let mut forged_entry = entry.clone();
        forged_entry[0] = Value::Bytes(graph_bytes.to_vec());
        let mut forged = real.clone();
        forged[5] = Value::Array(vec![Value::Array(forged_entry)]);
        q.cursor = Some(rebuilt(forged));
        assert_eq!(
            run(&q, &snapshot, &policy, &Profile::INITIAL),
            Err(QueryError::CursorMismatch)
        );
    }

    // One identity per pattern, no more and no fewer.
    let mut doubled = real.clone();
    doubled[5] = Value::Array(vec![
        Value::Array(entry.clone()),
        Value::Array(entry.clone()),
    ]);
    q.cursor = Some(rebuilt(doubled));
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );
    let mut emptied = real.clone();
    emptied[5] = Value::Array(Vec::new());
    q.cursor = Some(rebuilt(emptied));
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );

    // An offset (v2) cursor for this query, frontier and generation is
    // refused as a mismatch; a stale one still reports Expired first.
    let frontier = snapshot.visible_frontier(&policy);
    q.cursor = Some(Cursor::new(frontier, q.digest(), 0, 2));
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL),
        Err(QueryError::CursorMismatch)
    );
    q.cursor = Some(Cursor::new(Frontier([0xab; 32]), q.digest(), 0, 2));
    assert_eq!(
        run(&q, &snapshot, &policy, &Profile::INITIAL),
        Err(QueryError::CursorExpired)
    );
}

#[test]
fn keyset_cursor_bytes_roundtrip_and_check_in_order() {
    let frontier = Frontier([0x11; 32]);
    let query = [0x22; 32];
    let scope = [0x33; 32];
    let last = [
        AssertionRef {
            graph: [1; 32],
            tag: 7,
            digest: [0x44; 32],
            index: 0,
        },
        AssertionRef {
            graph: [2; 32],
            tag: u8::MAX,
            digest: [0x55; 32],
            index: u32::MAX,
        },
    ];
    let cursor = Cursor::keyset(frontier, query, 9, scope, &last);
    let again = Cursor::from_bytes(cursor.as_bytes().to_vec());
    assert_eq!(
        again.resume_keyset(frontier, query, 9, scope),
        Ok(last.to_vec())
    );

    // Query first, then frontier and generation, then scope.
    assert_eq!(
        cursor.resume_keyset(Frontier([0; 32]), [0; 32], 0, [0; 32]),
        Err(CursorError::Mismatch)
    );
    assert_eq!(
        cursor.resume_keyset(Frontier([0; 32]), query, 9, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        cursor.resume_keyset(frontier, query, 10, scope),
        Err(CursorError::Expired)
    );
    assert_eq!(
        cursor.resume_keyset(frontier, query, 9, [0; 32]),
        Err(CursorError::Expired)
    );
    // An offset cursor's own reader refuses the keyset format.
    assert_eq!(
        cursor.resume(frontier, query, 9),
        Err(CursorError::Mismatch)
    );
    // And the keyset reader refuses a current offset cursor.
    assert_eq!(CURSOR_VERSION, 2);
    assert_eq!(
        Cursor::new(frontier, query, 9, 4).resume_keyset(frontier, query, 9, scope),
        Err(CursorError::Mismatch)
    );

    // Out-of-range identity fields are not a cursor.
    let mut fields = items(&cursor);
    let entry: Vec<Value> = match &fields[5] {
        Value::Array(entries) => match &entries[0] {
            Value::Array(entry) => entry.clone(),
            _ => panic!("identity"),
        },
        _ => panic!("identities"),
    };
    for (field, bad) in [
        (1, Value::UInt(256)),
        (3, Value::UInt(u64::from(u32::MAX) + 1)),
        (0, Value::Bytes(vec![1; 31])),
        (2, Value::Bytes(vec![1; 33])),
    ] {
        let mut broken = entry.clone();
        broken[field] = bad;
        fields[5] = Value::Array(vec![Value::Array(broken)]);
        assert_eq!(
            rebuilt(fields.clone()).resume_keyset(frontier, query, 9, scope),
            Err(CursorError::Mismatch)
        );
    }
    fields[5] = Value::Array(vec![Value::Array(entry); 9]);
    assert_eq!(
        rebuilt(fields).resume_keyset(frontier, query, 9, scope),
        Err(CursorError::Mismatch)
    );
}
