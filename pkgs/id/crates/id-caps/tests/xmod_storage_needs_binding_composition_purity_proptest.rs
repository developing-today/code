//! Cross-module property-based tests for `storage_needs`, `storage_binding`,
//! and `composition_purity` invariants in `id-caps`.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode, evaluate};
use id_caps::storage_binding::{
    StoragePlane, StoreBackend, StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{
    JournalOrdering, MAX_NEED_NAME_BYTES, NeedKind, StorageNeeds, storage_needs_from_app_toml,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn catalog_name_strategy() -> impl Strategy<Value = &'static str> {
    let names: Vec<&'static str> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect();
    proptest::sample::select(names)
}

proptest! {
    #[test]
    fn storage_needs_enum_roundtrips_and_toml_boundaries(
        kind_idx in 0..NeedKind::ALL.len(),
        ord_idx in 0..JournalOrdering::ALL.len(),
        bogus in "[A-Z][a-z0-9]{3,16}",
        over_len in 1usize..=24,
    ) {
        let kind = NeedKind::ALL[kind_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert!(NeedKind::parse(&bogus).is_none());

        let ord = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        prop_assert!(JournalOrdering::parse(&bogus).is_none());

        // Empty app.toml yields empty, ephemeral-only storage needs.
        let empty = storage_needs_from_app_toml("");
        prop_assert!(empty.is_ok());
        if let Ok(needs) = empty {
            prop_assert!(needs.is_empty());
            prop_assert!(needs.is_ephemeral_only());
        }

        // Non-table [storage] fails closed.
        prop_assert!(storage_needs_from_app_toml("storage = 42\n").is_err());

        // Over-length need names fail closed.
        let long_name = "a".repeat(MAX_NEED_NAME_BYTES + over_len);
        let toml_over = format!("[storage.needs.{long_name}]\nkind = \"session_scratch\"\n");
        prop_assert!(storage_needs_from_app_toml(&toml_over).is_err());
    }

    #[test]
    fn storage_binding_enum_roundtrips_empty_bind_and_dangling_store(
        backend_idx in 0..StoreBackend::ALL.len(),
        dur_idx in 0..StoreDurability::ALL.len(),
        bogus in "[A-Z][a-z0-9]{3,16}",
        need_name in "[a-z][a-z0-9_]{1,16}",
        missing_store in "[a-z][a-z0-9_]{1,16}",
    ) {
        let backend = StoreBackend::ALL[backend_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert!(StoreBackend::parse(&bogus).is_none());

        let dur = StoreDurability::ALL[dur_idx];
        prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        prop_assert!(StoreDurability::parse(&bogus).is_none());

        let empty_plane = storage_plane_from_toml("");
        prop_assert!(empty_plane.is_ok());
        if let Ok(plane) = empty_plane {
            let report = bind_storage_needs(&StorageNeeds::default(), &plane);
            prop_assert!(report.is_launch_ready(&StorageNeeds::default()));
            prop_assert_eq!(report.shortfall_count(), 0);
            prop_assert!(report.bound_store(&need_name).is_none());
        }

        // Binding a need to an undeclared store must fail closed.
        let dangling = format!("[storage.bindings]\n{need_name} = \"{missing_store}\"\n");
        prop_assert!(storage_plane_from_toml(&dangling).is_err());

        // Direct empty bind on default structs is always launch-ready.
        let direct = bind_storage_needs(&StorageNeeds::default(), &StoragePlane::default());
        prop_assert!(direct.is_launch_ready(&StorageNeeds::default()));
    }

    #[test]
    fn composition_purity_embed_isolation_and_integrate_union(
        parent_caps in proptest::collection::vec(catalog_name_strategy(), 0..=4),
        child_caps in proptest::collection::vec(catalog_name_strategy(), 0..=4),
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        let empty = CapabilityProfile::empty_pure();
        prop_assert!(empty.is_pure());
        prop_assert!(empty.certified);

        let p_set: BTreeSet<String> = parent_caps.iter().map(|s| (*s).to_owned()).collect();
        let c_set: BTreeSet<String> = child_caps.iter().map(|s| (*s).to_owned()).collect();
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &p_set);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &c_set);

        prop_assert!(parent.pure.is_disjoint(&parent.impure));
        prop_assert!(child.pure.is_disjoint(&child.impure));

        // Embed keeps sandboxes strictly isolated and forbids direct IPC.
        let embedded = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert_eq!(&embedded.parent_effective, &parent);
        prop_assert_eq!(&embedded.child_effective, &child);
        prop_assert!(embedded.unified.is_none());
        prop_assert!(!embedded.allow_direct_ipc);

        // Integrate merges profiles via upsert and permits direct IPC.
        let integrated = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        let expected_merged = parent.upsert(&child);
        prop_assert_eq!(integrated.unified.as_ref(), Some(&expected_merged));
        prop_assert_eq!(&integrated.parent_effective, &expected_merged);
        prop_assert_eq!(&integrated.child_effective, &expected_merged);
        prop_assert!(integrated.allow_direct_ipc);

        // Unregistered capability names fail closed into impure.
        let mut unknown_set = BTreeSet::new();
        unknown_set.insert(format!("unregistered.cap.{unknown_suffix}"));
        let unknown_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &unknown_set);
        prop_assert!(!unknown_profile.is_pure());
        prop_assert!(!unknown_profile.impure.is_empty());
    }
}
