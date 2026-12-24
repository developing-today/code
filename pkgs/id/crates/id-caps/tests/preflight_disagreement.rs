#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
};
use id_caps::preflight::{
    DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, negotiate_preflight, preflight,
    preflight_with_expr,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};

#[test]
fn three_way_preflight_distinguishes_blocking_and_non_blocking_disagreements() {
    let declared = DeclaredSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]),
        components: BTreeSet::from(["tls".to_owned()]),
    };
    // ScannedSide is plain data for the preflight API; the certified
    // bit is the scanner's attestation (a certified UsedCaps record
    // itself is analyzer-sealed, #25003).
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: true,
    };
    let offered = OfferedSide {
        capabilities: BTreeSet::from(["time.now".to_owned(), "records.read".to_owned()]),
        components: BTreeSet::from(["tls".to_owned()]),
    };

    // Declared-not-scanned is informational (non-blocking).
    let report = preflight(&declared, &scanned, &offered);
    assert!(report.passes());
    assert!(
        report
            .disagreements
            .iter()
            .any(|d| d.kind == DisagreementKind::DeclaredNotScanned && !d.kind.is_blocking())
    );

    // Uncertified scan is blocking.
    let uncertified = ScannedSide {
        capabilities: BTreeSet::from(["time.now".to_owned()]),
        certified: false,
    };
    let blocked = preflight(&declared, &uncertified, &offered);
    assert!(!blocked.passes());
    assert!(blocked.blocking().count() >= 1);
}

#[test]
fn expr_preflight_and_negotiate_preflight_produce_session_agreement() {
    let cap = default_ceiling_names().into_iter().next().unwrap();
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom(cap.clone()),
        optional: Vec::new(),
    };
    let scanned = ScannedSide {
        capabilities: BTreeSet::from([cap.clone()]),
        certified: true,
    };
    let offer = CapOfferSet::from_owned_names([cap]);
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offer,
        client_offers: &offer,
        user_denied: &denied,
        release_digest: "sha256:rel-1",
    };

    let rep = preflight_with_expr(&doc, &scanned, &ctx);
    assert!(rep.passes());

    let agreement = negotiate_preflight("arena", "desktop", &doc, &scanned, None, &ctx, None, 1)
        .unwrap();
    agreement.verify_integrity().unwrap();
}
