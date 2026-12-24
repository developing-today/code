#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport, intake,
};
use id_worlds::world::Records;

#[test]
fn safety_report_intake_and_persistent_log_roundtrip() {
    assert_eq!(ReportReason::from_str("spam").unwrap(), ReportReason::Spam);
    assert_eq!(ReportReason::Abuse.as_str(), "abuse");

    let reporter = SigningKey::from_bytes(&[22; 32]);
    let now = 1_795_000_000_000;

    let mut scope = HostedScope::new();
    scope.host("plaza", &Records::new()).unwrap();

    let signed = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "plaza".to_owned(),
        },
        ReportReason::Spam,
        "Repeated unsolicited links",
        now - 1_000,
        &reporter,
    )
    .unwrap();

    let checked = intake(&signed, &scope, now).unwrap();
    assert_eq!(checked.reason, ReportReason::Spam);

    let dir = tempfile::tempdir().unwrap();
    let mut log = ReportLog::new();
    let fact = log
        .file(signed.clone(), &scope, now, Some(dir.path()))
        .unwrap();
    assert_eq!(fact.sequence, 1);
    assert_eq!(log.len(), 1);
    assert!(log.get(&signed.id()).is_some());

    let reloaded = ReportLog::load(dir.path()).unwrap();
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded.facts()[0].id, fact.id);
}
