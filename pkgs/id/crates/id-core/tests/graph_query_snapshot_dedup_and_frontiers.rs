#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::query::{GraphReadPolicy, Snapshot, StoredAssertion};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

struct SingleGraph(LogicalGraphId);
impl GraphReadPolicy for SingleGraph {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == self.0
    }
}

fn term(s: &str) -> Term {
    Term::Typed {
        type_tag: 1,
        bytes: s.as_bytes().to_vec(),
    }
}

fn env_id(seed: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::of_bytes(HashProfile::RawBlake3_256, seed).unwrap())
}

#[test]
fn snapshot_dedups_per_graph_and_isolates_visible_frontier() {
    let g1 = LogicalGraphId::new([1; 32]);
    let g2 = LogicalGraphId::new([2; 32]);
    let rec = env_id(b"rec-1");

    let a1 = StoredAssertion {
        record: rec,
        index: 0,
        graph: g1,
        triple: Triple {
            subject: term("s1"),
            predicate: term("p1"),
            object: term("o1"),
        },
        source_record: None,
    };
    // Same (record, index) in a different graph is distinct.
    let a2 = StoredAssertion {
        graph: g2,
        ..a1.clone()
    };

    let s_fwd = Snapshot::new(vec![a1.clone(), a1.clone(), a2.clone()]);
    let s_rev = Snapshot::new(vec![a2, a1.clone()]);
    assert_eq!(s_fwd.len(), 2);
    assert!(!s_fwd.is_empty());
    assert_eq!(s_fwd.frontier(), s_rev.frontier());

    // visible_frontier for g1-only policy equals graph_frontier(&g1) and ignores g2.
    let s_only_g1 = Snapshot::new(vec![a1]);
    let policy_g1 = SingleGraph(g1);
    assert_eq!(
        s_fwd.visible_frontier(&policy_g1),
        s_fwd.graph_frontier(&g1)
    );
    assert_eq!(s_fwd.visible_frontier(&policy_g1), s_only_g1.frontier());
}
