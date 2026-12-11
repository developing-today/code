//! Contract tests for `atlas_core::pm_leg`.

use atlas_core::pm_leg::{
    PM_LEG_SOURCE_CLASS, PM_LEG_SOURCE_ID, PM_ROW_SCHEMA, PmPosition, PmSourceKind,
    pm_leg_source_registration, record_included,
};
use serde_json::json;

#[test]
fn pm_leg_registration_and_source_kinds() {
    assert_eq!(PM_LEG_SOURCE_CLASS, "reports");
    assert_eq!(PM_LEG_SOURCE_ID, "pm-stack");
    assert_eq!(PM_ROW_SCHEMA, "atlas-pm-stack/v1");

    let reg = pm_leg_source_registration();
    assert_eq!(reg.source_id, PM_LEG_SOURCE_ID);
    assert!(record_included(&json!({"schema": PM_ROW_SCHEMA})));
    assert!(!record_included(&json!({"schema": "other/v1"})));

    for kind in PmSourceKind::ALL {
        assert_eq!(PmSourceKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(PmSourceKind::parse("nope"), None);
}

#[test]
fn pm_position_encode_decode_and_ordering() {
    let p1 = PmPosition::Seq(10);
    let p2 = PmPosition::Seq(20);
    assert_eq!(PmPosition::decode(&p1.encode()), Some(p1.clone()));
    assert!(p2.is_after(&p1));
    assert!(!p1.is_after(&p2));

    let at = PmPosition::UpdatedAt("2026-12-09T00:00:00Z".to_string());
    assert_eq!(PmPosition::decode(&at.encode()), Some(at));

    let c = PmPosition::Commit("abc123".to_string());
    assert_eq!(PmPosition::decode(&c.encode()), Some(c));
    assert_eq!(PmPosition::decode("bad:1"), None);
}
