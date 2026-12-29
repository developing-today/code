#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, MAX_FUTURE_SKEW_MS, ReportError, ReportLog, ReportReason, ReportTarget,
    SignedReport, intake,
};
use id_worlds::world::Records;

#[test]
fn accepts_in_scope_report_and_refuses_out_of_scope_or_future() {
    let reporter = SigningKey::from_bytes(&[42_u8; 32]);
    let mut scope = HostedScope::new();
    scope.host("w-hosted", &Records::default()).unwrap();

    let signed = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "w-hosted".to_owned(),
        },
        ReportReason::Spam,
        "Repeated unsolicited links",
        10_000,
        &reporter,
    )
    .unwrap();
    let checked = intake(&signed, &scope, 10_500).unwrap();
    assert_eq!(checked.reason, ReportReason::Spam);
    assert_eq!(checked.reason.as_str(), "spam");

    let mut log = ReportLog::new();
    let fact = log.file(signed.clone(), &scope, 10_500, None).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(
        log.get(&fact.id).unwrap().report().unwrap().reason,
        ReportReason::Spam
    );

    // Future-dated report beyond skew cap is refused.
    let future = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "w-hosted".to_owned(),
        },
        ReportReason::Abuse,
        "Future timestamp",
        10_000 + MAX_FUTURE_SKEW_MS + 1000,
        &reporter,
    )
    .unwrap();
    assert!(matches!(
        intake(&future, &scope, 10_000),
        Err(ReportError::FromTheFuture { .. })
    ));

    // Unhosted world is out of scope.
    let out = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "w-other".to_owned(),
        },
        ReportReason::Other,
        "Not hosted here",
        10_000,
        &reporter,
    )
    .unwrap();
    assert!(matches!(
        intake(&out, &scope, 10_000),
        Err(ReportError::OutOfScope(_))
    ));
}
