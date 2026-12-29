//! Spec-derived test table: Pre-Execution GraphQL Static Guard (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/graph/graphql_guard.rs` (#21451).
//!
//! - `OperationKind::Mutation` is refused with `GuardError::NotARead` (`not_a_read`).
//! - `GraphqlCaps` ceilings must all be >= 1; depth, field count, and
//!   complexity (with `LIST_FACTOR = 10` subtree multiplication) are enforced
//!   deterministically after fragment expansion.
//! - Unknown or cyclic fragment spreads return `GuardError::BadFragment`
//!   (`bad_fragment`).
//! - Introspection fields (`__*`) are refused unless `allow_introspection` is
//!   true (`introspection_refused`).
//! - Denied fields return `GuardError::DeniedField` under
//!   `DisclosureProfile::DiscloseUnauthorized` and are pruned (with their
//!   subtrees excluded from cost) into `GuardReport::pruned` under
//!   `DisclosureProfile::LowDisclosure`.
//!
//! Coverage statement: covers `LIST_FACTOR`, `GraphqlCaps::INITIAL`,
//! `OperationKind`, `GqlField`, `GqlFragment`, `GqlDocument`, `FieldPolicy`,
//! `GuardReport`, `GuardError::{class}`, and `guard`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::graphql_guard::{
    FieldPolicy, GqlDocument, GqlField, GqlFragment, GraphqlCaps, GuardError, LIST_FACTOR,
    OperationKind, guard,
};
use id_core::graph::query::DisclosureProfile;

struct AllowAll;

impl FieldPolicy for AllowAll {
    fn may_read_field(&self, _path: &[&str]) -> bool {
        true
    }
}

struct DenySecret {
    profile: DisclosureProfile,
}

impl FieldPolicy for DenySecret {
    fn may_read_field(&self, path: &[&str]) -> bool {
        !path.contains(&"secret")
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.profile
    }
}

fn leaf(name: &str) -> GqlField {
    GqlField {
        name: name.to_owned(),
        list: false,
        children: Vec::new(),
        spreads: Vec::new(),
    }
}

#[test]
fn constants_mutations_zero_caps_and_introspection_table() {
    assert_eq!(LIST_FACTOR, 10);
    assert_eq!(GraphqlCaps::INITIAL.max_depth, 10);
    assert_eq!(GraphqlCaps::INITIAL.max_fields, 200);
    assert_eq!(GraphqlCaps::INITIAL.max_complexity, 1_000);
    assert!(!GraphqlCaps::INITIAL.allow_introspection);

    // Mutation refused with NotARead.
    let mutation = GqlDocument {
        kind: OperationKind::Mutation,
        fields: vec![leaf("update")],
        fragments: Vec::new(),
    };
    let mut_err = guard(&mutation, &AllowAll, &GraphqlCaps::INITIAL).unwrap_err();
    assert_eq!(mut_err, GuardError::NotARead);
    assert_eq!(mut_err.class(), "not_a_read");

    // Zero cap refused with LimitExceeded.
    let query = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![leaf("ping")],
        fragments: Vec::new(),
    };
    let zero_caps = GraphqlCaps {
        max_depth: 0,
        ..GraphqlCaps::INITIAL
    };
    let cap_err = guard(&query, &AllowAll, &zero_caps).unwrap_err();
    assert_eq!(cap_err.class(), "limit_exceeded");

    // Introspection refused by default, allowed when allow_introspection = true.
    let intro = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![leaf("__schema")],
        fragments: Vec::new(),
    };
    let intro_err = guard(&intro, &AllowAll, &GraphqlCaps::INITIAL).unwrap_err();
    assert_eq!(
        intro_err,
        GuardError::IntrospectionRefused("__schema".to_owned())
    );
    assert_eq!(intro_err.class(), "introspection_refused");

    let allow_intro = GraphqlCaps {
        allow_introspection: true,
        ..GraphqlCaps::INITIAL
    };
    let ok = guard(&intro, &AllowAll, &allow_intro).unwrap();
    assert_eq!(ok.depth, 1);
    assert_eq!(ok.fields, 1);
    assert_eq!(ok.complexity, 1);
}

#[test]
fn list_multiplier_depth_and_field_caps() {
    // List field "items" (cost 1) with 2 children (each cost 1 * LIST_FACTOR = 10) -> total 21.
    let doc = GqlDocument {
        kind: OperationKind::Subscription,
        fields: vec![GqlField {
            name: "items".to_owned(),
            list: true,
            children: vec![leaf("id"), leaf("title")],
            spreads: Vec::new(),
        }],
        fragments: Vec::new(),
    };
    let report = guard(&doc, &AllowAll, &GraphqlCaps::INITIAL).unwrap();
    assert_eq!(report.depth, 2);
    assert_eq!(report.fields, 3);
    assert_eq!(report.complexity, 1 + 2 * LIST_FACTOR);
    assert!(report.pruned.is_empty());

    // Depth cap of 1 refuses depth-2 document.
    let tight_depth = GraphqlCaps {
        max_depth: 1,
        ..GraphqlCaps::INITIAL
    };
    assert_eq!(
        guard(&doc, &AllowAll, &tight_depth).unwrap_err().class(),
        "limit_exceeded"
    );

    // Complexity cap of 20 refuses complexity 21.
    let tight_cost = GraphqlCaps {
        max_complexity: 20,
        ..GraphqlCaps::INITIAL
    };
    assert_eq!(
        guard(&doc, &AllowAll, &tight_cost).unwrap_err().class(),
        "limit_exceeded"
    );
}

#[test]
fn fragments_detect_missing_and_cycles_and_expand_valid_spreads() {
    // Valid fragment expansion.
    let valid = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "node".to_owned(),
            list: false,
            children: Vec::new(),
            spreads: vec!["NodeFields".to_owned()],
        }],
        fragments: vec![GqlFragment {
            name: "NodeFields".to_owned(),
            fields: vec![leaf("id"), leaf("kind")],
        }],
    };
    let rep = guard(&valid, &AllowAll, &GraphqlCaps::INITIAL).unwrap();
    assert_eq!(rep.depth, 2);
    assert_eq!(rep.fields, 3);
    assert_eq!(rep.complexity, 3);

    // Unknown fragment -> BadFragment.
    let missing = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "node".to_owned(),
            list: false,
            children: Vec::new(),
            spreads: vec!["NoSuchFrag".to_owned()],
        }],
        fragments: Vec::new(),
    };
    let miss_err = guard(&missing, &AllowAll, &GraphqlCaps::INITIAL).unwrap_err();
    assert_eq!(miss_err, GuardError::BadFragment("NoSuchFrag".to_owned()));
    assert_eq!(miss_err.class(), "bad_fragment");

    // Cyclic fragments A -> B -> A -> BadFragment.
    let cyclic = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "root".to_owned(),
            list: false,
            children: Vec::new(),
            spreads: vec!["A".to_owned()],
        }],
        fragments: vec![
            GqlFragment {
                name: "A".to_owned(),
                fields: vec![GqlField {
                    name: "x".to_owned(),
                    list: false,
                    children: Vec::new(),
                    spreads: vec!["B".to_owned()],
                }],
            },
            GqlFragment {
                name: "B".to_owned(),
                fields: vec![GqlField {
                    name: "y".to_owned(),
                    list: false,
                    children: Vec::new(),
                    spreads: vec!["A".to_owned()],
                }],
            },
        ],
    };
    let cyc_err = guard(&cyclic, &AllowAll, &GraphqlCaps::INITIAL).unwrap_err();
    assert_eq!(cyc_err, GuardError::BadFragment("A".to_owned()));
    assert_eq!(cyc_err.class(), "bad_fragment");
}

#[test]
fn disclosure_profiles_refuse_or_prune_denied_fields() {
    let doc = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "user".to_owned(),
            list: false,
            children: vec![
                leaf("name"),
                GqlField {
                    name: "secret".to_owned(),
                    list: true,
                    children: vec![leaf("token")],
                    spreads: Vec::new(),
                },
            ],
            spreads: Vec::new(),
        }],
        fragments: Vec::new(),
    };

    let disclose = DenySecret {
        profile: DisclosureProfile::DiscloseUnauthorized,
    };
    let err = guard(&doc, &disclose, &GraphqlCaps::INITIAL).unwrap_err();
    assert_eq!(err, GuardError::DeniedField("user.secret".to_owned()));
    assert_eq!(err.class(), "denied_field");

    let low = DenySecret {
        profile: DisclosureProfile::LowDisclosure,
    };
    let rep = guard(&doc, &low, &GraphqlCaps::INITIAL).unwrap();
    // Only user + user.name remain; secret subtree is pruned and contributes zero cost.
    assert_eq!(rep.depth, 2);
    assert_eq!(rep.fields, 2);
    assert_eq!(rep.complexity, 2);
    assert_eq!(rep.pruned, vec!["user.secret".to_owned()]);
}
