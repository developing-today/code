//! Wire-contract integration and property tests for `id_caps::preflight`
//! (`WANTS_PROTOCOL.md` / `preflight.rs` three-way and expression preflight).

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause};
use id_caps::preflight::{
    CompoundDisclosure, DeclaredSide, Disagreement, DisagreementKind, OfferedSide, ScannedSide,
    Side, negotiate_preflight, preflight, preflight_with_expr,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn disagreement_kind_blocking_classification_and_three_way_matrix() {
    assert!(!DisagreementKind::DeclaredNotScanned.is_blocking());
    assert!(DisagreementKind::ScannedExceedsDeclared.is_blocking());
    assert!(DisagreementKind::NotOffered.is_blocking());
    assert!(DisagreementKind::ComponentNotOffered.is_blocking());
    assert!(DisagreementKind::ScanUncertified.is_blocking());

    // Over-declared capability that is offered is non-blocking (DeclaredNotScanned only).
    let declared = DeclaredSide {
        capabilities: set(&["time.now", "chat.say"]),
        components: set(&["Screen"]),
    };
    let scanned = ScannedSide {
        capabilities: set(&["time.now"]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: set(&["time.now", "chat.say"]),
        components: set(&["Screen"]),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert_eq!(report.blocking().count(), 0);
    assert_eq!(
        report.disagreements,
        vec![Disagreement {
            subject: "chat.say".to_owned(),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        }]
    );

    // Unoffered capability present on both declared and scanned reports Side::Scanned once;
    // unoffered capability present only on declared reports Side::Declared.
    let declared2 = DeclaredSide {
        capabilities: set(&["cap.both", "cap.decl_only"]),
        components: BTreeSet::new(),
    };
    let scanned2 = ScannedSide {
        capabilities: set(&["cap.both"]),
        certified: true,
    };
    let offered2 = OfferedSide::default();
    let report2 = preflight(&declared2, &scanned2, &offered2);
    assert!(!report2.passes());
    assert!(report2.disagreements.contains(&Disagreement {
        subject: "cap.both".to_owned(),
        is_component: false,
        kind: DisagreementKind::NotOffered,
        present_on: Some(Side::Scanned),
    }));
    assert!(!report2.disagreements.contains(&Disagreement {
        subject: "cap.both".to_owned(),
        is_component: false,
        kind: DisagreementKind::NotOffered,
        present_on: Some(Side::Declared),
    }));
    assert!(report2.disagreements.contains(&Disagreement {
        subject: "cap.decl_only".to_owned(),
        is_component: false,
        kind: DisagreementKind::NotOffered,
        present_on: Some(Side::Declared),
    }));
}

#[test]
fn compound_disclosure_codes_messages_and_prospective_gating() {
    let scoped = CompoundDisclosure::ScopedFsPlusHttp;
    assert_eq!(scoped.code(), "compound.exfiltration.scoped_fs_plus_http");
    assert!(scoped.message().contains("fs.scoped"));
    assert!(scoped.message().contains("http.fetch"));

    let user_hosts = CompoundDisclosure::UserScopedFsPlusHttp {
        http_hosts: vec![
            "api.example.com:443".to_owned(),
            "cdn.example.com:443".to_owned(),
        ],
    };
    assert_eq!(user_hosts.code(), "compound.exfiltration.user_fs_plus_http");
    assert!(
        user_hosts
            .message()
            .contains("api.example.com:443, cdn.example.com:443")
    );

    let user_empty = CompoundDisclosure::UserScopedFsPlusHttp {
        http_hosts: Vec::new(),
    };
    assert!(
        user_empty
            .message()
            .contains("the destinations allowed by the effective HTTP grant")
    );

    // Offered fs.scoped + http.fetch emits ScopedFsPlusHttp without blocking.
    let declared = DeclaredSide {
        capabilities: set(&["fs.scoped", "http.fetch"]),
        components: BTreeSet::new(),
    };
    let scanned = ScannedSide {
        capabilities: set(&["fs.scoped", "http.fetch"]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: set(&["fs.scoped", "http.fetch"]),
        components: BTreeSet::new(),
    };
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert_eq!(
        report.disclosures,
        vec![CompoundDisclosure::ScopedFsPlusHttp]
    );

    // When http.fetch is not offered, prospective_caps excludes it so no disclosure fires.
    let offered_fs_only = OfferedSide {
        capabilities: set(&["fs.scoped"]),
        components: BTreeSet::new(),
    };
    let unoffered_report = preflight(&declared, &scanned, &offered_fs_only);
    assert!(!unoffered_report.passes());
    assert!(unoffered_report.disclosures.is_empty());
}

#[test]
fn preflight_with_expr_and_negotiate_preflight_fail_closed_matrix() {
    let doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("time.now"),
        optional: vec![OptionalClause {
            id: "opt-http".to_owned(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: Some("Offline mode.".to_owned()),
        }],
    };
    let host_time_only = CapOfferSet::from_names(["time.now"]);
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &host_time_only,
        client_offers: &host_time_only,
        user_denied: &denied,
        release_digest: "sha256:preflight-contract-v1",
    };

    // Certified scan reaching only granted required cap passes and negotiates a valid agreement.
    let ok_scan = ScannedSide {
        capabilities: set(&["time.now"]),
        certified: true,
    };
    let ok_report = preflight_with_expr(&doc, &ok_scan, &ctx);
    assert!(ok_report.passes());
    assert!(ok_report.scanned_exceeds_declared.is_empty());
    assert!(ok_report.scanned_not_granted.is_empty());

    let agreement = negotiate_preflight(
        "world-preflight",
        "web",
        &doc,
        &ok_scan,
        None,
        &ctx,
        Some([0x55; 32]),
        9,
    );
    assert!(agreement.is_ok());
    if let Ok(ag) = agreement {
        assert_eq!(ag.verify_integrity(), Ok(()));
        assert!(ag.granted.contains_key("time.now"));
        assert!(!ag.granted.contains_key("http.fetch"));
    }

    // Scan reaching declared-but-ungranted optional cap populates scanned_not_granted only.
    let opt_scan = ScannedSide {
        capabilities: set(&["time.now", "http.fetch"]),
        certified: true,
    };
    let opt_report = preflight_with_expr(&doc, &opt_scan, &ctx);
    assert!(!opt_report.passes());
    assert!(opt_report.scanned_exceeds_declared.is_empty());
    assert_eq!(opt_report.scanned_not_granted, set(&["http.fetch"]));

    let opt_refusal = negotiate_preflight(
        "world-preflight",
        "web",
        &doc,
        &opt_scan,
        None,
        &ctx,
        None,
        9,
    );
    assert!(matches!(
        opt_refusal,
        Err(ref refusal)
            if refusal.shortfall.is_none()
                && refusal.scanned_not_granted.contains("http.fetch")
                && refusal.scanned_exceeds_declared.is_empty()
    ));

    // Uncertified scan fails closed even when required expression is satisfied.
    let uncert_scan = ScannedSide {
        capabilities: set(&["time.now"]),
        certified: false,
    };
    let uncert_refusal = negotiate_preflight(
        "world-preflight",
        "web",
        &doc,
        &uncert_scan,
        None,
        &ctx,
        None,
        9,
    );
    assert!(matches!(
        uncert_refusal,
        Err(ref refusal) if refusal.scanned_uncertified
    ));

    // Unsatisfied required expression yields shortfall + remediations.
    let empty_offers = CapOfferSet::new();
    let unsat_ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest: "sha256:preflight-contract-v1",
    };
    let unsat_refusal = negotiate_preflight(
        "world-preflight",
        "web",
        &doc,
        &ok_scan,
        None,
        &unsat_ctx,
        None,
        9,
    );
    assert!(matches!(
        unsat_refusal,
        Err(ref refusal) if refusal.shortfall.is_some() && !refusal.remediations.is_empty()
    ));

    // Empty world_id fails closed with PreflightRefusal.
    let empty_id_refusal = negotiate_preflight("   ", "web", &doc, &ok_scan, None, &ctx, None, 9);
    assert!(empty_id_refusal.is_err());
}

fn arb_name_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z]{1,6}\\.[a-z]{1,6}", 0..5)
}

proptest! {
    #[test]
    fn prop_preflight_passes_iff_certified_and_subsets_hold(
        declared_caps in arb_name_set(),
        declared_comps in arb_name_set(),
        scanned_caps in arb_name_set(),
        certified in any::<bool>(),
        offered_caps in arb_name_set(),
        offered_comps in arb_name_set(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps.clone(),
            components: declared_comps.clone(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_caps.clone(),
            components: offered_comps.clone(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let expected_pass = certified
            && scanned_caps.is_subset(&declared_caps)
            && scanned_caps.is_subset(&offered_caps)
            && declared_caps.is_subset(&offered_caps)
            && declared_comps.is_subset(&offered_comps);

        prop_assert_eq!(report.passes(), expected_pass);
        prop_assert_eq!(report.passes(), report.blocking().count() == 0);
    }

    #[test]
    fn prop_preflight_disagreements_are_always_sorted_and_unique(
        declared_caps in arb_name_set(),
        declared_comps in arb_name_set(),
        scanned_caps in arb_name_set(),
        certified in any::<bool>(),
        offered_caps in arb_name_set(),
        offered_comps in arb_name_set(),
    ) {
        let report = preflight(
            &DeclaredSide {
                capabilities: declared_caps,
                components: declared_comps,
            },
            &ScannedSide {
                capabilities: scanned_caps,
                certified,
            },
            &OfferedSide {
                capabilities: offered_caps,
                components: offered_comps,
            },
        );
        for pair in report.disagreements.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
    }

    #[test]
    fn prop_compound_disclosure_never_blocks_passing_preflight(
        extra_caps in arb_name_set(),
    ) {
        let mut caps = extra_caps;
        caps.insert("fs.scoped".to_owned());
        caps.insert("http.fetch".to_owned());

        let report = preflight(
            &DeclaredSide {
                capabilities: caps.clone(),
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: caps.clone(),
                certified: true,
            },
            &OfferedSide {
                capabilities: caps,
                components: BTreeSet::new(),
            },
        );
        prop_assert!(report.passes());
        prop_assert_eq!(report.disclosures, vec![CompoundDisclosure::ScopedFsPlusHttp]);
    }
}
