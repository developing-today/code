#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory};

fn key_hex(seed: u8) -> String {
    hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    )
}

#[test]
fn account_keys_emails_verification_and_friends() {
    let mut dir = Directory::new();
    let (cred_a, _) = dir.sign_up("Alice").unwrap();
    let alice = dir.account_for(&cred_a).unwrap();
    assert!(!dir.is_verified(&alice));

    // Only server can verify accounts or confirm emails.
    assert!(dir.verify_account(Actor::Account(&alice), &alice).is_err());
    dir.verify_account(Actor::Server, &alice).unwrap();
    assert!(dir.is_verified(&alice));

    let extra_key = key_hex(101);
    dir.add_key(Actor::Account(&alice), &alice, &extra_key)
        .unwrap();
    assert_eq!(
        dir.account_for_key(&extra_key).as_deref(),
        Some(alice.as_str())
    );
    dir.remove_key(Actor::Account(&alice), &alice, &extra_key)
        .unwrap();
    assert_eq!(dir.account_for_key(&extra_key), None);

    assert!(
        dir.confirm_email(Actor::Account(&alice), &alice, "a@example.com")
            .is_err()
    );
    dir.confirm_email(Actor::Server, &alice, "A@Example.com")
        .unwrap();
    assert_eq!(
        dir.account_for_email("a@example.com").as_deref(),
        Some(alice.as_str())
    );
    dir.remove_email(Actor::Account(&alice), &alice, "a@example.com")
        .unwrap();
    assert_eq!(dir.account_for_email("a@example.com"), None);

    let bob = key_hex(102);
    dir.sign_up_keyed(&bob, "Bob").unwrap();
    dir.request_friend_as(&alice, &bob).unwrap();
    let (incoming, outgoing) = dir.pending_for(&bob);
    assert_eq!(incoming, vec![alice.clone()]);
    assert!(outgoing.is_empty());

    dir.accept_friend_as(&bob, &alice).unwrap();
    assert!(dir.are_friends(&alice, &bob));
    assert_eq!(dir.friends_of(&alice), vec![bob.clone()]);

    dir.remove_friend_as(&alice, &bob).unwrap();
    assert!(!dir.are_friends(&alice, &bob));
}
