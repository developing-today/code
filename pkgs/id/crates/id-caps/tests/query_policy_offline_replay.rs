//! Defensive offline-replay verification suite for `id_caps::query_policy` (Refs #22047).
//!
//! Validates graph-wide data classification composed over `GraphReadPolicy`:
//! S0..S3 sensitivity ordering, hard prohibition on serving S3 data to remote
//! queries, fail-closed S2 default for unlabeled graphs, deny-wins composition
//! over underlying authority, mandatory `LowDisclosure` non-interference, and
//! insertion-order-independent `authority_generation` hashing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_caps::query_policy::{
    ClassifiedGraphPolicy, ClassifiedQueryContext, QueryOrigin, QuerySensitivity,
};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;

fn graph_id(tag: u8) -> LogicalGraphId {
    LogicalGraphId::new([tag; 32])
}

struct StubAuthority {
    allowed: Vec<LogicalGraphId>,
    generation: u64,
}

impl GraphReadPolicy for StubAuthority {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.iter().any(|g| g == graph)
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

#[test]
fn sensitivity_ordering_predicates_and_remote_s3_prohibition() {
    assert!(QuerySensitivity::S0 < QuerySensitivity::S1);
    assert!(QuerySensitivity::S1 < QuerySensitivity::S2);
    assert!(QuerySensitivity::S2 < QuerySensitivity::S3);
    assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);

    assert!(QuerySensitivity::S0.is_public());
    assert!(!QuerySensitivity::S1.is_public());
    assert!(!QuerySensitivity::S2.is_public());
    assert!(!QuerySensitivity::S3.is_public());

    assert!(!QuerySensitivity::S0.is_restricted());
    assert!(!QuerySensitivity::S1.is_restricted());
    assert!(!QuerySensitivity::S2.is_restricted());
    assert!(QuerySensitivity::S3.is_restricted());

    assert!(QueryOrigin::Local.is_local());
    assert!(!QueryOrigin::Local.is_remote());
    assert!(QueryOrigin::Remote.is_remote());
    assert!(!QueryOrigin::Remote.is_local());

    for level in [
        QuerySensitivity::S0,
        QuerySensitivity::S1,
        QuerySensitivity::S2,
        QuerySensitivity::S3,
    ] {
        assert!(level.allows_origin(QueryOrigin::Local));
    }
    assert!(QuerySensitivity::S0.allows_origin(QueryOrigin::Remote));
    assert!(QuerySensitivity::S1.allows_origin(QueryOrigin::Remote));
    assert!(QuerySensitivity::S2.allows_origin(QueryOrigin::Remote));
    assert!(!QuerySensitivity::S3.allows_origin(QueryOrigin::Remote));
}

#[test]
fn unlabeled_graphs_fail_closed_to_confidential_s2() {
    let unlabeled = graph_id(0xAA);
    let empty: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();

    let ctx_s1 = ClassifiedQueryContext::new(&empty, QuerySensitivity::S1, QueryOrigin::Local);
    assert_eq!(
        ctx_s1.effective_sensitivity(&unlabeled),
        QuerySensitivity::S2
    );
    assert!(!ctx_s1.permits_classification(&unlabeled));

    let ctx_s2 = ClassifiedQueryContext::new(&empty, QuerySensitivity::S2, QueryOrigin::Remote);
    assert!(ctx_s2.permits_classification(&unlabeled));

    let auth = StubAuthority {
        allowed: vec![unlabeled],
        generation: 1,
    };
    let policy_s1 = ClassifiedGraphPolicy {
        authority: &auth,
        classifications: &empty,
        clearance: QuerySensitivity::S1,
        origin: QueryOrigin::Local,
    };
    assert!(!policy_s1.may_read(&unlabeled));
}

#[test]
fn deny_wins_over_underlying_authority_and_remote_s3_withheld() {
    let g_denied = graph_id(0x01);
    let g_s3 = graph_id(0x03);
    let mut map = HashMap::new();
    map.insert(g_denied, QuerySensitivity::S0);
    map.insert(g_s3, QuerySensitivity::S3);

    let auth = StubAuthority {
        allowed: vec![g_s3],
        generation: 7,
    };

    let local_s3 = ClassifiedGraphPolicy {
        authority: &auth,
        classifications: &map,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Local,
    };
    assert!(!local_s3.may_read(&g_denied));
    assert!(local_s3.may_read(&g_s3));

    let remote_s3 = ClassifiedGraphPolicy {
        authority: &auth,
        classifications: &map,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Remote,
    };
    assert!(!remote_s3.may_read(&g_denied));
    assert!(!remote_s3.may_read(&g_s3));
}

#[test]
fn disclosure_profile_always_enforces_low_disclosure() {
    let empty: HashMap<LogicalGraphId, QuerySensitivity> = HashMap::new();
    let auth = StubAuthority {
        allowed: Vec::new(),
        generation: 0,
    };
    assert_eq!(
        auth.disclosure_profile(),
        DisclosureProfile::DiscloseUnauthorized
    );

    let policy = ClassifiedGraphPolicy {
        authority: &auth,
        classifications: &empty,
        clearance: QuerySensitivity::S0,
        origin: QueryOrigin::Remote,
    };
    assert_eq!(
        policy.disclosure_profile(),
        DisclosureProfile::LowDisclosure
    );
}

#[test]
fn authority_generation_is_order_independent_and_input_sensitive() {
    let g1 = graph_id(0x10);
    let g2 = graph_id(0x20);

    let mut map_ab = HashMap::new();
    map_ab.insert(g1, QuerySensitivity::S0);
    map_ab.insert(g2, QuerySensitivity::S2);

    let mut map_ba = HashMap::new();
    map_ba.insert(g2, QuerySensitivity::S2);
    map_ba.insert(g1, QuerySensitivity::S0);

    let auth1 = StubAuthority {
        allowed: vec![g1, g2],
        generation: 10,
    };
    let auth2 = StubAuthority {
        allowed: vec![g1, g2],
        generation: 11,
    };

    let p_ab = ClassifiedGraphPolicy {
        authority: &auth1,
        classifications: &map_ab,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    let p_ba = ClassifiedGraphPolicy {
        authority: &auth1,
        classifications: &map_ba,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    let base_gen = p_ab.authority_generation();
    assert_eq!(base_gen, p_ba.authority_generation());

    // Changing underlying authority generation advances policy generation.
    let p_auth_bumped = ClassifiedGraphPolicy {
        authority: &auth2,
        classifications: &map_ab,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert_ne!(base_gen, p_auth_bumped.authority_generation());

    // Changing clearance advances generation.
    let p_clearance = ClassifiedGraphPolicy {
        authority: &auth1,
        classifications: &map_ab,
        clearance: QuerySensitivity::S3,
        origin: QueryOrigin::Local,
    };
    assert_ne!(base_gen, p_clearance.authority_generation());

    // Changing origin advances generation.
    let p_remote = ClassifiedGraphPolicy {
        authority: &auth1,
        classifications: &map_ab,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Remote,
    };
    assert_ne!(base_gen, p_remote.authority_generation());

    // Reclassifying g1 from S0 to S1 advances generation even though S2 clearance still reads both.
    let mut map_reclassified = HashMap::new();
    map_reclassified.insert(g1, QuerySensitivity::S1);
    map_reclassified.insert(g2, QuerySensitivity::S2);
    let p_reclass = ClassifiedGraphPolicy {
        authority: &auth1,
        classifications: &map_reclassified,
        clearance: QuerySensitivity::S2,
        origin: QueryOrigin::Local,
    };
    assert!(p_reclass.may_read(&g1));
    assert_ne!(base_gen, p_reclass.authority_generation());
}

#[test]
fn context_accessors_and_exhaustive_clearance_origin_matrix() {
    let graphs = [
        (graph_id(0x00), QuerySensitivity::S0),
        (graph_id(0x01), QuerySensitivity::S1),
        (graph_id(0x02), QuerySensitivity::S2),
        (graph_id(0x03), QuerySensitivity::S3),
    ];
    let map: HashMap<LogicalGraphId, QuerySensitivity> = graphs.iter().copied().collect();

    for origin in [QueryOrigin::Local, QueryOrigin::Remote] {
        for clearance in [
            QuerySensitivity::S0,
            QuerySensitivity::S1,
            QuerySensitivity::S2,
            QuerySensitivity::S3,
        ] {
            let ctx = ClassifiedQueryContext::new(&map, clearance, origin);
            assert_eq!(ctx.clearance(), clearance);
            assert_eq!(ctx.origin(), origin);

            for &(gid, level) in &graphs {
                assert_eq!(ctx.effective_sensitivity(&gid), level);
                let expected = level <= clearance && !(origin.is_remote() && level.is_restricted());
                assert_eq!(ctx.permits_classification(&gid), expected);
            }
        }
    }
}
