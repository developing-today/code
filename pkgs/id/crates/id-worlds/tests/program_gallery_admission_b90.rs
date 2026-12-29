#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::str::FromStr;

use id_worlds::program_gallery_admission::{
    ADMISSION_FILE, APPROVED_FILE, Admission, AdmissionConfig, AdmissionPosture, MAX_NOTE_BYTES,
    MAX_TRANSPARENCY_PAGE, ReasonClass, TRANSPARENCY_FILE, TransparencyList,
};

#[test]
fn admission_constants_and_enum_roundtrips() {
    assert_eq!(MAX_NOTE_BYTES, 500);
    assert_eq!(MAX_TRANSPARENCY_PAGE, 500);
    assert_eq!(ADMISSION_FILE, "admission.json");
    assert_eq!(TRANSPARENCY_FILE, "transparency.jsonl");
    assert_eq!(APPROVED_FILE, "approved.json");

    assert_eq!(ReasonClass::ALL.len(), 4);
    for reason in ReasonClass::ALL {
        let parsed = ReasonClass::from_str(reason.as_str()).unwrap();
        assert_eq!(parsed, reason);
    }
    assert!(ReasonClass::from_str("unknown-reason").is_err());

    for posture in [AdmissionPosture::Open, AdmissionPosture::Reviewed] {
        let parsed = AdmissionPosture::from_str(posture.as_str()).unwrap();
        assert_eq!(parsed, posture);
    }
    assert!(AdmissionPosture::from_str("closed").is_err());
}

#[test]
fn open_vs_reviewed_posture_controls_listing_and_pending() {
    let open = Admission::with_config(AdmissionConfig {
        posture: AdmissionPosture::Open,
        response_hours: BTreeMap::new(),
        trusted_tombstone_keys: std::collections::BTreeSet::new(),
    });
    assert_eq!(open.config().posture, AdmissionPosture::Open);
    assert!(open.lists("hash-abc"));
    assert!(!open.is_pending("hash-abc"));

    let reviewed = Admission::with_config(AdmissionConfig {
        posture: AdmissionPosture::Reviewed,
        response_hours: BTreeMap::new(),
        trusted_tombstone_keys: std::collections::BTreeSet::new(),
    });
    assert_eq!(reviewed.config().posture, AdmissionPosture::Reviewed);
    assert!(!reviewed.lists("hash-abc"));
    assert!(reviewed.is_pending("hash-abc"));
}

#[test]
fn empty_transparency_list_reports_empty_and_no_hides() {
    let list = TransparencyList::from_entries(Vec::new()).unwrap();
    assert!(list.is_empty());
    assert_eq!(list.len(), 0);
    assert!(list.entries().is_empty());
    assert!(list.page(0, 10).is_empty());
    assert!(list.latest("hash-abc").is_none());
    assert!(!list.hides("hash-abc"));
}
