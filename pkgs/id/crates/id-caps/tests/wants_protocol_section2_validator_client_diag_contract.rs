//! Contract tests pinning `WANTS_PROTOCOL.md` §2 (`Enforced Limits`):
//!
//! 1. Exact diagnostic precedence and boundary behavior for §2.2 validators:
//!    `validate_schedule_recurrence`, `validate_schedule_id`, `validate_kv_key`,
//!    and `validate_blob_hash`.
//! 2. `CLIENT_FILE_READ_MANIFEST`, `CLIENT_NOTIFY_MANIFEST`, and
//!    `CLIENT_CATALOG_ENTRIES` exact argument schemas, bounds, and excluded
//!    default ceiling behavior (`default_ceiling_from`).
//! 3. `ProviderManifest::side_contract_violation` exact diagnostic precedence
//!    when a synthetic client manifest violates both namespace and ceiling rules.

use id_caps::world_caps::{
    ArgumentSchema, ArgumentType, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST,
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, DefaultCeiling,
    MAX_ARGS_BYTES, MAX_BLOB_ID_BYTES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_KV_KEY_BYTES, MAX_SCHEDULE_HORIZON_MS,
    MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES, PROVIDER_REGISTRY, ProviderArgument,
    ProviderBound, ProviderKind, ProviderManifest, ProviderSide, RequiredScope,
    default_ceiling_from, validate_blob_hash, validate_kv_key, validate_schedule_id,
    validate_schedule_recurrence,
};

fn expect_err_contains<T: std::fmt::Debug>(
    result: anyhow::Result<T>,
    expected: &str,
    label: &str,
) -> Result<(), String> {
    match result {
        Ok(val) => Err(format!(
            "{label}: expected error containing {expected:?}, got Ok({val:?})"
        )),
        Err(err) => {
            let msg = format!("{err}");
            if msg.contains(expected) {
                Ok(())
            } else {
                Err(format!(
                    "{label}: expected error containing {expected:?}, got {msg:?}"
                ))
            }
        }
    }
}

#[test]
fn validate_schedule_recurrence_diagnostic_precedence_and_exact_corners() -> Result<(), String> {
    assert!(validate_schedule_recurrence(None, None).is_ok());
    assert!(validate_schedule_recurrence(Some(1), Some(2)).is_ok());
    assert!(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES)
        )
        .is_ok()
    );

    // Pairing is checked before range bounds.
    expect_err_contains(
        validate_schedule_recurrence(None, Some(0)),
        "schedule count requires interval_ms",
        "none-interval-with-zero-count",
    )?;
    expect_err_contains(
        validate_schedule_recurrence(None, Some(u32::MAX)),
        "schedule count requires interval_ms",
        "none-interval-with-max-count",
    )?;
    expect_err_contains(
        validate_schedule_recurrence(Some(0), None),
        "a recurring schedule requires a finite count",
        "zero-interval-with-none-count",
    )?;
    expect_err_contains(
        validate_schedule_recurrence(Some(u64::MAX), None),
        "a recurring schedule requires a finite count",
        "max-interval-with-none-count",
    )?;

    // Interval range is checked before count range when both are out of bounds.
    expect_err_contains(
        validate_schedule_recurrence(Some(0), Some(0)),
        "schedule interval_ms must be 1 to 2592000000",
        "both-below-min",
    )?;
    expect_err_contains(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS + 1),
            Some(MAX_SCHEDULE_RECURRENCES + 1),
        ),
        "schedule interval_ms must be 1 to 2592000000",
        "both-above-max",
    )?;

    // Valid interval with invalid count hits count range error.
    expect_err_contains(
        validate_schedule_recurrence(Some(1), Some(1)),
        "schedule count must be 2 to 1024",
        "count-below-two",
    )?;
    expect_err_contains(
        validate_schedule_recurrence(
            Some(MAX_SCHEDULE_HORIZON_MS),
            Some(MAX_SCHEDULE_RECURRENCES + 1),
        ),
        "schedule count must be 2 to 1024",
        "count-above-max",
    )?;

    Ok(())
}

#[test]
fn schedule_id_kv_key_and_blob_hash_check_length_before_charset() -> Result<(), String> {
    // Printable ASCII inclusive endpoints: 0x20 (' ') through 0x7e ('~').
    let sched_max = format!(" {}~", "a".repeat(MAX_SCHEDULE_ID_BYTES - 2));
    assert_eq!(sched_max.len(), MAX_SCHEDULE_ID_BYTES);
    assert!(validate_schedule_id(&sched_max).is_ok());

    let kv_max = format!(" {}~", "k".repeat(MAX_KV_KEY_BYTES - 2));
    assert_eq!(kv_max.len(), MAX_KV_KEY_BYTES);
    assert!(validate_kv_key(&kv_max).is_ok());

    // Length is checked before printable ASCII check.
    let sched_over_ctrl = "\x00".repeat(MAX_SCHEDULE_ID_BYTES + 1);
    expect_err_contains(
        validate_schedule_id(&sched_over_ctrl),
        "schedule id must be 1 to 64 bytes",
        "schedule-id-len-before-ascii",
    )?;
    expect_err_contains(
        validate_schedule_id("\x1f"),
        "schedule id must be printable ASCII",
        "schedule-id-0x1f",
    )?;
    expect_err_contains(
        validate_schedule_id("\x7f"),
        "schedule id must be printable ASCII",
        "schedule-id-0x7f",
    )?;
    expect_err_contains(
        validate_schedule_id("café"),
        "schedule id must be printable ASCII",
        "schedule-id-non-ascii",
    )?;

    let kv_over_ctrl = "\x7f".repeat(MAX_KV_KEY_BYTES + 1);
    expect_err_contains(
        validate_kv_key(&kv_over_ctrl),
        "kv key must be 1 to 256 bytes",
        "kv-key-len-before-ascii",
    )?;
    expect_err_contains(
        validate_kv_key("bad\tkey"),
        "kv key must be printable ASCII",
        "kv-key-tab",
    )?;
    expect_err_contains(
        validate_kv_key("café"),
        "kv key must be printable ASCII",
        "kv-key-non-ascii",
    )?;

    // Blob hash checks exact 64-byte length before lowercase hex charset.
    let valid_hash = "0123456789abcdef".repeat(4);
    assert_eq!(valid_hash.len(), MAX_BLOB_ID_BYTES);
    assert!(validate_blob_hash(&valid_hash).is_ok());

    let short_upper = "G".repeat(MAX_BLOB_ID_BYTES - 1);
    expect_err_contains(
        validate_blob_hash(&short_upper),
        "blob hash must be 64 hex characters",
        "blob-short-before-hex",
    )?;
    let long_upper = "G".repeat(MAX_BLOB_ID_BYTES + 1);
    expect_err_contains(
        validate_blob_hash(&long_upper),
        "blob hash must be 64 hex characters",
        "blob-long-before-hex",
    )?;

    for bad_char in ['A', 'F', 'g', '/', ':', '`', ' '] {
        let mut bad_hash = String::with_capacity(MAX_BLOB_ID_BYTES);
        bad_hash.push(bad_char);
        bad_hash.push_str(&"0".repeat(MAX_BLOB_ID_BYTES - 1));
        expect_err_contains(
            validate_blob_hash(&bad_hash),
            "blob hash must be lowercase hex",
            "blob-non-lower-hex",
        )?;
    }

    Ok(())
}

#[test]
fn client_manifests_and_side_contract_violation_precedence_match_section_2() {
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);
    assert!(default_ceiling_from(CLIENT_CATALOG_ENTRIES).is_empty());

    assert_eq!(CLIENT_FILE_READ_MANIFEST.name, CLIENT_FILE_READ_NAME);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.kind, ProviderKind::Request);
    assert_eq!(CLIENT_FILE_READ_MANIFEST.side, ProviderSide::Client);
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.required_scope,
        RequiredScope::Join
    );
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.default_ceiling,
        DefaultCeiling::Excluded
    );
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ]
    );
    assert_eq!(
        CLIENT_FILE_READ_MANIFEST.argument_schema,
        ArgumentSchema::JsonObject(&[ProviderArgument {
            name: "path",
            value_type: ArgumentType::String,
            required: true,
        }])
    );

    assert_eq!(CLIENT_NOTIFY_MANIFEST.name, CLIENT_NOTIFY_NAME);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.kind, ProviderKind::Request);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.side, ProviderSide::Client);
    assert_eq!(CLIENT_NOTIFY_MANIFEST.required_scope, RequiredScope::Join);
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.default_ceiling,
        DefaultCeiling::Excluded
    );
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ]
    );
    assert_eq!(
        CLIENT_NOTIFY_MANIFEST.argument_schema,
        ArgumentSchema::JsonObject(&[ProviderArgument {
            name: "head",
            value_type: ArgumentType::UnsignedInteger,
            required: false,
        }])
    );

    // Every registered provider satisfies side_contract_violation().
    for entry in PROVIDER_REGISTRY.entries() {
        assert_eq!(entry.side_contract_violation(), None);
    }

    // Synthetic client manifest breaking BOTH namespace and ceiling reports namespace first.
    let double_bad_client = ProviderManifest {
        name: "bad.client",
        default_ceiling: DefaultCeiling::Included,
        ..CLIENT_FILE_READ_MANIFEST
    };
    assert_eq!(
        double_bad_client.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    // Client manifest in client. namespace with Included ceiling reports ceiling violation.
    let included_client = ProviderManifest {
        default_ceiling: DefaultCeiling::Included,
        ..CLIENT_NOTIFY_MANIFEST
    };
    assert_eq!(
        included_client.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    // Host manifest squatting in client. namespace is rejected.
    let squatting_host = ProviderManifest {
        side: ProviderSide::Host,
        ..CLIENT_FILE_READ_MANIFEST
    };
    assert_eq!(
        squatting_host.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
}
