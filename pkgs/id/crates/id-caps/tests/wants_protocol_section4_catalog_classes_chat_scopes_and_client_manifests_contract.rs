//! Contract tests pinning `WANTS_PROTOCOL.md` Section 4 (Production Catalog,
//! Platform Modules, and Client-Side / Feature-Gated Catalog Segments) against
//! `id_caps::world_caps` and `id_caps::cap_class`.
//!
//! Refs #31813

use id_caps::cap_class;
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES,
    CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PRODUCTION_CATALOG_ENTRIES, ProviderBound, ProviderKind,
    ProviderSide, RequiredScope, is_sensor_cap,
};

#[test]
fn production_catalog_counts_kinds_ceilings_and_platform_module_slice() {
    assert_eq!(PRODUCTION_CATALOG_ENTRIES.len(), 110);
    assert_eq!(CATALOG.len(), 110);

    let mut request_count = 0usize;
    let mut subscription_count = 0usize;
    let mut event_count = 0usize;
    let mut platform_module_count = 0usize;
    let mut included_count = 0usize;
    let mut excluded_count = 0usize;

    for (idx, entry) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG[idx], entry.name);
        assert_eq!(entry.version, 1);
        assert!(matches!(entry.side, ProviderSide::Host));
        assert!(entry.side_contract_violation().is_none());
        assert_ne!(entry.class, cap_class::CLASS_UNKNOWN);

        match entry.kind {
            ProviderKind::Request => request_count += 1,
            ProviderKind::Subscription => subscription_count += 1,
            ProviderKind::Event => event_count += 1,
            ProviderKind::PlatformModule => platform_module_count += 1,
        }

        match entry.default_ceiling {
            DefaultCeiling::Included => included_count += 1,
            DefaultCeiling::Excluded => excluded_count += 1,
        }
    }

    assert_eq!(request_count, 85);
    assert_eq!(subscription_count, 11);
    assert_eq!(event_count, 1);
    assert_eq!(platform_module_count, 13);
    assert_eq!(request_count + subscription_count + event_count, 97);
    assert_eq!(included_count, 37);
    assert_eq!(excluded_count, 73);

    // Section 4: the 13 PlatformModule entries occupy slice indices 28..=40
    // strictly between `speech.synthesize` (27) and `layout.self` (41).
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[27].name, "speech.synthesize");
    assert_eq!(PRODUCTION_CATALOG_ENTRIES[41].name, "layout.self");

    let expected_modules: [(&str, bool); 13] = [
        ("AudioOut", false),
        ("Key", true),
        ("Screen", true),
        ("RocJson", true),
        ("RocGrid", true),
        ("RocCap", true),
        ("RocText", true),
        ("Term", true),
        ("Ui", true),
        ("Line", true),
        ("LayoutPure", true),
        ("Qr", true),
        ("Pdf", true),
    ];

    for (offset, (expected_name, expected_included)) in expected_modules.iter().enumerate() {
        let entry = &PRODUCTION_CATALOG_ENTRIES[28 + offset];
        assert_eq!(entry.name, *expected_name);
        assert!(matches!(entry.kind, ProviderKind::PlatformModule));
        assert!(matches!(
            entry.argument_schema,
            ArgumentSchema::NotApplicable
        ));
        assert_eq!(
            matches!(entry.default_ceiling, DefaultCeiling::Included),
            *expected_included
        );
    }
    assert_eq!(
        PRODUCTION_CATALOG_ENTRIES[28].class,
        cap_class::CLASS_DEVICE_SPEAKER
    );
}

#[test]
fn production_catalog_required_scopes_subscriptions_events_and_sensor_classes() {
    let mut join_count = 0usize;
    let mut chat_count = 0usize;
    let mut chat_read_count = 0usize;
    let mut sensor_names: Vec<&str> = Vec::new();
    let mut subscription_names: Vec<&str> = Vec::new();
    let mut event_names: Vec<&str> = Vec::new();

    for entry in PRODUCTION_CATALOG_ENTRIES {
        match entry.required_scope {
            RequiredScope::Join => join_count += 1,
            RequiredScope::Chat => {
                chat_count += 1;
                assert_eq!(entry.name, "chat.say");
                assert_eq!(entry.class, cap_class::CLASS_CHAT_WRITE);
            }
            RequiredScope::ChatRead => {
                chat_read_count += 1;
                assert!(
                    matches!(entry.name, "chat.history" | "chat"),
                    "unexpected ChatRead entry: {}",
                    entry.name
                );
                assert_eq!(entry.class, cap_class::CLASS_CHAT_READ);
            }
        }

        if is_sensor_cap(entry.name) {
            assert!(matches!(entry.default_ceiling, DefaultCeiling::Excluded));
            sensor_names.push(entry.name);
        }

        if matches!(entry.kind, ProviderKind::Subscription) {
            subscription_names.push(entry.name);
        } else if matches!(entry.kind, ProviderKind::Event) {
            event_names.push(entry.name);
        }

        match entry.name {
            "time.tick" => assert_eq!(entry.class, cap_class::CLASS_NONE),
            "players" => assert_eq!(entry.class, cap_class::CLASS_WORLD_PRESENCE),
            "form.result" => assert_eq!(entry.class, cap_class::CLASS_DEVICE_FORM),
            "loc.position" | "loc.watch" => {
                assert_eq!(entry.class, cap_class::CLASS_DEVICE_LOCATION);
            }
            "speech.transcribe" => {
                assert_eq!(entry.class, cap_class::CLASS_DEVICE_MICROPHONE);
            }
            "speech.capture" => {
                assert_eq!(entry.class, cap_class::CLASS_DEVICE_MICROPHONE_CAPTURE);
            }
            "layout.inspect.background" => {
                assert_eq!(entry.class, cap_class::CLASS_LAYOUT_BACKGROUND);
            }
            "ipc.subscribe" => assert_eq!(entry.class, cap_class::CLASS_APP_IPC),
            _ => {}
        }
    }

    assert_eq!(join_count, 107);
    assert_eq!(chat_count, 1);
    assert_eq!(chat_read_count, 2);
    assert_eq!(
        sensor_names,
        vec![
            "loc.position",
            "loc.watch",
            "speech.transcribe",
            "speech.capture",
            "layout.inspect.background",
        ]
    );
    assert_eq!(
        subscription_names,
        vec![
            "time.tick",
            "players",
            "loc.watch",
            "speech.capture",
            "ipc.subscribe",
            "boards",
            "chat",
            "feed",
            "issues",
            "media",
            "notes",
        ]
    );
    assert_eq!(event_names, vec!["form.result"]);
}

#[test]
fn client_catalog_manifests_namespace_bounds_schemas_and_assembly() {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert_eq!(CLIENT_FILE_READ_NAME, "client.file.read");
    assert_eq!(CLIENT_NOTIFY_NAME, "client.notify");
    assert_eq!(MAX_CLIENT_FILE_READ_BYTES, 32_768);
    assert_eq!(MAX_CLIENT_NOTIFY_RESPONSE_BYTES, 1024);

    // Check `client.file.read` manifest and schema/bounds
    let file_read = &CLIENT_CATALOG_ENTRIES[0];
    assert_eq!(file_read.name, CLIENT_FILE_READ_MANIFEST.name);
    assert_eq!(file_read.name, CLIENT_FILE_READ_NAME);
    assert!(file_read.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    assert_eq!(file_read.version, 1);
    assert!(matches!(file_read.kind, ProviderKind::Request));
    assert!(matches!(file_read.side, ProviderSide::Client));
    assert!(matches!(file_read.required_scope, RequiredScope::Join));
    assert!(matches!(
        file_read.default_ceiling,
        DefaultCeiling::Excluded
    ));
    assert_eq!(file_read.class, cap_class::CLASS_FS_READ_SELECTED);
    assert!(file_read.side_contract_violation().is_none());
    match file_read.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "path");
            assert!(matches!(args[0].value_type, ArgumentType::String));
            assert!(args[0].required);
        }
        ArgumentSchema::Subscription(_) | ArgumentSchema::NotApplicable => {
            assert_eq!(file_read.name, "expected JsonObject argument schema");
        }
    }
    assert_eq!(file_read.bounds.len(), 2);
    assert!(matches!(
        file_read.bounds[0],
        ProviderBound::ArgsBytes(n) if n == MAX_ARGS_BYTES
    ));
    assert!(matches!(
        file_read.bounds[1],
        ProviderBound::ResponseBytes(n) if n == MAX_CLIENT_FILE_READ_BYTES
    ));

    // Check `client.notify` manifest and schema/bounds
    let notify = &CLIENT_CATALOG_ENTRIES[1];
    assert_eq!(notify.name, CLIENT_NOTIFY_MANIFEST.name);
    assert_eq!(notify.name, CLIENT_NOTIFY_NAME);
    assert!(notify.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    assert_eq!(notify.version, 1);
    assert!(matches!(notify.kind, ProviderKind::Request));
    assert!(matches!(notify.side, ProviderSide::Client));
    assert!(matches!(notify.required_scope, RequiredScope::Join));
    assert!(matches!(notify.default_ceiling, DefaultCeiling::Excluded));
    assert_eq!(notify.class, cap_class::CLASS_DEVICE_NOTIFY);
    assert!(notify.side_contract_violation().is_none());
    match notify.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "head");
            assert!(matches!(args[0].value_type, ArgumentType::UnsignedInteger));
            assert!(!args[0].required);
        }
        ArgumentSchema::Subscription(_) | ArgumentSchema::NotApplicable => {
            assert_eq!(notify.name, "expected JsonObject argument schema");
        }
    }
    assert_eq!(notify.bounds.len(), 2);
    assert!(matches!(
        notify.bounds[0],
        ProviderBound::ArgsBytes(n) if n == MAX_ARGS_BYTES
    ));
    assert!(matches!(
        notify.bounds[1],
        ProviderBound::ResponseBytes(n) if n == MAX_CLIENT_NOTIFY_RESPONSE_BYTES
    ));

    // Assembled `CATALOG_ENTRIES` appends `CLIENT_CATALOG_ENTRIES` after the 97
    // production entries without altering the legacy host `CATALOG` view.
    assert!(!CATALOG.contains(&CLIENT_FILE_READ_NAME));
    assert!(!CATALOG.contains(&CLIENT_NOTIFY_NAME));
    for (idx, prod) in PRODUCTION_CATALOG_ENTRIES.iter().enumerate() {
        assert_eq!(CATALOG_ENTRIES[idx].name, prod.name);
    }
    assert_eq!(CATALOG_ENTRIES[110].name, CLIENT_FILE_READ_NAME);
    assert_eq!(CATALOG_ENTRIES[111].name, CLIENT_NOTIFY_NAME);

    #[cfg(not(feature = "test-provider"))]
    assert_eq!(CATALOG_ENTRIES.len(), 112);

    #[cfg(feature = "test-provider")]
    {
        assert_eq!(CATALOG_ENTRIES.len(), 106);
        assert_eq!(
            CATALOG_ENTRIES[112].name,
            id_caps::world_caps::TEST_PROVIDER_NAME
        );
    }
}
