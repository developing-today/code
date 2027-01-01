//! Spec-derived test table: Live Query Subscriptions & Wire Spec (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/live_query.rs`.
//!
//! - `row_key` and `decode_row_key` round-trip canonical `Vec<Term>` tuples
//!   and reject malformed bytes with `FeedError::Encoding` (`class == "encoding"`).
//! - `query_vis_key` is deterministic and sensitive to both `scope` and `query`.
//! - `SubQuerySpec` validates version (`SUB_QUERY_SPEC_VERSION == 1`),
//!   round-trips via CBOR (`encode_cbor`/`decode_cbor`), postcard
//!   (`encode_postcard`/`decode_postcard`), and default `encode`/`decode`, and
//!   rejects unsupported versions.
//! - `QueryFeed::refresh` emits asserted/withdrawn counts, enforces `max_rows`
//!   with `FeedError::TooManyRows` (`class == "too_many_rows"`), and triggers
//!   `policy_reset` when `authority_generation` changes.
//!
//! Coverage statement: covers `SUB_QUERY_SPEC_VERSION`, `FeedError::class`,
//! `row_key`, `decode_row_key`, `query_vis_key`, `SubQuerySpec`, `QueryFeed`,
//! and `FeedOutcome`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::live_query::{
    FeedError, QueryFeed, SUB_QUERY_SPEC_VERSION, SubQuerySpec, decode_row_key, query_vis_key,
    row_key,
};
use id_core::graph::live_sub::{HostConfig, LiveSubHost};
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct TestPolicy {
    allowed: BTreeSet<[u8; 32]>,
    authority_gen: u64,
}

impl GraphReadPolicy for TestPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.authority_gen
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

fn term(s: &str) -> Term {
    Term::typed(1, s.as_bytes().to_vec())
}

fn sample_query() -> Query {
    let x = Variable::new("x").unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: None,
            subject: Some(TermPattern::Var(x.clone())),
            predicate: Some(TermPattern::Exact(term("tag"))),
            object: Some(TermPattern::Exact(term("rust"))),
        }],
        projection: vec![x],
        limit: Some(50),
        cursor: None,
    }
}

fn assertion(rec: u8, graph: [u8; 32], s: &str, p: &str, o: &str) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [rec; 32])),
        index: 0,
        graph: LogicalGraphId::new(graph),
        triple: Triple::new(term(s), term(p), term(o)),
        source_record: None,
    }
}

#[test]
fn row_key_and_vis_key_determinism_table() {
    let vals = vec![term("alice"), term("bob")];
    let encoded = row_key(&vals).unwrap();
    assert_eq!(decode_row_key(&encoded).unwrap(), vals);

    let err = decode_row_key(&[0xFF, 0xFE]).unwrap_err();
    assert_eq!(err, FeedError::Encoding);
    assert_eq!(err.class(), "encoding");

    let q = sample_query();
    let k1 = query_vis_key(&[1u8; 32], &q);
    let k2 = query_vis_key(&[1u8; 32], &q);
    let k3 = query_vis_key(&[2u8; 32], &q);
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
}

#[test]
fn sub_query_spec_codecs_and_version_validation_table() {
    assert_eq!(SUB_QUERY_SPEC_VERSION, 1);
    let spec = SubQuerySpec::new(sample_query())
        .with_max_rows(25)
        .with_graph_scope([0xAA; 32]);
    spec.validate().unwrap();

    let cbor = spec.encode_cbor().unwrap();
    assert_eq!(SubQuerySpec::decode_cbor(&cbor).unwrap(), spec);

    let pc = spec.encode_postcard().unwrap();
    assert_eq!(SubQuerySpec::decode_postcard(&pc).unwrap(), spec);

    let wire = spec.encode().unwrap();
    assert_eq!(SubQuerySpec::decode(&wire).unwrap(), spec);

    // Unsupported version rejected
    let mut bad = spec;
    bad.version = 99;
    assert_eq!(bad.validate().unwrap_err().class(), "encoding");
}

#[test]
fn query_feed_refresh_row_cap_and_policy_reset_table() {
    let g = [0x11; 32];
    let scope = [0x22; 32];
    let mut host = LiveSubHost::new(HostConfig {
        store_epoch: 1,
        retention: 16,
        ring_cap: 16,
    });
    let mut feed = QueryFeed::new(&scope, sample_query(), 2);
    assert_eq!(feed.max_rows(), 2);

    let policy_v1 = TestPolicy {
        allowed: BTreeSet::from([g]),
        authority_gen: 1,
    };

    // First refresh asserts 2 rows
    let snap1 = Snapshot::new(vec![
        assertion(1, g, "a", "tag", "rust"),
        assertion(2, g, "b", "tag", "rust"),
    ]);
    let out1 = feed
        .refresh(&snap1, &policy_v1, &Profile::INITIAL, &mut host)
        .unwrap();
    assert_eq!(out1.asserted, 2);
    assert_eq!(out1.withdrawn, 0);
    assert!(!out1.policy_reset);
    assert_eq!(feed.rows().len(), 2);

    // Exceeding max_rows (3 > 2) fails with TooManyRows
    let snap_over = Snapshot::new(vec![
        assertion(1, g, "a", "tag", "rust"),
        assertion(2, g, "b", "tag", "rust"),
        assertion(3, g, "c", "tag", "rust"),
    ]);
    let err = feed
        .refresh(&snap_over, &policy_v1, &Profile::INITIAL, &mut host)
        .unwrap_err();
    assert_eq!(err, FeedError::TooManyRows { limit: 2 });
    assert_eq!(err.class(), "too_many_rows");

    // Authority generation bump triggers policy_reset
    let policy_v2 = TestPolicy {
        allowed: BTreeSet::from([g]),
        authority_gen: 2,
    };
    let out2 = feed
        .refresh(&snap1, &policy_v2, &Profile::INITIAL, &mut host)
        .unwrap();
    assert!(out2.policy_reset);
}
