#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Defensive offline-replay verification guards for `id_core::append_list`.
//!
//! Covers validation precedence (`HashMismatch` -> `BadSignature` ->
//! `NotOpened`), idempotent replay returning `AlreadyAppended` without
//! advancing sequence numbers, and isolation of unapproved pending submissions
//! from `read()`.

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::append_list::{
    AppendListServer, AttributeConfig, ContentHash, Refusal, SubmitOutcome,
};

#[test]
fn validation_precedence_and_closed_attribute_rejection_hold() {
    let owner = SigningKey::from_bytes(&[0x01; 32]);
    let other = SigningKey::from_bytes(&[0x02; 32]);
    let mut server = AppendListServer::new();

    server
        .create_append_list(
            "user/notes",
            owner.verifying_key(),
            &AttributeConfig::default(),
        )
        .expect("create succeeds");
    server
        .declare_other_attribute("user/scalar")
        .expect("declare other succeeds");

    let obj = b"hello-append-list";
    let hash = ContentHash::of(obj);
    let wrong_hash = ContentHash::of(b"different-bytes");
    let sig_valid = owner.sign(&hash.0);
    let sig_wrong_key = other.sign(&hash.0);

    // 1. Hash mismatch wins even on an unopened attribute.
    assert_eq!(
        server.submit(
            "user/notes",
            obj,
            &wrong_hash,
            &owner.verifying_key(),
            &sig_valid
        ),
        Err(Refusal::HashMismatch)
    );

    // 2. Bad signature wins before attribute lookup / open check.
    assert_eq!(
        server.submit(
            "user/notes",
            obj,
            &hash,
            &owner.verifying_key(),
            &sig_wrong_key
        ),
        Err(Refusal::BadSignature)
    );

    // 3. Non-append-list attribute fails closed with NotAnAppendList.
    assert_eq!(
        server.submit(
            "user/scalar",
            obj,
            &hash,
            &owner.verifying_key(),
            &sig_valid
        ),
        Err(Refusal::NotAnAppendList)
    );

    // 4. Unopened append-list refuses with NotOpened.
    assert_eq!(
        server.submit("user/notes", obj, &hash, &owner.verifying_key(), &sig_valid),
        Err(Refusal::NotOpened)
    );
}

#[test]
fn idempotent_replay_preserves_sequence_and_pending_submissions_stay_hidden_from_read() {
    let owner = SigningKey::from_bytes(&[0x11; 32]);
    let outsider = SigningKey::from_bytes(&[0x22; 32]);
    let mut server = AppendListServer::new();

    server
        .create_append_list(
            "user/log",
            owner.verifying_key(),
            &AttributeConfig::default(),
        )
        .expect("create succeeds");
    server
        .open("user/log", &owner.verifying_key())
        .expect("owner opens attribute");

    let member_obj = b"member-entry-1";
    let member_hash = ContentHash::of(member_obj);
    let member_sig = owner.sign(&member_hash.0);

    let first = server
        .submit(
            "user/log",
            member_obj,
            &member_hash,
            &owner.verifying_key(),
            &member_sig,
        )
        .expect("member appends");
    assert_eq!(first, SubmitOutcome::Appended(0));

    // Close the attribute; replaying the exact same submission must still return AlreadyAppended(0).
    server
        .close("user/log", &owner.verifying_key())
        .expect("owner closes attribute");
    let replay = server
        .submit(
            "user/log",
            member_obj,
            &member_hash,
            &owner.verifying_key(),
            &member_sig,
        )
        .expect("idempotent replay succeeds even when closed");
    assert_eq!(replay, SubmitOutcome::AlreadyAppended(0));

    // Reopen and submit as an outsider: queued as Pending and invisible to read().
    server
        .open("user/log", &owner.verifying_key())
        .expect("owner reopens attribute");
    let ext_obj = b"outsider-entry";
    let ext_hash = ContentHash::of(ext_obj);
    let ext_sig = outsider.sign(&ext_hash.0);
    let pending_outcome = server
        .submit(
            "user/log",
            ext_obj,
            &ext_hash,
            &outsider.verifying_key(),
            &ext_sig,
        )
        .expect("outsider queued");
    assert!(matches!(pending_outcome, SubmitOutcome::Pending(_)));

    let entries = server.read("user/log", None, None).expect("read succeeds");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].seq, 0);
    assert_eq!(entries[0].hash, member_hash);
}
