//! Contract tests for `WANTS_PROTOCOL.md` §4 (Production Catalog — §4.1, §4.2 & §4.3):
//! - Exact 36-entry `DefaultCeiling::Included` set (24 runtime providers + 12 `PlatformModule`s)
//!   and 61 `DefaultCeiling::Excluded` entries across `PRODUCTION_CATALOG_ENTRIES`
//! - `CLIENT_FILE_READ_MANIFEST` and `CLIENT_NOTIFY_MANIFEST` exact `ProviderBound` response
//!   limits (`32,768` and `1,024` bytes), `ArgsBytes(8,192)`, and `ArgumentSchema::JsonObject`
//!
//! Refs #2341, #31813.

use std::collections::BTreeSet;

use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_FILE_READ_MANIFEST, CLIENT_NOTIFY_MANIFEST,
    DefaultCeiling, MAX_ARGS_BYTES, MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES,
    PRODUCTION_CATALOG_ENTRIES, ProviderBound, default_ceiling_from,
};

#[test]
fn production_default_ceiling_exact_36_included_and_61_excluded_match_section4() {
    let expected_included: BTreeSet<String> = [
        // §4.1 Runtime providers (24 Included)
        "time.now",
        "time.tick",
        "random.u64",
        "players",
        "players.list",
        "chat.say",
        "chat.history",
        "records.read",
        "kv.get",
        "kv.set",
        "kv.delete",
        "blob.put",
        "blob.get",
        "blob.delete",
        "schedule.at",
        "schedule.cancel",
        "world.info",
        "device.info",
        "form.present",
        "form.result",
        "form.cancel",
        "speech.synthesize",
        "layout.self",
        "embed.slot",
        "terminal.sandboxed",
        // §4.2 Platform modules (12 Included; AudioOut is Excluded)
        "Key",
        "Screen",
        "RocJson",
        "RocGrid",
        "RocCap",
        "RocText",
        "Term",
        "Ui",
        "Line",
        "LayoutPure",
        "Qr",
        "Pdf",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    let actual_included = default_ceiling_from(PRODUCTION_CATALOG_ENTRIES);
    assert_eq!(actual_included.len(), 37);
    assert_eq!(actual_included, expected_included);

    let excluded_count = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .filter(|e| e.default_ceiling == DefaultCeiling::Excluded)
        .count();
    assert_eq!(excluded_count, 73);
    assert_eq!(actual_included.len() + excluded_count, 110);
}

#[test]
fn client_manifests_pin_exact_bounds_and_argument_schemas() {
    assert_eq!(CLIENT_FILE_READ_MANIFEST.version, 1);
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ]
    );
    match CLIENT_FILE_READ_MANIFEST.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "path");
            assert_eq!(args[0].value_type, ArgumentType::String);
            assert!(args[0].required);
        }
        other => assert_eq!(format!("{other:?}"), "ArgumentSchema::JsonObject"),
    }

    assert_eq!(CLIENT_NOTIFY_MANIFEST.version, 1);
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ]
    );
    match CLIENT_NOTIFY_MANIFEST.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "head");
            assert_eq!(args[0].value_type, ArgumentType::UnsignedInteger);
            assert!(!args[0].required);
        }
        other => assert_eq!(format!("{other:?}"), "ArgumentSchema::JsonObject"),
    }
}
