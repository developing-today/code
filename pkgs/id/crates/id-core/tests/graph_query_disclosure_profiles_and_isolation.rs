#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion,
    TriplePattern, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct ScopedPolicy {
    allowed: LogicalGraphId,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for ScopedPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.allowed
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

#[test]
fn low_disclosure_hides_unauthorized_graph_existence_and_cost() {
    let public_g = LogicalGraphId::new([1; 32]);
    let secret_g = LogicalGraphId::new([2; 32]);

    let pub_assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(HashProfile::RawBlake3_256, b"pub").unwrap(),
        ),
        index: 0,
        graph: public_g,
        triple: Triple {
            subject: term("a"),
            predicate: term("p"),
            object: term("b"),
        },
        source_record: None,
    };
    let sec_assertion = StoredAssertion {
        record: EnvelopeId::from_content_id(
            ContentId::of_bytes(HashProfile::RawBlake3_256, b"sec").unwrap(),
        ),
        index: 0,
        graph: secret_g,
        triple: Triple {
            subject: term("secret"),
            predicate: term("p"),
            object: term("val"),
        },
        source_record: None,
    };

    let snap_with_secret = Snapshot::new(vec![pub_assertion.clone(), sec_assertion]);
    let snap_without_secret = Snapshot::new(vec![pub_assertion]);

    let named_secret_query = Query {
        patterns: vec![TriplePattern {
            graph: Some(secret_g),
            ..TriplePattern::default()
        }],
        projection: Vec::new(),
        limit: Some(10),
        cursor: None,
    };

    // DiscloseUnauthorized rejects explicitly named secret_g.
    let disclose = ScopedPolicy {
        allowed: public_g,
        disclosure: DisclosureProfile::DiscloseUnauthorized,
    };
    assert_eq!(
        run(
            &named_secret_query,
            &snap_with_secret,
            &disclose,
            &Profile::INITIAL
        ),
        Err(QueryError::UnauthorizedGraph)
    );

    // LowDisclosure yields identical empty zero-step page with/without secret_g populated.
    let low = ScopedPolicy {
        allowed: public_g,
        disclosure: DisclosureProfile::LowDisclosure,
    };
    let p_with = run(
        &named_secret_query,
        &snap_with_secret,
        &low,
        &Profile::INITIAL,
    )
    .unwrap();
    let p_without = run(
        &named_secret_query,
        &snap_without_secret,
        &low,
        &Profile::INITIAL,
    )
    .unwrap();
    assert_eq!(p_with.rows, [] as [id_core::graph::query::Row; 0]);
    assert!(p_with.complete);
    assert_eq!(p_with.cost.scanned, 0);
    assert_eq!(p_with, p_without);
}
