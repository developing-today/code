#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{AppealLog, SignedAppeal};
use id_worlds::world_session::encode_hex;

#[test]
fn signed_appeal_verifies_and_empty_log_loads_cleanly() {
    let appellant = SigningKey::from_bytes(&[20; 32]);
    let expected_key = encode_hex(&appellant.verifying_key().to_bytes());
    let action_hash = "d".repeat(64);

    let signed = SignedAppeal::sign(
        &action_hash,
        "Context clarifies this was not spam.",
        1_795_000_000_000,
        &appellant,
    )
    .unwrap();

    let verified = signed.verify().unwrap();
    assert_eq!(verified.appellant, expected_key);
    assert_eq!(verified.action_hash, action_hash);
    assert_eq!(signed.id().len(), 64);

    let mut tampered = signed;
    tampered.signature = "0".repeat(128);
    assert!(tampered.verify().is_err());

    let dir = tempfile::tempdir().unwrap();
    let log = AppealLog::load(dir.path()).unwrap();
    assert!(log.is_empty());
    assert_eq!(log.len(), 0);
}
