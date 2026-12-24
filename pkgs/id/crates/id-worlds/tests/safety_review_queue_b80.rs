#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;

#[test]
fn rebuilds_queue_and_moves_closed_report_from_open_to_closed() {
    let reporter = SigningKey::from_bytes(&[43_u8; 32]);
    let moderator = SigningKey::from_bytes(&[44_u8; 32]);
    let outsider = SigningKey::from_bytes(&[45_u8; 32]);

    let mut scope = HostedScope::new();
    scope.host("w-q", &Records::default()).unwrap();
    let mut reports = ReportLog::new();
    let rep = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "w-q".to_owned(),
        },
        ReportReason::Impersonation,
        "Fake admin",
        5_000,
        &reporter,
    )
    .unwrap();
    let fact = reports.file(rep, &scope, 5_100, None).unwrap();

    let mods = Moderators::new([moderator.verifying_key()]);
    let mut closures = ClosureLog::new();
    let q_open = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default()).unwrap();
    assert_eq!(q_open.open().len(), 1);
    assert!(q_open.closed().is_empty());

    // Outsider cannot close.
    let bad_close = SignedClosure::sign(
        &fact.id,
        ClosureDecision::NoAction,
        "nope",
        5_200,
        &outsider,
    )
    .unwrap();
    assert!(matches!(
        closures.close(bad_close, &mods, &reports, 5_300, None),
        Err(QueueError::NotModerator(_))
    ));

    // Moderator closes the report.
    let good_close = SignedClosure::sign(
        &fact.id,
        ClosureDecision::Actioned,
        "Removed impersonator",
        5_400,
        &moderator,
    )
    .unwrap();
    closures
        .close(good_close.clone(), &mods, &reports, 5_500, None)
        .unwrap();
    assert!(matches!(
        closures.close(good_close, &mods, &reports, 5_600, None),
        Err(QueueError::AlreadyClosed(_))
    ));

    let q_after = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default()).unwrap();
    assert!(q_after.open().is_empty());
    assert_eq!(q_after.closed().len(), 1);
}
