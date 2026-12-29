//! The five graph-manipulating app kinds (#21458).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::app_kinds::{
    AppKindError, DeltaKind, GraphAppKind, WriteLevel, validate_subscription,
};

#[test]
fn the_registry_carries_exactly_the_five_kinds_with_distinct_ids() {
    let ids: BTreeSet<&str> = GraphAppKind::ALL.iter().map(|k| k.spec().id).collect();
    assert_eq!(
        ids,
        BTreeSet::from([
            "external-bridge",
            "external-creator",
            "l6-tournament-gatherer",
            "live-dashboard",
            "namespace-curator",
        ])
    );
    for kind in GraphAppKind::ALL {
        assert_eq!(GraphAppKind::from_id(kind.spec().id), Some(kind));
        assert_eq!(kind.spec().kind, kind);
    }
    assert_eq!(GraphAppKind::from_id("graph-editor"), None);
}

#[test]
fn every_kind_subscribes_to_the_full_delta_vocabulary() {
    for kind in GraphAppKind::ALL {
        let ops: BTreeSet<DeltaKind> = kind.spec().subscription.ops.iter().copied().collect();
        assert_eq!(
            ops,
            BTreeSet::from([DeltaKind::Insert, DeltaKind::Update, DeltaKind::Retract]),
            "{} must not drop a delta op",
            kind.spec().id
        );
        assert!(kind.spec().subscription.initial_page_ceiling > 0);
        assert!(
            kind.spec()
                .required_capabilities
                .contains(&"graph.subscribe")
        );
    }
}

#[test]
fn write_levels_match_what_each_kind_does() {
    assert_eq!(
        GraphAppKind::LiveDashboard.spec().write_level,
        WriteLevel::ReadOnly
    );
    assert_eq!(
        GraphAppKind::TournamentGatherer.spec().write_level,
        WriteLevel::ReadOnly
    );
    assert_eq!(
        GraphAppKind::ExternalCreator.spec().write_level,
        WriteLevel::AppendOnly
    );
    assert_eq!(
        GraphAppKind::ExternalBridge.spec().write_level,
        WriteLevel::AppendOnly
    );
    // Only the curator writes graph state, and it must hold the
    // namespace capabilities to do it.
    let curator = GraphAppKind::NamespaceCurator.spec();
    assert_eq!(curator.write_level, WriteLevel::GraphWrite);
    assert!(curator.required_capabilities.contains(&"namespace.write"));
    for kind in GraphAppKind::ALL {
        if kind.spec().write_level != WriteLevel::ReadOnly {
            assert!(
                kind.spec().required_capabilities.len() > 2,
                "{} writes, so it must declare more than read+subscribe",
                kind.spec().id
            );
        }
    }
}

#[test]
fn validation_applies_both_page_ceilings_and_capabilities() {
    let all_held = |_: &str| true;
    // The dashboard's own ceiling is 500; the operator's is lower here.
    let err = validate_subscription(GraphAppKind::LiveDashboard, 300, 250, &all_held).unwrap_err();
    assert_eq!(
        err,
        AppKindError::PageOutOfRange {
            requested: 300,
            ceiling: 250
        }
    );
    assert!(validate_subscription(GraphAppKind::LiveDashboard, 250, 250, &all_held).is_ok());
    assert_eq!(
        validate_subscription(GraphAppKind::LiveDashboard, 0, 250, &all_held)
            .unwrap_err()
            .class(),
        "page_out_of_range"
    );

    // Without graph.append the creator is refused, naming the gap.
    let no_append = |cap: &str| cap != "graph.append";
    assert_eq!(
        validate_subscription(GraphAppKind::ExternalCreator, 10, 1_000, &no_append).unwrap_err(),
        AppKindError::MissingCapability("graph.append")
    );
    // A read-only kind never asks for it.
    assert!(validate_subscription(GraphAppKind::TournamentGatherer, 10, 1_000, &no_append).is_ok());
}
