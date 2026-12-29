//! Defensive offline-replay verification guards for `id_core::graph::graphql_guard`.
//!
//! Covers mutation refusal (`NotARead`), cyclic and missing fragment rejection
//! (`BadFragment`), introspection blocking (`IntrospectionRefused`), list-factor
//! complexity ceiling enforcement (`LimitExceeded`), and `DiscloseUnauthorized`
//! vs `LowDisclosure` field-policy handling.
//!
//! ABI.md drift audit (2026-12-28T17:26:53Z, base 7df6d8aba4ec, Refs #20792, Refs #20785):
//! Pure Rust integration test suite exercising `pkgs/id/crates/id-core/src/graph/graphql_guard.rs`.
//! Contains zero `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `#[repr(C)]` FFI symbols;
//! no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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
fn mutations_and_introspection_are_refused_by_default() {
    let mutation = GqlDocument {
        kind: OperationKind::Mutation,
        fields: vec![leaf("updateNote")],
        fragments: Vec::new(),
    };
    assert_eq!(
        guard(&mutation, &AllowAll, &GraphqlCaps::INITIAL),
        Err(GuardError::NotARead)
    );

    let introspect = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![leaf("__schema")],
        fragments: Vec::new(),
    };
    let err = guard(&introspect, &AllowAll, &GraphqlCaps::INITIAL)
        .expect_err("introspection must be refused when allow_introspection is false");
    assert!(matches!(err, GuardError::IntrospectionRefused(_)));
    assert_eq!(err.class(), "introspection_refused");
}

#[test]
fn cyclic_and_unknown_fragment_spreads_fail_closed() {
    let cyclic = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "root".to_owned(),
            list: false,
            children: Vec::new(),
            spreads: vec!["LoopA".to_owned()],
        }],
        fragments: vec![
            GqlFragment {
                name: "LoopA".to_owned(),
                fields: vec![GqlField {
                    name: "step".to_owned(),
                    list: false,
                    children: Vec::new(),
                    spreads: vec!["LoopB".to_owned()],
                }],
            },
            GqlFragment {
                name: "LoopB".to_owned(),
                fields: vec![GqlField {
                    name: "back".to_owned(),
                    list: false,
                    children: Vec::new(),
                    spreads: vec!["LoopA".to_owned()],
                }],
            },
        ],
    };
    let cycle_err = guard(&cyclic, &AllowAll, &GraphqlCaps::INITIAL)
        .expect_err("cyclic fragment spreads must fail closed");
    assert!(matches!(cycle_err, GuardError::BadFragment(_)));

    let unknown = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "root".to_owned(),
            list: false,
            children: Vec::new(),
            spreads: vec!["NoSuchFragment".to_owned()],
        }],
        fragments: Vec::new(),
    };
    assert!(matches!(
        guard(&unknown, &AllowAll, &GraphqlCaps::INITIAL),
        Err(GuardError::BadFragment(_))
    ));
}

#[test]
fn list_multiplier_enforces_complexity_ceiling_and_disclosure_profiles_separate_denials() {
    let nested_lists = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![GqlField {
            name: "items".to_owned(),
            list: true,
            children: vec![GqlField {
                name: "children".to_owned(),
                list: true,
                children: vec![leaf("id")],
                spreads: Vec::new(),
            }],
            spreads: Vec::new(),
        }],
        fragments: Vec::new(),
    };
    let tight_caps = GraphqlCaps {
        max_depth: 5,
        max_fields: 20,
        max_complexity: LIST_FACTOR * 2,
        allow_introspection: false,
    };
    assert!(
        matches!(
            guard(&nested_lists, &AllowAll, &tight_caps),
            Err(GuardError::LimitExceeded(_))
        ),
        "nested list fields must trigger complexity limit enforcement"
    );

    let with_secret = GqlDocument {
        kind: OperationKind::Query,
        fields: vec![leaf("publicName"), leaf("secret")],
        fragments: Vec::new(),
    };
    let disclose = DenySecret {
        profile: DisclosureProfile::DiscloseUnauthorized,
    };
    assert!(matches!(
        guard(&with_secret, &disclose, &GraphqlCaps::INITIAL),
        Err(GuardError::DeniedField(_))
    ));

    let low_disclosure = DenySecret {
        profile: DisclosureProfile::LowDisclosure,
    };
    let report = guard(&with_secret, &low_disclosure, &GraphqlCaps::INITIAL)
        .expect("low disclosure must prune denied fields instead of failing");
    assert_eq!(report.fields, 1);
    assert_eq!(report.pruned, vec!["secret".to_owned()]);
}
