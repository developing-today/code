#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_directory::seitan::accept::sign;
use id_directory::seitan::admit::{Admitted, Invite, Reject};
use id_directory::seitan::token::Token;

#[test]
fn admit_succeeds_once_then_rejects_replay() {
    let token = Token::parse("aaaaaa+ddddddddddd").unwrap();
    let mut inv = Invite::create(&token, 1_000, 100_000).unwrap();
    assert!(inv.admitted().is_none());

    let proof = sign(&token, "user-1", 3, 50_000).unwrap();
    let admitted = inv.admit(&proof, 50_500, Duration::from_secs(60)).unwrap();
    assert_eq!(
        admitted,
        Admitted {
            uid: "user-1".to_owned(),
            eldest_seqno: 3,
        }
    );
    assert_eq!(inv.admitted(), Some(&admitted));

    let replay = inv.admit(&proof, 50_600, Duration::from_secs(60));
    assert_eq!(replay, Err(Reject::Used));
}

#[test]
fn admit_rejects_revoked_expired_stale_future_and_wrong_invite() {
    let token = Token::parse("aaaaaa+eeeeeeeeeee").unwrap();
    let other = Token::parse("ffffff+eeeeeeeeeee").unwrap();
    let window = Duration::from_secs(30);

    let mut inv = Invite::create(&token, 1_000, 100_000).unwrap();
    let wrong_proof = sign(&other, "u", 1, 50_000).unwrap();
    assert_eq!(
        inv.admit(&wrong_proof, 50_000, window),
        Err(Reject::UnknownInvite)
    );

    // Stale is measured from the invite's own creation, not the wall clock
    // (seitan::admit N23: created - window <= ctime). Against an invite
    // created at 100_000, a proof signed at 10_000 is more than the 30s
    // window before creation.
    let mut inv_stale = Invite::create(&token, 100_000, 200_000).unwrap();
    let stale_proof = sign(&token, "u", 1, 10_000).unwrap();
    assert!(matches!(
        inv_stale.admit(&stale_proof, 150_000, window),
        Err(Reject::Stale(_))
    ));

    let future_proof = sign(&token, "u", 1, 90_000).unwrap();
    assert!(matches!(
        inv.admit(&future_proof, 50_000, window),
        Err(Reject::FromFuture(_))
    ));

    let ok_proof = sign(&token, "u", 1, 100_000).unwrap();
    assert_eq!(inv.admit(&ok_proof, 100_001, window), Err(Reject::Expired));

    inv.revoke();
    let fresh = sign(&token, "u", 1, 50_000).unwrap();
    assert_eq!(inv.admit(&fresh, 50_000, window), Err(Reject::Revoked));
}
