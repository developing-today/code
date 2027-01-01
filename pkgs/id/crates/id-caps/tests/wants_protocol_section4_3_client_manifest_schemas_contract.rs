//! Contract tests for `WANTS_PROTOCOL.md` §4.3 (`Client-Side and Feature-Gated Catalog
//! Segments` — `CLIENT_FILE_READ_MANIFEST` and `CLIENT_NOTIFY_MANIFEST` schema, version,
//! `cap_class`, and `ArgsBytes` bound):
//! - `client.file.read`: `version == 1`, `class == CLASS_FS_READ_SELECTED`, required string
//!   `path` arg, and `ProviderBound::ArgsBytes(MAX_ARGS_BYTES)`
//! - `client.notify`: `version == 1`, `class == CLASS_DEVICE_NOTIFY`, optional unsigned integer
//!   `head` arg, and `ProviderBound::ArgsBytes(MAX_ARGS_BYTES)`
//!
//! Refs #2341, #31813.

use id_caps::cap_class::{CLASS_DEVICE_NOTIFY, CLASS_FS_READ_SELECTED};
use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_FILE_READ_MANIFEST, CLIENT_NOTIFY_MANIFEST,
    MAX_ARGS_BYTES, ProviderBound,
};

#[test]
fn client_manifests_declare_expected_schema_version_class_and_args_bound() {
    assert_eq!(CLIENT_FILE_READ_MANIFEST.version, 1);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.class, CLASS_FS_READ_SELECTED);
    assert!(
        CLIENT_FILE_READ_MANIFEST
            .bounds
            .contains(&ProviderBound::ArgsBytes(MAX_ARGS_BYTES))
    );
    match CLIENT_FILE_READ_MANIFEST.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "path");
            assert_eq!(args[0].value_type, ArgumentType::String);
            assert!(args[0].required);
        }
        other => assert_eq!(format!("{other:?}"), "JsonObject([path])"),
    }

    assert_eq!(CLIENT_NOTIFY_MANIFEST.version, 1);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.class, CLASS_DEVICE_NOTIFY);
    assert!(
        CLIENT_NOTIFY_MANIFEST
            .bounds
            .contains(&ProviderBound::ArgsBytes(MAX_ARGS_BYTES))
    );
    match CLIENT_NOTIFY_MANIFEST.argument_schema {
        ArgumentSchema::JsonObject(args) => {
            assert_eq!(args.len(), 1);
            assert_eq!(args[0].name, "head");
            assert_eq!(args[0].value_type, ArgumentType::UnsignedInteger);
            assert!(!args[0].required);
        }
        other => assert_eq!(format!("{other:?}"), "JsonObject([head])"),
    }
}
