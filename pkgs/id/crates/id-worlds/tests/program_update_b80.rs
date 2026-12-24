#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export_with_changelog};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::InstallPolicy;

fn make_bundle(
    author: &SigningKey,
    name: &'static str,
    version: u64,
    payload: &[u8],
) -> id_worlds::program_bundle::ProgramBundle {
    export_with_changelog(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        None,
        author,
    )
    .unwrap()
}

#[test]
fn decides_clean_update_vs_capability_widening_and_discovers_candidates() {
    let author = SigningKey::from_bytes(&[31_u8; 32]);
    let v1 = make_bundle(&author, "tracker", 1, b"\0asm\x01\0\0\0 v1");
    let v2 = make_bundle(&author, "tracker", 2, b"\0asm\x01\0\0\0 v2");

    let mut installed = v1.provenance();
    installed.policy = InstallPolicy::Tracking;
    assert!(check_line(&installed, v2.manifest()).is_ok());

    let same_caps = BTreeSet::from(["chat.say".to_owned()]);
    let decision = decide_update(
        &installed,
        v2.manifest(),
        RequiredCapabilities {
            installed: &same_caps,
            candidate: &same_caps,
        },
        &MigrationProbe::Passed,
    )
    .unwrap();
    assert!(matches!(decision, UpdateDecision::Applies(_)));
    assert_eq!(decision.summary().changelog, NO_CHANGELOG);

    let wider_caps = BTreeSet::from(["chat.say".to_owned(), "net.fetch".to_owned()]);
    let widened = decide_update(
        &installed,
        v2.manifest(),
        RequiredCapabilities {
            installed: &same_caps,
            candidate: &wider_caps,
        },
        &MigrationProbe::Passed,
    )
    .unwrap();
    assert!(matches!(widened, UpdateDecision::ApprovalRequired(_)));
    assert!(matches!(
        &widened.summary().breaches[0],
        EnvelopeBreach::CapabilitiesWidened { .. }
    ));

    let v2_rec = v2.record();
    let disc = discover(&installed, [&v2_rec]);
    assert_eq!(disc.candidates, vec![v2.identity()]);
    assert!(disc.unverified.is_empty());

    let updated = updated_install_record(&installed, &v2);
    assert_eq!(updated.program, v2.identity());
    assert!(matches!(
        check_line(&updated, v1.manifest()),
        Err(UpdateRefusal::NotNewer { .. })
    ));
}
