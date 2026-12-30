#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;

#[test]
fn meta_client_expect_ok_maps_error_and_passes_success() {
    assert!(MAX_RESPONSE_BYTES >= 1024 * 1024);
    assert!(META_RESPONSE_TIMEOUT.as_secs() > 0);

    let ok = expect_ok(MetaResponse::Put { success: true }).unwrap();
    assert!(matches!(ok, MetaResponse::Put { success: true }));

    let err = expect_ok(MetaResponse::Error {
        message: "access denied".to_owned(),
    })
    .unwrap_err();
    assert!(err.to_string().contains("access denied"));
}
