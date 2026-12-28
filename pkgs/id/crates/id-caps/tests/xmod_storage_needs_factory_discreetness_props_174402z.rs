#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `storage_needs` and `factory_discreetness` (`id-caps`, 174402z).
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::factory_discreetness::{
    DiscreetnessRefusal, SenseKeyRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::storage_needs::{
    LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, NeedSpec, STORAGE_NEEDS_SCHEMA,
    StorageNeedsError, JournalOrdering, storage_needs_from_app_toml,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel};
use proptest::prelude::*;

proptest! {
    #[test]
    fn storage_needs_kind_and_ordering_roundtrip(
        max_bytes in 1u64..=10_000_000u64,
        need_name in "[a-z][a-z0-9_]{0,15}",
        required in any::<bool>(),
    ) {
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(kind.to_string(), kind.as_str());
            prop_assert_eq!(kind.is_durable(), kind != NeedKind::EphemeralSessionScratch);
        }
        prop_assert_eq!(NeedKind::parse("unknown_kind"), None);

        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }
        prop_assert_eq!(JournalOrdering::parse("unordered"), None);
        prop_assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");

        // Ephemeral session scratch parses cleanly and marks is_ephemeral_only = true.
        let toml_src = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\nrequired = {required}\n"
        );
        let parsed = storage_needs_from_app_toml(&toml_src).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert!(parsed.is_ephemeral_only());
        let need = parsed.needs.get(&need_name).unwrap();
        prop_assert_eq!(need.required, required);
        prop_assert_eq!(need.spec.kind(), NeedKind::EphemeralSessionScratch);
        prop_assert_eq!(
            need.spec.clone(),
            NeedSpec::EphemeralSessionScratch { max_bytes }
        );
        let req_list: Vec<&str> = parsed.required().collect();
        prop_assert_eq!(req_list.contains(&need_name.as_str()), required);
    }

    #[test]
    fn storage_needs_blob_quota_and_location_field_rejections(
        need_name in "[a-z][a-z0-9_]{0,12}",
        total in 10u64..=1_000_000u64,
        obj_delta in 1u64..=10_000u64,
        loc_idx in 0usize..100usize,
    ) {
        // Valid blob_quota where max_object_bytes <= max_total_bytes.
        let valid_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {total}\naccess = \"private_world\"\nrange_read = true\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_toml).unwrap();
        prop_assert!(!parsed.is_ephemeral_only());
        prop_assert_eq!(
            parsed.needs.get(&need_name).unwrap().spec.kind(),
            NeedKind::BlobQuota
        );

        // Invalid blob_quota where max_object_bytes > max_total_bytes is rejected.
        let over_obj = total.saturating_add(obj_delta);
        let bad_obj_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {over_obj}\naccess = \"private_world\"\nrange_read = false\n"
        );
        // Over-object blob quotas are refused with the dedicated
        // ObjectExceedsTotal error (storage_needs.rs BlobQuota arm).
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_obj_toml),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: need_name.clone(),
            })
        );

        // Any location/backend field from LOCATION_FIELDS is rejected.
        let loc_field = LOCATION_FIELDS[loc_idx % LOCATION_FIELDS.len()];
        let loc_toml = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n{loc_field} = \"local\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&loc_toml),
            Err(StorageNeedsError::LocationField {
                need: need_name.clone(),
                field: loc_field.to_owned(),
            })
        );

        // Overlong need name is rejected.
        let long_name = "a".repeat(MAX_NEED_NAME_BYTES + 1);
        let long_toml = format!(
            "[storage.needs.{long_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&long_toml),
            Err(StorageNeedsError::InvalidName(long_name))
        );
    }

    #[test]
    fn factory_discreetness_uncertified_and_sense_key_projection_invariants(
        pure_cap in Just("chat.say".to_owned()),
        ambient_cap in "[a-z]{3,8}\\.read",
        bad_cap in "[a-z]{3,8}\\.write",
        bad_kind_idx in 0u8..3u8,
    ) {
        prop_assume!(pure_cap != ambient_cap && pure_cap != bad_cap && ambient_cap != bad_cap);

        // Public UsedCaps::new enforces analyzer sealing (#25003): certified=true is rejected.
        let entries = BTreeSet::from(["main.init".to_owned()]);
        let used_set = BTreeSet::from([pure_cap.clone()]);
        prop_assert!(
            UsedCaps::new(used_set.clone(), true, entries.clone(), false, BTreeSet::new()).is_err()
        );
        // Uncertified scan always fails verify_factory_discreetness with UncertifiedScan.
        let uncert = UsedCaps::new(used_set.clone(), false, entries, false, BTreeSet::new()).unwrap();
        prop_assert_eq!(
            verify_factory_discreetness(&uncert, &used_set),
            Err(DiscreetnessRefusal::UncertifiedScan)
        );

        // Sense-key projection admits pure + AmbientRead capabilities.
        let mut impurities = BTreeMap::new();
        impurities.insert(ambient_cap.clone(), ImpurityKind::AmbientRead);
        let ok_partition = PurityPartition {
            used_pure: BTreeSet::from([pure_cap.clone()]),
            used_impure: BTreeSet::from([ambient_cap.clone()]),
            impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        let proj = sense_key_projection(&ok_partition).unwrap();
        prop_assert!(proj.read_only.contains(&pure_cap));
        prop_assert!(proj.read_only.contains(&ambient_cap));
        prop_assert_eq!(proj.read_only.len(), 2);

        // Any non-AmbientRead impurity kind refuses the entire sense-key projection.
        let bad_kind = match bad_kind_idx {
            0 => ImpurityKind::ExternalIo,
            1 => ImpurityKind::StateWrite,
            _ => ImpurityKind::Unknown,
        };
        let mut bad_impurities = BTreeMap::new();
        bad_impurities.insert(bad_cap.clone(), bad_kind);
        let bad_partition = PurityPartition {
            used_pure: BTreeSet::from([pure_cap.clone()]),
            used_impure: BTreeSet::from([bad_cap.clone()]),
            impurities: bad_impurities,
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&bad_partition),
            Err(SenseKeyRefusal {
                capability: bad_cap.clone(),
                kind: bad_kind,
            })
        );

        // An impure capability missing from `impurities` fails closed as Unknown.
        let unmapped_partition = PurityPartition {
            used_pure: BTreeSet::new(),
            used_impure: BTreeSet::from([bad_cap.clone()]),
            impurities: BTreeMap::new(),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::UnscopedImpure,
        };
        prop_assert_eq!(
            sense_key_projection(&unmapped_partition),
            Err(SenseKeyRefusal {
                capability: bad_cap,
                kind: ImpurityKind::Unknown,
            })
        );
    }
}
