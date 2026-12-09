#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::providers::{
    CLIENT_FILE_READ_PROVIDER, CLIENT_NOTIFY_PROVIDER, LocalBounds, MAX_AUDIT_ENTRIES,
    REFUSAL_NOT_GRANTED, REFUSAL_REVOKED,
};

#[test]
fn provider_constants_and_local_bounds_compose_minimum() {
    assert_eq!(CLIENT_FILE_READ_PROVIDER, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_PROVIDER, "client.notify");
    assert_eq!(REFUSAL_NOT_GRANTED, "provider_not_granted");
    assert_eq!(REFUSAL_REVOKED, "provider_revoked");
    assert_eq!(MAX_AUDIT_ENTRIES, 512);

    let composed = LocalBounds::DESIGN_DEFAULT.compose_minimum(LocalBounds::NOTIFY_DEFAULT);
    assert!(composed.max_result_bytes <= LocalBounds::DESIGN_DEFAULT.max_result_bytes);
    assert!(composed.max_result_bytes <= LocalBounds::NOTIFY_DEFAULT.max_result_bytes);
}
