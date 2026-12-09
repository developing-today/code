#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::name_lens::{
    CURATION_DOMAIN, CURATION_RECORD_VERSION, LENS_VERSION, Lens, MAX_GROUP_ID_BYTES,
    PresenceEvidence,
};

#[test]
fn name_lens_metadata_and_presence_evidence() {
    assert!(!LENS_VERSION.is_empty());
    assert!(!CURATION_DOMAIN.is_empty());
    assert!(CURATION_RECORD_VERSION >= 1);
    assert!(MAX_GROUP_ID_BYTES >= 32);

    let lenses = [
        Lens::LocalOverrides,
        Lens::TotalPopularity,
        Lens::InteractionCohort,
        Lens::StandingCohort,
        Lens::AuthorityGroup("curators".to_owned()),
    ];
    for lens in &lenses {
        assert!(!lens.name().is_empty());
        assert_eq!(lens.version(), LENS_VERSION);
    }

    let digest = [0xABu8; 32];
    assert!(!PresenceEvidence::None.proves_present());
    assert!(PresenceEvidence::None.subject_digest().is_none());

    let unverified = PresenceEvidence::StoredUnverified(digest);
    assert!(!unverified.proves_present());
    assert_eq!(unverified.subject_digest(), Some(digest));

    let verified = PresenceEvidence::VerifiedPresent(digest);
    assert!(verified.proves_present());
    assert_eq!(verified.subject_digest(), Some(digest));
}
