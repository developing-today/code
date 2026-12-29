//! Pre-execution static GraphQL guard (#21451).
//!
//! ABI boundary note (Refs #20792, #20785): Host-side Rust integration tests
//! exercising `id_core::graph::graphql_guard` (`FieldPolicy`, `GqlDocument`,
//! `GraphqlCaps`, `GuardError`, `guard`). Exposes no `extern "C"` FFI symbols
//! or Wasm32 guest ABI shims; operates strictly above
//! `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::graphql_guard::{
    FieldPolicy, GqlDocument, GqlField, GqlFragment, GraphqlCaps, GuardError, OperationKind, guard,
};
use id_core::graph::query::DisclosureProfile;

struct Allow(Vec<String>, DisclosureProfile);
impl FieldPolicy for Allow {
    fn may_read_field(&self, path: &[&str]) -> bool {
        !self.0.iter().any(|denied| denied == &path.join("."))
    }
    fn disclosure_profile(&self) -> DisclosureProfile {
        self.1
    }
}

const fn allow_all() -> Allow {
    Allow(Vec::new(), DisclosureProfile::DiscloseUnauthorized)
}

fn field(name: &str, children: Vec<GqlField>) -> GqlField {
    GqlField {
        name: name.to_owned(),
        list: false,
        children,
        spreads: Vec::new(),
    }
}

const fn doc(fields: Vec<GqlField>) -> GqlDocument {
    GqlDocument {
        kind: OperationKind::Query,
        fields,
        fragments: Vec::new(),
    }
}

#[test]
fn a_plain_document_is_measured_and_accepted() {
    let document = doc(vec![field(
        "world",
        vec![
            field("name", vec![]),
            field("owner", vec![field("name", vec![])]),
        ],
    )]);
    let report = guard(&document, &allow_all(), &GraphqlCaps::INITIAL).unwrap();
    assert_eq!(report.fields, 4);
    assert_eq!(report.depth, 3);
    assert_eq!(report.complexity, 4);
    assert_eq!(report.pruned, Vec::<String>::new());
}

#[test]
fn list_fields_multiply_their_subtree() {
    let mut worlds = field("worlds", vec![field("name", vec![])]);
    worlds.list = true;
    let report = guard(
        &doc(vec![worlds.clone()]),
        &allow_all(),
        &GraphqlCaps::INITIAL,
    )
    .unwrap();
    // worlds itself costs 1; its child costs LIST_FACTOR.
    assert_eq!(report.complexity, 11);

    let tight = GraphqlCaps {
        max_complexity: 10,
        ..GraphqlCaps::INITIAL
    };
    assert_eq!(
        guard(&doc(vec![worlds]), &allow_all(), &tight)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );
}

#[test]
fn depth_and_field_ceilings_refuse() {
    let mut deep = field("leaf", vec![]);
    for _ in 0..12 {
        deep = field("nest", vec![deep]);
    }
    assert_eq!(
        guard(&doc(vec![deep]), &allow_all(), &GraphqlCaps::INITIAL)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );

    let wide: Vec<GqlField> = (0..201).map(|_| field("f", vec![])).collect();
    assert_eq!(
        guard(&doc(wide), &allow_all(), &GraphqlCaps::INITIAL)
            .unwrap_err()
            .class(),
        "limit_exceeded"
    );
}

#[test]
fn introspection_and_mutations_are_refused() {
    assert_eq!(
        guard(
            &doc(vec![field("__schema", vec![])]),
            &allow_all(),
            &GraphqlCaps::INITIAL
        )
        .unwrap_err(),
        GuardError::IntrospectionRefused("__schema".to_owned())
    );
    let mut mutation = doc(vec![field("rename", vec![])]);
    mutation.kind = OperationKind::Mutation;
    assert_eq!(
        guard(&mutation, &allow_all(), &GraphqlCaps::INITIAL).unwrap_err(),
        GuardError::NotARead
    );
    let subscriptions_ok = GqlDocument {
        kind: OperationKind::Subscription,
        ..doc(vec![field("deltas", vec![])])
    };
    assert!(guard(&subscriptions_ok, &allow_all(), &GraphqlCaps::INITIAL).is_ok());
}

#[test]
fn denied_fields_refuse_or_prune_by_profile() {
    let document = doc(vec![field(
        "world",
        vec![
            field("name", vec![]),
            field("secret", vec![field("key", vec![])]),
        ],
    )]);
    let denying = Allow(
        vec!["world.secret".to_owned()],
        DisclosureProfile::DiscloseUnauthorized,
    );
    assert_eq!(
        guard(&document, &denying, &GraphqlCaps::INITIAL).unwrap_err(),
        GuardError::DeniedField("world.secret".to_owned())
    );

    let quiet = Allow(
        vec!["world.secret".to_owned()],
        DisclosureProfile::LowDisclosure,
    );
    let report = guard(&document, &quiet, &GraphqlCaps::INITIAL).unwrap();
    assert_eq!(report.pruned, ["world.secret"]);
    // The pruned subtree (secret + key) is neither counted nor charged.
    assert_eq!(report.fields, 2);
    assert_eq!(report.complexity, 2);
}

#[test]
fn fragments_expand_and_cycles_are_refused() {
    let mut spread = field("world", vec![]);
    spread.spreads = vec!["Names".to_owned()];
    let mut document = doc(vec![spread]);
    document.fragments = vec![GqlFragment {
        name: "Names".to_owned(),
        fields: vec![field("name", vec![])],
    }];
    let report = guard(&document, &allow_all(), &GraphqlCaps::INITIAL).unwrap();
    assert_eq!(report.fields, 2);

    let mut cyclic_host = field("world", vec![]);
    cyclic_host.spreads = vec!["Loop".to_owned()];
    let mut inner = field("again", vec![]);
    inner.spreads = vec!["Loop".to_owned()];
    let mut cyclic = doc(vec![cyclic_host]);
    cyclic.fragments = vec![GqlFragment {
        name: "Loop".to_owned(),
        fields: vec![inner],
    }];
    assert_eq!(
        guard(&cyclic, &allow_all(), &GraphqlCaps::INITIAL)
            .unwrap_err()
            .class(),
        "bad_fragment"
    );

    let mut missing_host = field("world", vec![]);
    missing_host.spreads = vec!["Nope".to_owned()];
    assert_eq!(
        guard(
            &doc(vec![missing_host]),
            &allow_all(),
            &GraphqlCaps::INITIAL
        )
        .unwrap_err()
        .class(),
        "bad_fragment"
    );
}
