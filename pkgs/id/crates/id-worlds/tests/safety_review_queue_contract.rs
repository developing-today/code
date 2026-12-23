#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, ReportLog, ReportReason, ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueuePolicy, ReviewQueue, SignedClosure,
};
use id_worlds::world::Records;

#[test]
fn review_queue_moves_closed_report_from_open_to_closed() {
    let reporter = SigningKey::from_bytes(&[23; 32]);
    let moderator = SigningKey::from_bytes(&[24; 32]);
    let now = 1_795_000_000_000;

    let mut scope = HostedScope::new();
    scope.host("hall", &Records::new()).unwrap();

    let mut reports = ReportLog::new();
    let r = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "hall".to_owned(),
        },
        ReportReason::Abuse,
        "Harassment in chat",
        now - 2_000,
        &reporter,
    )
    .unwrap();
    let fact = reports.file(r, &scope, now - 1_000, None).unwrap();

    let mut closures = ClosureLog::new();
    let open_queue = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default()).unwrap();
    assert_eq!(open_queue.open().len(), 1);
    assert!(open_queue.closed().is_empty());

    let signed_closure = SignedClosure::sign(
        &fact.id,
        ClosureDecision::Actioned,
        "Participant revoked",
        now,
        &moderator,
    )
    .unwrap();
    let auth = Moderators::new([moderator.verifying_key()]);
    closures
        .close(signed_closure, &auth, &reports, now, None)
        .unwrap();

    let closed_queue = ReviewQueue::rebuild(&reports, &closures, &QueuePolicy::default()).unwrap();
    assert!(closed_queue.open().is_empty());
    assert_eq!(closed_queue.closed().len(), 1);
    assert_eq!(
        closed_queue.closed()[0].closure.as_ref().unwrap().decision,
        ClosureDecision::Actioned
    );
}
