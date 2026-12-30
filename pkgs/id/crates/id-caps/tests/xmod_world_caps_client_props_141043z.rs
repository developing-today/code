//! Property-based tests for `id_caps::world_caps::client` (Run 197, 141043z).
//!
//! Covers client-side provider manifests (`CLIENT_FILE_READ_MANIFEST`,
//! `CLIENT_NOTIFY_MANIFEST`, `CLIENT_CATALOG_ENTRIES`), F13.7 side-contract
//! enforcement (`side_contract_violation`), default-ceiling exclusion, host
//! `CATALOG` separation, argument schemas and byte bounds, and `ProviderRegistry`
//! segment ordering invariants.
//!
//! Refs #10930, #13057.

use id_caps::cap_class::{CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CATALOG, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE,
    DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderManifest, ProviderRegistry,
    ProviderSide, RequiredScope, default_ceiling_from, default_ceiling_names, is_known,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every entry in `CLIENT_CATALOG_ENTRIES` satisfies the F13.7 client
    /// side contract, stays excluded from all default ceilings, is registered
    /// in `PROVIDER_REGISTRY`, and stays out of the legacy host `CATALOG`.
    #[test]
    fn prop_client_catalog_entries_satisfy_side_contract_and_ceiling_exclusion(
        idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[idx];
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(entry.kind, ProviderKind::Request);
        prop_assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        prop_assert_eq!(entry.side_contract_violation(), None);

        prop_assert!(!default_ceiling_names().contains(entry.name));
        prop_assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());
        prop_assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
        prop_assert!(is_known(entry.name));
        prop_assert!(!CATALOG.contains(&entry.name));
    }

    /// `ProviderManifest::side_contract_violation` rejects client providers
    /// outside `client.`, client providers with `DefaultCeiling::Included`,
    /// and host providers squatting in `client.`.
    #[test]
    fn prop_side_contract_violation_rejects_namespace_or_ceiling_tampering(
        use_client_side in any::<bool>(),
        has_client_prefix in any::<bool>(),
        ceiling_included in any::<bool>(),
        base_idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let base = CLIENT_CATALOG_ENTRIES[base_idx];
        let synthetic = ProviderManifest {
            name: if has_client_prefix {
                "client.synthetic.probe"
            } else {
                "host.synthetic.probe"
            },
            side: if use_client_side {
                ProviderSide::Client
            } else {
                ProviderSide::Host
            },
            default_ceiling: if ceiling_included {
                DefaultCeiling::Included
            } else {
                DefaultCeiling::Excluded
            },
            ..base
        };

        let violation = synthetic.side_contract_violation();
        match (use_client_side, has_client_prefix, ceiling_included) {
            (true, false, _) => {
                prop_assert!(violation.is_some());
                if let Some(msg) = violation {
                    prop_assert!(msg.contains("namespace"));
                }
            }
            (true, true, true) => {
                prop_assert!(violation.is_some());
                if let Some(msg) = violation {
                    prop_assert!(msg.contains("excluded ceiling"));
                }
            }
            (true, true, false) => {
                prop_assert_eq!(violation, None);
            }
            (false, true, _) => {
                prop_assert!(violation.is_some());
                if let Some(msg) = violation {
                    prop_assert!(msg.contains("reserved"));
                }
            }
            (false, false, _) => {
                prop_assert_eq!(violation, None);
            }
        }
    }

    /// `CLIENT_FILE_READ_MANIFEST` and `CLIENT_NOTIFY_MANIFEST` enforce their
    /// exact argument schemas, capability classes, and byte bounds (including
    /// the no-content-field design invariant on `client.notify`).
    #[test]
    fn prop_client_file_read_and_notify_bounds_and_schemas(
        payload_bytes in 0usize..=65_536usize,
        select_notify in any::<bool>(),
    ) {
        prop_assert!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES < MAX_CLIENT_FILE_READ_BYTES);

        if !select_notify {
            let m = &CLIENT_FILE_READ_MANIFEST;
            prop_assert_eq!(m.name, CLIENT_FILE_READ_NAME);
            prop_assert_eq!(m.version, 1);
            prop_assert_eq!(m.required_scope, RequiredScope::Join);
            prop_assert_eq!(m.class, CLASS_FS_READ_SELECTED);
            prop_assert!(m.bounds.contains(&ProviderBound::ArgsBytes(MAX_ARGS_BYTES)));
            prop_assert!(
                m.bounds
                    .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES))
            );
            if let ArgumentSchema::JsonObject(args) = m.argument_schema {
                prop_assert_eq!(args.len(), 1);
                prop_assert_eq!(args[0].name, "path");
                prop_assert_eq!(args[0].value_type, ArgumentType::String);
                prop_assert!(args[0].required);
            } else {
                prop_assert!(false, "expected JsonObject schema for client.file.read");
            }
            let fits = payload_bytes <= MAX_CLIENT_FILE_READ_BYTES;
            prop_assert_eq!(fits, payload_bytes <= 32_768);
        } else {
            let m = &CLIENT_NOTIFY_MANIFEST;
            prop_assert_eq!(m.name, CLIENT_NOTIFY_NAME);
            prop_assert_eq!(m.version, 1);
            prop_assert_eq!(m.required_scope, RequiredScope::Join);
            prop_assert_eq!(m.class, CLASS_DEVICE_NOTIFY);
            prop_assert!(m.bounds.contains(&ProviderBound::ArgsBytes(MAX_ARGS_BYTES)));
            prop_assert!(
                m.bounds
                    .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES))
            );
            if let ArgumentSchema::JsonObject(args) = m.argument_schema {
                prop_assert_eq!(args.len(), 1);
                prop_assert_eq!(args[0].name, "head");
                prop_assert_eq!(args[0].value_type, ArgumentType::UnsignedInteger);
                prop_assert!(!args[0].required);
                // Re-sync hint only: must never carry a text or content field.
                prop_assert!(args.iter().all(|a| a.name != "text" && a.name != "content"));
            } else {
                prop_assert!(false, "expected JsonObject schema for client.notify");
            }
            let fits = payload_bytes <= MAX_CLIENT_NOTIFY_RESPONSE_BYTES;
            prop_assert_eq!(fits, payload_bytes <= 1_024);
        }
    }

    /// `ProviderRegistry::new(CLIENT_CATALOG_ENTRIES)` resolves declared
    /// client entries in order, excludes them from default ceilings, and
    /// rejects unknown provider names.
    #[test]
    fn prop_provider_registry_client_segment_lookup_and_unknown_rejection(
        suffix in "[a-z]{3,12}",
    ) {
        let client_reg = ProviderRegistry::new(CLIENT_CATALOG_ENTRIES);
        prop_assert_eq!(
            client_reg.ordered_names(),
            vec![CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME]
        );
        prop_assert!(client_reg.default_ceiling_names().is_empty());
        prop_assert_eq!(
            client_reg.get(CLIENT_FILE_READ_NAME),
            Some(&CLIENT_FILE_READ_MANIFEST)
        );
        prop_assert_eq!(
            client_reg.get(CLIENT_NOTIFY_NAME),
            Some(&CLIENT_NOTIFY_MANIFEST)
        );

        let unknown_client = format!("client.unregistered_{suffix}");
        prop_assert_eq!(client_reg.get(&unknown_client), None);
        prop_assert_eq!(PROVIDER_REGISTRY.get(&unknown_client), None);
        prop_assert!(!is_known(&unknown_client));
    }

    /// In the assembled `PROVIDER_REGISTRY`, every legacy host `CATALOG`
    /// entry precedes every `CLIENT_CATALOG_ENTRIES` entry, and every
    /// registered manifest satisfies `side_contract_violation().is_none()`.
    #[test]
    fn prop_assembled_registry_preserves_client_segment_after_host_catalog(
        host_idx in 0usize..CATALOG.len(),
        client_idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let host_name = CATALOG[host_idx];
        let client_name = CLIENT_CATALOG_ENTRIES[client_idx].name;

        let entries = PROVIDER_REGISTRY.entries();
        let host_pos = entries.iter().position(|e| e.name == host_name);
        let client_pos = entries.iter().position(|e| e.name == client_name);

        prop_assert!(host_pos.is_some());
        prop_assert!(client_pos.is_some());
        if let (Some(hp), Some(cp)) = (host_pos, client_pos) {
            prop_assert!(hp < cp);
        }

        let default_names = PROVIDER_REGISTRY.default_ceiling_names();
        for entry in entries {
            prop_assert_eq!(entry.side_contract_violation(), None);
            if entry.side == ProviderSide::Client {
                prop_assert!(!default_names.contains(entry.name));
            }
        }
    }
}
