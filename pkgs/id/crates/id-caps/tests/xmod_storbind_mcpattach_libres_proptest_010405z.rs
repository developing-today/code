//! Cross-module property-based tests for `storage_binding`, `mcp_attach`,
//! and `library_resolution` (run `2026-12-25T01:04:05Z`, `Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest, PlatformRequirement};
use id_caps::library_resolution::{
    ImportRequest, ImportSource, ManifestRegistry, RegistryEntry, ResolutionRefusal, resolve_import,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StoragePlane, StorageStore, StoreBackend, StoreDurability,
    bind_storage_needs,
};
use id_caps::storage_needs::{NeedKind, NeedSpec, SharedScope, StorageNeed, StorageNeeds};
use proptest::prelude::*;

struct MapMcpResolver {
    map: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapMcpResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.map
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: format!("missing:{target}"),
            })
    }
}

#[derive(Default)]
struct MapManifestRegistry {
    manifests: HashMap<String, LibraryManifest>,
    deps: HashMap<String, Vec<String>>,
}

impl MapManifestRegistry {
    fn insert(&mut self, manifest: LibraryManifest, deps: Vec<String>) {
        let hash = manifest.hash.clone();
        self.deps.insert(hash.clone(), deps);
        self.manifests.insert(hash, manifest);
    }
}

impl ManifestRegistry for MapManifestRegistry {
    fn entry(&self, manifest_hash: &str) -> Option<RegistryEntry<'_>> {
        let manifest = self.manifests.get(manifest_hash)?;
        let dependencies = self.deps.get(manifest_hash).map_or(&[][..], Vec::as_slice);
        Some(RegistryEntry {
            manifest,
            dependencies,
        })
    }
}

fn make_manifest(name: &str, hash: &str, reqs: &[(&str, Option<u32>)]) -> LibraryManifest {
    LibraryManifest {
        name: name.to_string(),
        version: "1.0.0".to_string(),
        kind: LibraryKind::SourceLibrary,
        build_mode: BuildMode::CompileIn,
        hash: hash.to_string(),
        license: "MIT".to_string(),
        requirements: reqs
            .iter()
            .map(|(n, pin)| PlatformRequirement {
                name: (*n).to_string(),
                version_pin: *pin,
            })
            .collect(),
        subtypes: Vec::new(),
        attachments: Vec::new(),
        migrations: Vec::new(),
        source_url: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn store_backend_and_durability_round_trip_and_reject_unknown(
        backend_idx in 0usize..StoreBackend::ALL.len(),
        dur_idx in 0usize..StoreDurability::ALL.len(),
        unknown in "unknown_[a-z0-9_]{1,12}",
    ) {
        let backend = StoreBackend::ALL[backend_idx];
        let durability = StoreDurability::ALL[dur_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreDurability::parse(durability.as_str()), Some(durability));
        prop_assert_eq!(StoreBackend::parse(&unknown), None);
        prop_assert_eq!(StoreDurability::parse(&unknown), None);
    }

    #[test]
    fn storage_binding_capacity_conservation_and_shortfall_boundary(
        capacity in 1u64..100_000u64,
        first_bytes in 1u64..60_000u64,
        second_bytes in 1u64..60_000u64,
    ) {
        let mut kinds = BTreeSet::new();
        kinds.insert(NeedKind::KvScoped);
        let store = StorageStore {
            backend: StoreBackend::SqliteLitestream,
            kinds,
            max_bytes: Some(capacity),
            durability: StoreDurability::SyncLocal,
            range_read: false,
            atomic_batch: true,
            session_wipe: false,
            orderings: BTreeSet::new(),
        };

        let mut stores = BTreeMap::new();
        stores.insert("primary".to_string(), store);
        let mut bindings = BTreeMap::new();
        bindings.insert("a_kv".to_string(), "primary".to_string());
        bindings.insert("b_kv".to_string(), "primary".to_string());
        bindings.insert("orphan_need".to_string(), "primary".to_string());
        let plane = StoragePlane { stores, bindings };

        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "a_kv".to_string(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: first_bytes,
                    atomic_batch: true,
                },
                required: true,
            },
        );
        needs_map.insert(
            "b_kv".to_string(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: second_bytes,
                    atomic_batch: true,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };
        let report = bind_storage_needs(&needs, &plane);

        prop_assert_eq!(&report.orphan_bindings, &vec!["orphan_need".to_string()]);
        let a_fits = first_bytes <= capacity;
        let rem_after_a = if a_fits { capacity - first_bytes } else { capacity };
        let b_fits = second_bytes <= rem_after_a;

        prop_assert_eq!(report.is_launch_ready(&needs), a_fits && b_fits);
        if a_fits {
            prop_assert_eq!(report.bound_store("a_kv"), Some("primary"));
        } else {
            let outcome = report.outcomes.get("a_kv");
            let is_cap_exceeded = matches!(
                outcome,
                Some(BindingOutcome::Shortfall(list))
                    if list.iter().any(|s| matches!(
                        s,
                        Shortfall::CapacityExceeded { need_bytes, remaining_bytes, .. }
                            if *need_bytes == first_bytes && *remaining_bytes == capacity
                    ))
            );
            prop_assert!(is_cap_exceeded);
        }
        if !b_fits {
            let outcome = report.outcomes.get("b_kv");
            let is_cap_exceeded = matches!(
                outcome,
                Some(BindingOutcome::Shortfall(list))
                    if list.iter().any(|s| matches!(
                        s,
                        Shortfall::CapacityExceeded { need_bytes, remaining_bytes, .. }
                            if *need_bytes == second_bytes && *remaining_bytes == rem_after_a
                    ))
            );
            prop_assert!(is_cap_exceeded);
        }
    }

    #[test]
    fn mcp_attach_staged_promotion_and_removability_policy(
        target in "srv-[a-z0-9]{1,8}",
        endpoint in "https://mcp\\.example/[a-z0-9]{1,8}",
        removable_admin in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(AttachOrigin::AdminRuntime, removable_admin);
        prop_assert_eq!(policy.removable(AttachOrigin::AdminRuntime), removable_admin);

        let mut reg = McpAttachRegistry::new(policy);
        let mut map = BTreeMap::new();
        map.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
        );
        let resolver = MapMcpResolver { map };

        let r1 = reg.attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        prop_assert_eq!(r1.staged, vec![target.clone()]);
        prop_assert!(reg.has_staged());

        let snap1 = reg.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert!(!reg.has_staged());
        let attached = snap1.get(&target);
        prop_assert!(attached.is_some());
        if let Some(att) = attached {
            prop_assert_eq!(att.endpoint.as_str(), endpoint.as_str());
            prop_assert_eq!(att.origin, AttachOrigin::AdminRuntime);
        }

        // Re-attaching an already active target reports already_attached without staging.
        let r2 = reg.attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        prop_assert_eq!(r2.already_attached, vec![target.clone()]);
        prop_assert!(!reg.has_staged());

        let detach_res = reg.detach(&target);
        if removable_admin {
            prop_assert!(detach_res.is_ok());
            let snap2 = reg.begin_tick();
            prop_assert!(snap2.list_changed);
            prop_assert!(snap2.get(&target).is_none());
        } else {
            prop_assert!(matches!(detach_res, Err(McpDetachRefusal::NotRemovable { .. })), "expected McpDetachRefusal::NotRemovable");
        }
    }

    #[test]
    fn library_resolution_chain_closure_and_cycle_detection(
        depth in 1usize..5usize,
        cap_name in "cap\\.[a-z]{2,8}",
        pin in 1u32..10u32,
        inject_cycle in any::<bool>(),
    ) {
        let mut reg = MapManifestRegistry::default();
        for idx in 0..depth {
            let name = format!("lib_{idx}");
            let hash = format!("sha256:{idx:08x}");
            let mut deps = Vec::new();
            if idx + 1 < depth {
                deps.push(format!("sha256:{:08x}", idx + 1));
            } else if inject_cycle {
                deps.push(format!("sha256:{:08x}", 0usize));
            }
            let reqs: Vec<(&str, Option<u32>)> = if idx + 1 == depth {
                vec![(cap_name.as_str(), Some(pin))]
            } else {
                Vec::new()
            };
            reg.insert(make_manifest(&name, &hash, &reqs), deps);
        }

        let req = ImportRequest {
            importing_world: "world:alpha".to_string(),
            library_name: "lib_0".to_string(),
            library_version: "1.0.0".to_string(),
            manifest_hash: format!("sha256:{:08x}", 0usize),
            source: ImportSource::Registry,
        };
        let rec = resolve_import(&reg, &req, None);
        if inject_cycle {
            prop_assert!(!rec.is_resolved());
            prop_assert!(matches!(rec.refusal(), Some(ResolutionRefusal::Cycle { .. })), "expected ResolutionRefusal::Cycle");
        } else {
            prop_assert!(rec.is_resolved());
            prop_assert_eq!(rec.closure_len(), depth);
            prop_assert!(rec.requires(&cap_name));
            prop_assert_eq!(rec.pinned_version(&cap_name), Some(pin));
            prop_assert!(!rec.is_pure());
        }
    }
}
