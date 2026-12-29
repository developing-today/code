//! Integration contract tests for `id_store::location_index` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LOCATIONS_VIEW_KEY, LocationAssertion, LocationState, MAX_LABEL_BYTES,
    RECORD_VERSION, TOMBSTONE_DOMAIN, TombstoneKind,
};

#[test]
fn constants_and_enum_token_roundtrips() {
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(TOMBSTONE_DOMAIN, "id.location-tombstone/v1");
    assert_eq!(LOCATIONS_VIEW_KEY, "locations");
    assert_eq!(MAX_LABEL_BYTES, 256);

    for class in [
        AccessClass::Public,
        AccessClass::Scope,
        AccessClass::StoredUnverified,
    ] {
        assert_eq!(AccessClass::from_token(class.token()).unwrap(), class);
    }
    assert!(AccessClass::from_token("invalid-class").is_err());

    for state in [
        LocationState::Fresh,
        LocationState::Stale,
        LocationState::Deleted,
        LocationState::Unverified,
    ] {
        assert_eq!(LocationState::from_token(state.token()).unwrap(), state);
    }
    assert!(LocationState::from_token("invalid-state").is_err());

    for kind in [TombstoneKind::Delete, TombstoneKind::Stale] {
        assert_eq!(TombstoneKind::from_token(kind.token()).unwrap(), kind);
    }
    assert!(TombstoneKind::from_token("invalid-kind").is_err());
}

#[test]
fn location_assertion_value_roundtrip() {
    let assertion = LocationAssertion {
        content_id: ContentId::new(HashProfile::RawBlake3_256, [0x55u8; 32]),
        occurrence_ref: Some(String::from("occ-1")),
        source_version_ref: Some(String::from("v1")),
        locator: TypedLocator::parse_tagged("r2/acct/bucket/path/file.bin").unwrap(),
        namespace_id: String::from("ns-alpha"),
        tenant_scope: String::from("tenant-1"),
        observed_at: 1_700_000_000,
        access_class: AccessClass::Scope,
        signer: String::from("ingester-1"),
    };
    let val = assertion.to_value().unwrap();
    let decoded = LocationAssertion::from_value(&val).unwrap();
    assert_eq!(decoded, assertion);
}
