#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION,
};

#[test]
fn empty_pure_profile_is_pure_and_certified() {
    let empty = CapabilityProfile::empty_pure();
    assert!(empty.is_pure());
    assert!(empty.certified);
    assert!(empty.all().is_empty());
    assert_eq!(ISOLATION_BOUNDARY_VIOLATION, "isolation_boundary_violation");
}

#[test]
fn upsert_merges_pure_impure_and_certification_flags() {
    let a = CapabilityProfile {
        pure: BTreeSet::from(["Screen".to_string()]),
        impure: BTreeSet::new(),
        certified: true,
    };
    let b = CapabilityProfile {
        pure: BTreeSet::from(["Ui".to_string()]),
        impure: BTreeSet::from(["chat.say".to_string()]),
        certified: true,
    };

    assert!(a.is_pure());
    assert!(!b.is_pure());

    let merged = a.upsert(&b);
    assert!(!merged.is_pure());
    assert!(merged.certified);
    assert_eq!(merged.all().len(), 3);
    assert!(merged.all().contains("Screen"));
    assert!(merged.all().contains("Ui"));
    assert!(merged.all().contains("chat.say"));
}

#[test]
fn uncertified_profile_is_never_pure_and_modes_distinguish() {
    let uncertified = CapabilityProfile {
        pure: BTreeSet::from(["Screen".to_string()]),
        impure: BTreeSet::new(),
        certified: false,
    };
    assert!(!uncertified.is_pure());
    assert!(
        !CapabilityProfile::empty_pure()
            .upsert(&uncertified)
            .certified
    );
    assert_ne!(CompositionMode::Embed, CompositionMode::Integrate);
}
