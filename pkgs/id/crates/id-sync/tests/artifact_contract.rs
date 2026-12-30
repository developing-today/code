#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::artifact::{
    FILE, LEGACY_PROFILE, MAX_AFTER, MAX_DOCUMENT_BYTES, MAX_HOME_SERVERS, MAX_WORLD_ID_BYTES,
    PAGE_BYTES, PULL_ALPN, PUSH_ALPN, ProfileError, RecordProfile, is_friend_request_id,
    record_profile, signed_bytes,
};

#[test]
fn artifact_constants_and_signed_bytes_determinism() {
    assert!(!FILE.is_empty());
    assert!(!LEGACY_PROFILE.is_empty());
    assert!(!PUSH_ALPN.is_empty());
    assert!(!PULL_ALPN.is_empty());
    assert!(PAGE_BYTES > 0);
    assert!(MAX_HOME_SERVERS > 0);
    assert!(MAX_WORLD_ID_BYTES > 0);
    assert!(MAX_AFTER > 0);
    assert!(MAX_DOCUMENT_BYTES > 0);

    // Current signature: (author, seq, prev, kind, body, after) -> Result<Vec<u8>>.
    let body = serde_json::json!({"msg": "hello"});
    let a = signed_bytes("acct-1", 1, "", "test", &body, &[]).unwrap();
    let b = signed_bytes("acct-1", 1, "", "test", &body, &[]).unwrap();
    let c = signed_bytes("acct-1", 2, "", "test", &body, &[]).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn record_profile_classifies_json_empty_and_unrecognized() {
    assert_eq!(record_profile(b""), Err(ProfileError::Empty));
    assert_eq!(
        record_profile(br#"{"kind":"test"}"#),
        Ok(RecordProfile::LegacyArtifactJson)
    );
    assert!(matches!(
        record_profile(&[0xFF, 0xFE]),
        Err(ProfileError::Unrecognized(_))
    ));
    assert!(!is_friend_request_id(""));
}
