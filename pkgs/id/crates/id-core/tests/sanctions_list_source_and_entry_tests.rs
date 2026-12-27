#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};
use std::collections::BTreeSet;

fn sample_list(version: u64, effective_from: u64, entries: Vec<SanctionsEntry>) -> ListVersion {
    ListVersion {
        id: "op-list-b41".to_string(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator test fixture".to_string(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: "sig".to_string(),
    }
}

fn sample_boundary() -> SanctionsBoundary {
    SanctionsBoundary::new(
        "op-list-b41".to_string(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "contact compliance@example.org".to_string(),
    )
    .unwrap()
}
#[test]
fn list_source_entry_keys_and_json_roundtrip() {
    let shipped = ListSource::shipped();
    assert_eq!(
        shipped,
        ListSource::ShippedStartingPoint {
            label: ListSource::SHIPPED_LABEL.to_string(),
        }
    );

    let c = SanctionsEntry::Country { code: "CU".into() };
    let e = SanctionsEntry::Entity {
        native_id: "ENT-1".into(),
        names: BTreeSet::from(["Acme Corp".into()]),
    };
    let p = SanctionsEntry::Person {
        native_id: "PER-7".into(),
        names: BTreeSet::from(["Jane Doe".into()]),
        date_of_birth: Some("1980-01-01".into()),
    };

    assert_eq!(c.key(), "CU");
    assert!(c.names().is_none());
    assert_eq!(e.key(), "ENT-1");
    assert!(e.names().unwrap().contains("Acme Corp"));
    assert_eq!(p.key(), "PER-7");
    assert!(p.names().unwrap().contains("Jane Doe"));

    let lv = sample_list(3, 100, vec![c, e, p]);
    assert_eq!(lv.reference().id, "op-list-b41");
    assert_eq!(lv.reference().version, 3);
    assert_eq!(lv.entry("PER-7").unwrap().key(), "PER-7");
    assert!(lv.entry("NOPE").is_none());

    let json = serde_json::to_string(&lv).unwrap();
    let decoded: ListVersion = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, lv);
}
