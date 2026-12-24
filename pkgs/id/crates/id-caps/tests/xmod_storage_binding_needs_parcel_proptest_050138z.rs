//! Cross-module property-based tests for `storage_binding` × `storage_needs` × `parcel`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T05:01:38Z
//! - Run America/Chicago: 2026-12-23T23:01:38-06:00
//! - Seed: Gemini|2026-12-24T05:01:38Z|2026-12-23T23:01:38-06:00

use id_caps::parcel::{
    MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, WORLD_DOMAIN, account_key_valid, control_purpose,
    domain_ref, parcel_id_valid, room_id_valid,
};
use id_caps::storage_binding::{STORAGE_BINDING_SCHEMA, StoreBackend, StoreDurability};
use id_caps::storage_needs::{
    JournalOrdering, NeedKind, STORAGE_NEEDS_SCHEMA, StorageNeeds,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn parcel_and_room_id_validators_enforce_charset_and_length_bounds(
        valid_parcel in "[A-Za-z0-9._-]{1,64}",
        valid_room in "[A-Za-z0-9._-]{1,128}",
        invalid_char in ".*[/ :@#].*",
    ) {
        prop_assert!(parcel_id_valid(&valid_parcel));
        prop_assert!(room_id_valid(&valid_room));
        prop_assert!(!parcel_id_valid(&invalid_char));
        prop_assert!(!room_id_valid(&invalid_char));

        let dref = domain_ref(&valid_parcel);
        prop_assert_eq!(dref, format!("parcel:{valid_parcel}"));
        prop_assert_ne!(dref, WORLD_DOMAIN);
    }

    #[test]
    fn control_purpose_injectively_formats_world_and_parcel(
        world in "[A-Za-z0-9._-]{1,24}",
        parcel in "[A-Za-z0-9._-]{1,24}",
    ) {
        let purpose = control_purpose(&world, &parcel);
        prop_assert_eq!(purpose, format!("parcel:{world}:{parcel}"));
    }

    #[test]
    fn account_key_valid_requires_exactly_64_lowercase_hex_digits(
        hex64 in "[0-9a-f]{64}",
        upper_hex in "[0-9A-F]{64}",
        short_hex in "[0-9a-f]{0,63}",
    ) {
        prop_assert!(account_key_valid(&hex64));
        prop_assert!(!account_key_valid(&short_hex));
        if upper_hex.bytes().any(|b| b.is_ascii_uppercase()) {
            prop_assert!(!account_key_valid(&upper_hex));
        }
    }

    #[test]
    fn storage_enums_reject_unknown_wire_strings(bogus in "[A-Z]{1,16}") {
        prop_assert_eq!(StoreBackend::parse(&bogus), None);
        prop_assert_eq!(StoreDurability::parse(&bogus), None);
        prop_assert_eq!(NeedKind::parse(&bogus), None);
        prop_assert_eq!(JournalOrdering::parse(&bogus), None);
    }
}

#[test]
fn storage_enum_tables_round_trip_and_parcel_bounds_hold() {
    for backend in StoreBackend::ALL {
        assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
    }
    for durability in StoreDurability::ALL {
        assert_eq!(StoreDurability::parse(durability.as_str()), Some(durability));
    }
    for kind in NeedKind::ALL {
        assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
    }
    for ordering in JournalOrdering::ALL {
        assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
    }
    assert!(!parcel_id_valid(""));
    assert!(!room_id_valid(""));
    assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));
    assert!(!room_id_valid(&"a".repeat(MAX_ROOM_ID_BYTES + 1)));
    assert_eq!(STORAGE_BINDING_SCHEMA, "id.storage-binding/v1");
    assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");
    let empty_needs = StorageNeeds::default();
    assert!(empty_needs.is_empty());
    assert!(empty_needs.is_ephemeral_only());
}
