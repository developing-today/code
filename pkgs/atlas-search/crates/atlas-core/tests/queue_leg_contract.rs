//! Contract tests for `atlas_core::queue_leg`.

use atlas_core::queue_leg::{
    QUEUE_LEG_SOURCE_CLASS, QUEUE_LEG_SOURCE_ID, QUEUE_ROW_SCHEMA, QueueStream,
    queue_leg_source_registration, record_included,
};
use serde_json::json;

#[test]
fn queue_leg_registration_and_streams() {
    assert_eq!(QUEUE_LEG_SOURCE_CLASS, "reports");
    assert_eq!(QUEUE_LEG_SOURCE_ID, "fleet-queue");
    assert_eq!(QUEUE_ROW_SCHEMA, "atlas-fleet-queue/v1");

    let reg = queue_leg_source_registration();
    assert_eq!(reg.source_id, QUEUE_LEG_SOURCE_ID);
    assert!(record_included(&json!({"schema": QUEUE_ROW_SCHEMA})));
    assert!(!record_included(&json!({"schema": "other/v1"})));

    for stream in QueueStream::ALL {
        assert_eq!(QueueStream::parse(stream.as_str()), Some(stream));
    }
    assert_eq!(QueueStream::parse("leases"), None);
}
