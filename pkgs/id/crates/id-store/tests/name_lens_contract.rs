#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::name_lens::{
    CURATION_DOMAIN, CURATION_RECORD_VERSION, LENS_VERSION, Lens, MAX_GROUP_ID_BYTES,
    PresenceEvidence,
};

#[test]
fn name_lens_metadata_and_presence_evidence() {
    assert!(LENS_VERSION >= 1);
    assert!(!CURATION_DOMAIN.is_empty());
    assert!(CURATION_RECORD_VERSION >= 1);
    assert!(MAX_GROUP_ID_BYTES >= 32);

    let lenses = [
        Lens::LocalOverrides,
        Lens::TotalPopularity,
        Lens::InteractionCohort {
            cohort: std::collections::BTreeSet::new(),
        },
        Lens::StandingCohort {
            accepted_issuers: std::collections::BTreeSet::new(),
        },
        Lens::AuthorityGroup {
            group_id: "curators".to_owned(),
        },
    ];
    for lens in &lenses {
        assert!(!lens.name().is_empty());
        assert_eq!(lens.version(), LENS_VERSION);
    }

    let digest = [0xABu8; 32];
    assert!(!PresenceEvidence::None.proves_present());
    assert!(PresenceEvidence::None.subject_digest().is_none());

    let unverified = PresenceEvidence::StoredUnverified {
        subject_digest: digest,
        observed_at: 0,
        location: String::new(),
    };
    assert!(!unverified.proves_present());
    assert_eq!(unverified.subject_digest(), Some(&digest));

    let verified = PresenceEvidence::VerifiedPresent {
        subject_digest: digest,
        responder: String::new(),
        responder_key: [0u8; 32],
        scope: String::new(),
        epoch: 0,
        observed_at: 0,
    };
    assert!(verified.proves_present());
    assert_eq!(verified.subject_digest(), Some(&digest));
}
