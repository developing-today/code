#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_update::{
    MigrationProbe, RequiredCapabilities, UpdateDecision, check_line, decide_update, discover,
};
use id_worlds::world::InstallPolicy;

fn release(author: &SigningKey, name: &str, version: u64) -> ProgramBundle {
    let mut payload = b"\0asm\x01\0\0\0update-v".to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .unwrap()
}

#[test]
fn tracking_in_envelope_update_applies_while_pinned_requires_approval() {
    let alice = SigningKey::from_bytes(&[18; 32]);
    let v1 = release(&alice, "chess", 1);
    let v2 = release(&alice, "chess", 2);

    let mut installed = v1.provenance();
    installed.policy = InstallPolicy::Tracking;

    check_line(&installed, v2.manifest()).unwrap();

    let empty = BTreeSet::new();
    let caps = RequiredCapabilities {
        installed: &empty,
        candidate: &empty,
    };
    let decision = decide_update(&installed, v2.manifest(), caps, &MigrationProbe::Passed).unwrap();
    assert!(matches!(decision, UpdateDecision::Applies(_)));

    installed.policy = InstallPolicy::Pinned;
    let pinned_decision =
        decide_update(&installed, v2.manifest(), caps, &MigrationProbe::Passed).unwrap();
    assert!(matches!(
        pinned_decision,
        UpdateDecision::ApprovalRequired(_)
    ));

    let v2_rec = v2.record();
    let found = discover(&installed, [&v2_rec]);
    assert_eq!(found.candidates, vec![v2.identity()]);
    assert!(found.unverified.is_empty());
}
