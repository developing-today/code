//! Contract tests for `WANTS_PROTOCOL.md` section 4c: `ProviderManifest`
//! structural invariants (`ProviderKind`, `ArgumentSchema`, `ProviderBound`,
//! `RequiredScope`, `ProviderSide`, `side_contract_violation`, `cap_class`,
//! and `ProviderRegistry` lookup/ceiling parity).
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeSet;

use id_caps::cap_class::{self, CLASS_UNKNOWN};
use id_caps::world_caps::{
    ArgumentSchema, CLIENT_CATALOG_ENTRIES, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderManifest,
    ProviderRegistry, ProviderSide, RequiredScope, default_ceiling_from,
};
use proptest::prelude::*;

#[test]
fn every_catalog_manifest_satisfies_kind_schema_bounds_and_side_contracts() {
    let mut seen_names = BTreeSet::new();

    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        assert!(
            seen_names.insert(entry.name),
            "duplicate provider name '{}' in catalog",
            entry.name
        );
        assert!(
            entry.version >= 1,
            "provider '{}' must declare version >= 1",
            entry.name
        );
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "provider '{}' violated F13.7 side contract",
            entry.name
        );
        assert!(
            cap_class::cap_class(entry.class).is_some(),
            "provider '{}' carries unregistered cap_class '{}'",
            entry.name,
            entry.class
        );
        assert_eq!(
            PROVIDER_REGISTRY.get(entry.name),
            Some(entry),
            "PROVIDER_REGISTRY.get('{}') must return the exact catalog manifest",
            entry.name
        );

        match entry.kind {
            ProviderKind::Request => {
                let ArgumentSchema::JsonObject(args) = entry.argument_schema else {
                    assert_eq!(
                        entry.argument_schema,
                        ArgumentSchema::JsonObject(&[]),
                        "request provider '{}' must use ArgumentSchema::JsonObject",
                        entry.name
                    );
                    continue;
                };
                let mut arg_names = BTreeSet::new();
                for arg in args {
                    assert!(
                        !arg.name.is_empty(),
                        "request provider '{}' has empty argument name",
                        entry.name
                    );
                    assert!(
                        arg_names.insert(arg.name),
                        "request provider '{}' has duplicate argument '{}'",
                        entry.name,
                        arg.name
                    );
                }
            }
            ProviderKind::Subscription => {
                let ArgumentSchema::Subscription(spec) = entry.argument_schema else {
                    assert_eq!(
                        entry.argument_schema,
                        ArgumentSchema::Subscription(""),
                        "subscription provider '{}' must use ArgumentSchema::Subscription",
                        entry.name
                    );
                    continue;
                };
                assert!(
                    !spec.is_empty(),
                    "subscription provider '{}' has empty spec",
                    entry.name
                );
            }
            ProviderKind::Event | ProviderKind::PlatformModule => {
                assert_eq!(
                    entry.argument_schema,
                    ArgumentSchema::NotApplicable,
                    "event/platform-module provider '{}' must use ArgumentSchema::NotApplicable",
                    entry.name
                );
            }
        }

        for bound in entry.bounds {
            match bound {
                ProviderBound::ArgsBytes(n)
                | ProviderBound::Items(n)
                | ProviderBound::IdentifierBytes(n)
                | ProviderBound::ResponseBytes(n) => {
                    assert!(
                        *n > 0,
                        "provider '{}' has zero-valued bound {bound:?}",
                        entry.name
                    );
                }
                ProviderBound::HorizonMillis(ms) => {
                    assert!(
                        *ms > 0,
                        "provider '{}' has zero HorizonMillis bound",
                        entry.name
                    );
                }
                ProviderBound::WorldLimit(limit_name) => {
                    assert!(
                        !limit_name.is_empty(),
                        "provider '{}' has empty WorldLimit name",
                        entry.name
                    );
                }
            }
        }
    }
}

#[test]
fn required_scope_chat_and_chat_read_are_assigned_exclusively_to_chat_providers() {
    let mut chat_write = BTreeSet::new();
    let mut chat_read = BTreeSet::new();

    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        match entry.required_scope {
            RequiredScope::Chat => {
                chat_write.insert(entry.name);
            }
            RequiredScope::ChatRead => {
                chat_read.insert(entry.name);
            }
            RequiredScope::Join => {}
        }
    }

    assert_eq!(chat_write, BTreeSet::from(["chat.say"]));
    assert_eq!(chat_read, BTreeSet::from(["chat.history", "chat"]));
}

#[test]
fn side_contract_violation_rejects_all_three_illegal_namespace_and_ceiling_combinations() {
    let client_outside_namespace = ProviderManifest {
        name: "file.read",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: CLASS_UNKNOWN,
    };
    assert_eq!(
        client_outside_namespace.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let client_included_in_default_ceiling = ProviderManifest {
        name: "client.file.read",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: CLASS_UNKNOWN,
    };
    assert_eq!(
        client_included_in_default_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let host_squatting_client_namespace = ProviderManifest {
        name: "client.squatter",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: CLASS_UNKNOWN,
    };
    assert_eq!(
        host_squatting_client_namespace.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );

    let valid_client = ProviderManifest {
        name: "client.ok",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: CLASS_UNKNOWN,
    };
    assert_eq!(valid_client.side_contract_violation(), None);
}

#[test]
fn client_catalog_entries_all_reside_in_client_namespace_and_excluded_ceiling() {
    assert!(!CLIENT_CATALOG_ENTRIES.is_empty());
    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Client);
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert_eq!(entry.side_contract_violation(), None);
    }

    let client_registry = ProviderRegistry::new(CLIENT_CATALOG_ENTRIES);
    assert!(client_registry.default_ceiling_names().is_empty());
    assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());
}

proptest! {
    #[test]
    fn provider_registry_slice_default_ceiling_matches_included_entries_only(
        start in 0..PRODUCTION_CATALOG_ENTRIES.len(),
        len in 0..=16_usize,
    ) {
        let end = start.saturating_add(len).min(PRODUCTION_CATALOG_ENTRIES.len());
        let slice = &PRODUCTION_CATALOG_ENTRIES[start..end];
        let registry = ProviderRegistry::new(slice);

        let expected_names: Vec<&'static str> = slice.iter().map(|e| e.name).collect();
        prop_assert_eq!(registry.ordered_names(), expected_names);

        let expected_ceiling: BTreeSet<String> = slice
            .iter()
            .filter(|e| e.default_ceiling == DefaultCeiling::Included)
            .map(|e| e.name.to_owned())
            .collect();
        prop_assert_eq!(registry.default_ceiling_names(), expected_ceiling);
    }
}
