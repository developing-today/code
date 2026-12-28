//! Spec-derived table-driven integration tests for `id_core::graph::app_kinds`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::app_kinds::{
    AppKindError, DeltaKind, GraphAppKind, WriteLevel, validate_subscription,
};

#[test]
fn registry_all_five_kinds_table_matches_specs() {
    assert_eq!(GraphAppKind::ALL.len(), 5);

    let cases: &[(GraphAppKind, &str, &str, u32, WriteLevel, &[&str])] = &[
        (
            GraphAppKind::LiveDashboard,
            "live-dashboard",
            "Live Dashboard",
            500,
            WriteLevel::ReadOnly,
            &["graph.read", "graph.subscribe"],
        ),
        (
            GraphAppKind::ExternalCreator,
            "external-creator",
            "External Creator",
            200,
            WriteLevel::AppendOnly,
            &["graph.read", "graph.subscribe", "graph.append"],
        ),
        (
            GraphAppKind::NamespaceCurator,
            "namespace-curator",
            "Namespace Curator",
            500,
            WriteLevel::GraphWrite,
            &[
                "graph.read",
                "graph.subscribe",
                "namespace.bind",
                "namespace.write",
            ],
        ),
        (
            GraphAppKind::ExternalBridge,
            "external-bridge",
            "External Bridge",
            200,
            WriteLevel::AppendOnly,
            &["graph.read", "graph.subscribe", "graph.append"],
        ),
        (
            GraphAppKind::TournamentGatherer,
            "l6-tournament-gatherer",
            "L6 Tournament Gatherer",
            1_000,
            WriteLevel::ReadOnly,
            &["graph.read", "graph.subscribe"],
        ),
    ];

    for (idx, &(kind, id, name, ceiling, write_level, caps)) in cases.iter().enumerate() {
        assert_eq!(GraphAppKind::ALL[idx], kind);
        let spec = kind.spec();
        assert_eq!(spec.kind, kind);
        assert_eq!(spec.id, id);
        assert_eq!(spec.name, name);
        assert_eq!(spec.subscription.initial_page_ceiling, ceiling);
        assert_eq!(spec.write_level, write_level);
        assert_eq!(spec.required_capabilities, caps);
        assert!(spec.subscription.ops.contains(&DeltaKind::Insert));
        assert!(spec.subscription.ops.contains(&DeltaKind::Update));
        assert!(spec.subscription.ops.contains(&DeltaKind::Retract));
    }
}

#[test]
fn from_id_lookup_table_roundtrips_and_rejects_unknown() {
    for kind in GraphAppKind::ALL {
        let id = kind.spec().id;
        assert_eq!(GraphAppKind::from_id(id), Some(kind));
    }

    let invalid = [
        "",
        "LIVE-DASHBOARD",
        "live_dashboard",
        "unknown-kind",
        "l6-tournament-gatherer ",
        " external-bridge",
    ];
    for id in invalid {
        assert_eq!(
            GraphAppKind::from_id(id),
            None,
            "unexpected match for {id:?}"
        );
    }
}

#[test]
fn validate_subscription_page_ceiling_boundaries() {
    let allow_all = |_: &str| true;
    let cases: &[(GraphAppKind, u32, u32, Option<u32>)] = &[
        (GraphAppKind::LiveDashboard, 1, 1_000, None),
        (GraphAppKind::LiveDashboard, 500, 1_000, None),
        (GraphAppKind::LiveDashboard, 501, 1_000, Some(500)),
        (GraphAppKind::LiveDashboard, 0, 1_000, Some(500)),
        (GraphAppKind::LiveDashboard, 100, 100, None),
        (GraphAppKind::LiveDashboard, 101, 100, Some(100)),
        (GraphAppKind::ExternalCreator, 200, 500, None),
        (GraphAppKind::ExternalCreator, 201, 500, Some(200)),
        (GraphAppKind::TournamentGatherer, 1_000, 2_000, None),
        (GraphAppKind::TournamentGatherer, 1_001, 2_000, Some(1_000)),
        (GraphAppKind::ExternalBridge, 1, 0, Some(0)),
    ];

    for &(kind, requested, op_ceiling, err_ceiling) in cases {
        let res = validate_subscription(kind, requested, op_ceiling, &allow_all);
        match err_ceiling {
            None => assert_eq!(res, Ok(kind.spec())),
            Some(ceiling) => {
                let err = res.unwrap_err();
                assert_eq!(err, AppKindError::PageOutOfRange { requested, ceiling });
                assert_eq!(err.class(), "page_out_of_range");
                assert!(err.to_string().contains(&requested.to_string()));
            }
        }
    }
}

#[test]
fn validate_subscription_capability_gates_and_precedence() {
    let curator = GraphAppKind::NamespaceCurator;
    for &missing in curator.spec().required_capabilities {
        let held = |cap: &str| cap != missing;
        let err = validate_subscription(curator, 10, 500, &held).unwrap_err();
        assert_eq!(err, AppKindError::MissingCapability(missing));
        assert_eq!(err.class(), "missing_capability");
        assert!(err.to_string().contains(missing));
    }

    // Page range check runs before capability checks.
    let deny_all = |_: &str| false;
    let err = validate_subscription(curator, 0, 500, &deny_all).unwrap_err();
    assert_eq!(
        err,
        AppKindError::PageOutOfRange {
            requested: 0,
            ceiling: 500,
        }
    );
}
