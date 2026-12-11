#![cfg(feature = "queue-broker")]

use fleet_queue::turso_queue::ctx_scope::{current_id, enter, stamp, CTX_ID_DETAIL_KEY};
use serde_json::json;

#[test]
fn ctx_scope_nests_and_restores_on_drop() {
    assert_eq!(CTX_ID_DETAIL_KEY, "ctx_id");
    assert_eq!(current_id(), None);
    {
        let _outer = enter(Some("ctx-outer"));
        assert_eq!(current_id().as_deref(), Some("ctx-outer"));
        let stamped = stamp(&json!({"verb": "claim"}));
        assert_eq!(stamped[CTX_ID_DETAIL_KEY], "ctx-outer");
        {
            let _inner = enter(Some("ctx-inner"));
            assert_eq!(current_id().as_deref(), Some("ctx-inner"));
        }
        assert_eq!(current_id().as_deref(), Some("ctx-outer"));
    }
    assert_eq!(current_id(), None);
}
