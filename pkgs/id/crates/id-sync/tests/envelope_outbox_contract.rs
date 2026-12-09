#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{
    Finish, MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outcome, Outbox, Payload,
};

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn outbox_enqueue_retry_deliver_and_withdraw_persists() {
    assert!(MAX_ATTEMPTS > 0);
    assert!(MAX_FINISHED_ENTRIES > 0);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outbox.jsonl");

    let key = SigningKey::from_bytes(&[33u8; 32]);
    let sender = hex_encode(&key.verifying_key().to_bytes());
    let env1 = Envelope::signed(
        &key,
        EnvelopeKind::FriendRequest,
        &sender,
        "recipient-1",
        "world-a",
        None,
        1_000,
    )
    .unwrap();
    let env2 = Envelope::signed(
        &key,
        EnvelopeKind::FriendAccept,
        &sender,
        "recipient-2",
        "world-a",
        Some(&env1.id),
        2_000,
    )
    .unwrap();

    let id1 = Payload::Envelope(env1.clone()).key("target-1");
    let id2 = Payload::Envelope(env2.clone()).key("target-2");
    assert_eq!(id1, env1.id);

    let mut outbox = Outbox::open(&path).unwrap();
    outbox.enqueue("target-1", Payload::Envelope(env1)).unwrap();
    outbox.enqueue("target-2", Payload::Envelope(env2)).unwrap();
    assert_eq!(outbox.due(10_000).len(), 2);

    outbox
        .record(&id1, 10_000, Outcome::Retry("timeout".to_owned()))
        .unwrap();
    let e1 = outbox.entry(&id1).unwrap();
    assert_eq!(e1.attempts, 1);
    assert_eq!(e1.last_error.as_deref(), Some("timeout"));
    assert!(e1.finish.is_none());

    outbox.record(&id1, 200_000, Outcome::Delivered).unwrap();
    assert_eq!(outbox.entry(&id1).unwrap().finish, Some(Finish::Delivered));

    outbox.withdraw(&id2).unwrap();
    assert!(outbox.entry(&id2).is_none());

    // Reopening from disk preserves finished state and withdrawal.
    let reopened = Outbox::open(&path).unwrap();
    assert_eq!(
        reopened.entry(&id1).unwrap().finish,
        Some(Finish::Delivered)
    );
    assert!(reopened.entry(&id2).is_none());
}
