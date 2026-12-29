#![allow(clippy::unwrap_used, clippy::expect_used)]

// ABI scope: Rust host-side integration test verifying `ProgramIdentity`,
// `Admission`, and `TransparencyList` gallery admission rules in
// `id-worlds`. Exercises host Rust types only and invokes no Wasm32
// guest exports from `../../../examples/roc-world/ABI.md` (`plaza_*`),
// `../../../examples/roc-web-wasm/ABI.md` (`web_*`), or
// `../../../examples/roc-stdio/platform.roc`.

use std::collections::BTreeMap;
use std::str::FromStr;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, MAX_NOTE_BYTES,
    ReasonClass, TransparencyEntry, TransparencyList,
};

fn sample_identity(hash: &str) -> ProgramIdentity {
    ProgramIdentity {
        author: "aa".repeat(32),
        name: "demo".to_owned(),
        version: 1,
        content_hash: hash.to_owned(),
    }
}

#[test]
fn reason_class_and_posture_round_trip() {
    for class in ReasonClass::ALL {
        assert_eq!(ReasonClass::from_str(class.as_str()).unwrap(), class);
    }
    assert_eq!(
        AdmissionPosture::from_str(AdmissionPosture::Open.as_str()).unwrap(),
        AdmissionPosture::Open
    );
    assert_eq!(
        AdmissionPosture::from_str(AdmissionPosture::Reviewed.as_str()).unwrap(),
        AdmissionPosture::Reviewed
    );
}

#[test]
fn admission_open_and_reviewed_postures_and_transparency_paging() {
    let hash = "11".repeat(32);
    let mut open = Admission::with_config(AdmissionConfig::default());
    assert!(open.lists(&hash));
    assert!(!open.is_pending(&hash));

    let too_long = "x".repeat(MAX_NOTE_BYTES + 1);
    assert_eq!(
        open.remove(
            sample_identity(&hash),
            ReasonClass::Spam,
            100,
            Some(too_long),
            None
        ),
        Err(AdmissionError::Note)
    );

    let entry = open
        .remove(
            sample_identity(&hash),
            ReasonClass::Spam,
            100,
            Some("spam".to_owned()),
            None,
        )
        .unwrap();
    assert_eq!(entry.sequence, 1);
    assert!(entry.hides());
    assert!(!open.lists(&hash));

    let reinstated = open
        .reinstate(&hash, 200, Some("appealed".to_owned()), None)
        .unwrap();
    assert_eq!(reinstated.action, AdmissionAction::Reinstated);
    assert_eq!(reinstated.reverses, Some(1));
    assert!(open.lists(&hash));

    let list = TransparencyList::from_entries([entry, reinstated]).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list.page(0, 1).len(), 1);
    assert_eq!(list.page(1, 10).len(), 1);

    let reviewed = Admission::with_config(AdmissionConfig {
        posture: AdmissionPosture::Reviewed,
        response_hours: BTreeMap::new(),
        trusted_tombstone_keys: std::collections::BTreeSet::new(),
    });
    assert!(!reviewed.lists(&hash));
    assert!(reviewed.is_pending(&hash));
}
