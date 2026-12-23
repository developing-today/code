//! Contract tests pinning the `WANTS_PROTOCOL.md` / `world_caps` client-side
//! providers wire contract (`world_caps::client`, #20792, #20785, #28216).
//!
//! Covers Section 4h (Client-Side Providers Wire Contract):
//! - Exact assembly order: `CATALOG` (legacy host view) and
//!   `PRODUCTION_CATALOG_ENTRIES` exclude client-side providers;
//!   `CATALOG_ENTRIES` assembles `PRODUCTION_CATALOG_ENTRIES` followed
//!   immediately by `CLIENT_CATALOG_ENTRIES` (`client.file.read`,
//!   `client.notify`).
//! - Exact manifests, constants (`MAX_CLIENT_FILE_READ_BYTES = 32_768`,
//!   `MAX_CLIENT_NOTIFY_RESPONSE_BYTES = 1024`), argument schemas (`path`
//!   required string; `head` optional unsigned integer with no content field),
//!   bounds, and capability classes (`CLASS_FS_READ_SELECTED`,
//!   `CLASS_DEVICE_NOTIFY`).
//! - `ProviderManifest::side_contract_violation()` positive and negative
//!   enforcement across `ProviderSide::Client` and `ProviderSide::Host`.
//! - Integration with `is_known`, `catalog_names`, `validate_grant_names`,
//!   `validate_ceiling_names`, `parse_wants`, and `WorldScopes::allows_effect`.
//! - Property-based invariants (`proptest!`).

use id_caps::cap_class::{CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES,
    CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    ProviderArgument, ProviderBound, ProviderKind, ProviderManifest, ProviderSide, RequiredScope,
    catalog_names, default_ceiling_names, is_known, parse_wants, validate_ceiling_names,
    validate_grant_names,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

#[test]
fn client_providers_assemble_after_host_entries_without_editing_legacy_catalog() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(
        CLIENT_CATALOG_ENTRIES,
        [CLIENT_FILE_READ_MANIFEST, CLIENT_NOTIFY_MANIFEST].as_slice()
    );

    // Legacy host CATALOG view must not include client-side providers.
    for client_manifest in CLIENT_CATALOG_ENTRIES {
        assert!(
            !CATALOG.contains(&client_manifest.name),
            "legacy host CATALOG must not contain {}",
            client_manifest.name
        );
    }

    // PRODUCTION_CATALOG_ENTRIES must be strictly host-side.
    for host_manifest in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(
            host_manifest.side,
            ProviderSide::Host,
            "production host entry {} must have ProviderSide::Host",
            host_manifest.name
        );
        assert!(
            !host_manifest.name.starts_with(CLIENT_PROVIDER_NAMESPACE),
            "host entry {} must not squat in client. namespace",
            host_manifest.name
        );
    }

    // CATALOG_ENTRIES begins with PRODUCTION_CATALOG_ENTRIES followed immediately
    // by CLIENT_CATALOG_ENTRIES in exact registration order.
    let host_len = PRODUCTION_CATALOG_ENTRIES.len();
    let client_len = CLIENT_CATALOG_ENTRIES.len();
    assert!(CATALOG_ENTRIES.len() >= host_len + client_len);
    assert_eq!(&CATALOG_ENTRIES[..host_len], PRODUCTION_CATALOG_ENTRIES);
    assert_eq!(
        &CATALOG_ENTRIES[host_len..host_len + client_len],
        CLIENT_CATALOG_ENTRIES
    );

    let names = catalog_names();
    let defaults = default_ceiling_names();
    for client_manifest in CLIENT_CATALOG_ENTRIES {
        assert!(is_known(client_manifest.name));
        assert!(names.contains(client_manifest.name));
        assert!(!defaults.contains(client_manifest.name));
        assert_eq!(
            PROVIDER_REGISTRY.get(client_manifest.name),
            Some(client_manifest)
        );
    }
}

#[test]
fn client_file_read_and_client_notify_manifests_match_contract() {
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    // client.file.read
    assert_eq!(CLIENT_FILE_READ_MANIFEST.name, "client.file.read");
    assert_eq!(CLIENT_FILE_READ_MANIFEST.version, 1);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.kind, ProviderKind::Request);
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.required_scope,
        RequiredScope::Join
    );
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.default_ceiling,
        DefaultCeiling::Excluded
    );
    assert_eq!(CLIENT_FILE_READ_MANIFEST.side, ProviderSide::Client);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.class, CLASS_FS_READ_SELECTED);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.side_contract_violation(), None);
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.argument_schema,
        ArgumentSchema::JsonObject(&[ProviderArgument {
            name: "path",
            value_type: ArgumentType::String,
            required: true,
        }])
    );
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.bounds,
        [
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ]
        .as_slice()
    );

    // client.notify: hint-only schema (optional `head`, no text/content field).
    assert_eq!(CLIENT_NOTIFY_MANIFEST.name, "client.notify");
    assert_eq!(CLIENT_NOTIFY_MANIFEST.version, 1);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.kind, ProviderKind::Request);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.required_scope, RequiredScope::Join);
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.default_ceiling,
        DefaultCeiling::Excluded
    );
    assert_eq!(CLIENT_NOTIFY_MANIFEST.side, ProviderSide::Client);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.class, CLASS_DEVICE_NOTIFY);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.side_contract_violation(), None);
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.argument_schema,
        ArgumentSchema::JsonObject(&[ProviderArgument {
            name: "head",
            value_type: ArgumentType::UnsignedInteger,
            required: false,
        }])
    );
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.bounds,
        [
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ]
        .as_slice()
    );
}

#[test]
fn side_contract_violation_detects_all_three_illegal_configurations() {
    // Every registered provider satisfies the side contract.
    for entry in PROVIDER_REGISTRY.entries() {
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "registered provider {} must satisfy side contract",
            entry.name
        );
    }

    // 1. Client provider outside `client.` namespace.
    let bad_client_ns = ProviderManifest {
        name: "file.read",
        ..CLIENT_FILE_READ_MANIFEST
    };
    assert_eq!(
        bad_client_ns.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    // 2. Client provider included in default ceiling.
    let bad_client_ceiling = ProviderManifest {
        default_ceiling: DefaultCeiling::Included,
        ..CLIENT_FILE_READ_MANIFEST
    };
    assert_eq!(
        bad_client_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    // 3. Host provider squatting in `client.` namespace.
    let bad_host_squat = ProviderManifest {
        side: ProviderSide::Host,
        ..CLIENT_FILE_READ_MANIFEST
    };
    assert_eq!(
        bad_host_squat.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}

#[test]
fn client_providers_integrate_with_grants_ceilings_parse_wants_and_scopes() {
    let names = vec![
        CLIENT_FILE_READ_NAME.to_owned(),
        CLIENT_NOTIFY_NAME.to_owned(),
    ];
    assert!(validate_grant_names(&names).is_ok());
    assert!(validate_ceiling_names(&names).is_ok());

    let wants_doc = r#"{
        "requests": [
            {"id": "r1", "cap": "client.file.read", "args": {"path": "notes.txt"}},
            {"id": "r2", "cap": "client.notify", "args": {"head": 42}},
            {"id": "r3", "cap": "client.notify", "args": {}}
        ]
    }"#;
    let parsed = parse_wants(wants_doc);
    assert!(
        parsed.is_ok(),
        "valid client provider wants must parse: {parsed:?}"
    );
    if let Ok(wants) = parsed {
        assert_eq!(wants.requests.len(), 3);
        assert_eq!(wants.requests[0].cap, CLIENT_FILE_READ_NAME);
        assert_eq!(wants.requests[1].cap, CLIENT_NOTIFY_NAME);
        assert_eq!(wants.requests[2].cap, CLIENT_NOTIFY_NAME);
    }

    assert!(WorldScopes::JOIN.allows_effect(CLIENT_FILE_READ_NAME));
    assert!(WorldScopes::JOIN.allows_effect(CLIENT_NOTIFY_NAME));
    assert!(!WorldScopes::EMPTY.allows_effect(CLIENT_FILE_READ_NAME));
    assert!(!WorldScopes::EMPTY.allows_effect(CLIENT_NOTIFY_NAME));
}

const CLIENT_NAMES: &[&str] = &[
    "client.file.read",
    "client.notify",
    "client.clipboard.read",
    "client.camera.capture",
];

const NON_CLIENT_NAMES: &[&str] = &["http.fetch", "kv.get", "blob.put", "notify", "clients.foo"];

proptest! {
    #[test]
    fn prop_client_namespace_requires_client_side_and_excluded_ceiling(
        idx in 0usize..CLIENT_NAMES.len(),
        included in any::<bool>(),
    ) {
        let name = CLIENT_NAMES[idx];
        let ceiling = if included {
            DefaultCeiling::Included
        } else {
            DefaultCeiling::Excluded
        };

        let host_manifest = ProviderManifest {
            name,
            side: ProviderSide::Host,
            default_ceiling: ceiling,
            ..CLIENT_FILE_READ_MANIFEST
        };
        prop_assert!(host_manifest.side_contract_violation().is_some());

        let client_manifest = ProviderManifest {
            name,
            side: ProviderSide::Client,
            default_ceiling: ceiling,
            ..CLIENT_FILE_READ_MANIFEST
        };
        prop_assert_eq!(client_manifest.side_contract_violation().is_some(), included);
    }

    #[test]
    fn prop_non_client_namespace_never_permits_client_side(
        idx in 0usize..NON_CLIENT_NAMES.len(),
        included in any::<bool>(),
    ) {
        let name = NON_CLIENT_NAMES[idx];
        let ceiling = if included {
            DefaultCeiling::Included
        } else {
            DefaultCeiling::Excluded
        };

        let client_manifest = ProviderManifest {
            name,
            side: ProviderSide::Client,
            default_ceiling: ceiling,
            ..CLIENT_FILE_READ_MANIFEST
        };
        prop_assert!(client_manifest.side_contract_violation().is_some());

        let host_manifest = ProviderManifest {
            name,
            side: ProviderSide::Host,
            default_ceiling: ceiling,
            ..CLIENT_FILE_READ_MANIFEST
        };
        prop_assert_eq!(host_manifest.side_contract_violation(), None);
    }
}
