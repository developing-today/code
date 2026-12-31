//! Defensive offline-replay verification tests for `id_core::vfs_location`.
//!
//! Pins fail-closed `AccessClass` fallback, strict `content_id` profile and
//! lowercase hex validation, spoofed `host`/`filename` relocation, malformed
//! `extras`/`fields` handling, `$relocated` collision preservation, key-order
//! invariant `canonical_json`/`artifact_id` hashing, C0/DEL and length guards,
//! and current `ArchiveMember` traversal/overflow/bidi boundaries
//! (`Refs #18487`, `Refs #14177`, `Refs #9100`, `Refs #3447`).

use id_core::vfs_location::{
    AccessClass, MAX_LABEL_BYTES, Reason, RowState, artifact_id, canonical_json, derive_filename,
    project,
};
use serde_json::{Map, Value, json};

const VALID_CID_BLAKE3: &str =
    "content/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const VALID_CID_SHA256: &str = "content/atlas-chunk-sha256-utf8.fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn valid_fields() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(String::from("content_id"), json!(VALID_CID_BLAKE3));
    map.insert(
        String::from("locator"),
        json!("laptop/workstation-1/home/user/docs/report.pdf"),
    );
    map.insert(String::from("namespace"), json!("atlas"));
    map.insert(String::from("tenant_scope"), json!("tenant:home"));
    map.insert(String::from("observed_at"), json!(1_795_132_800_000_u64));
    map.insert(String::from("access_class"), json!("scope"));
    map.insert(String::from("signer"), json!("ingest-peer-1"));
    map
}

fn wrap_record(fields: Map<String, Value>) -> Value {
    json!({
        "schema_version": 1,
        "fields": Value::Object(fields),
        "extras": {},
    })
}

#[test]
fn offline_replay_access_class_fail_closed_and_row_state_mapping() {
    assert_eq!(AccessClass::FALLBACK, AccessClass::Scope);
    assert_eq!(AccessClass::parse("public"), Some(AccessClass::Public));
    assert_eq!(AccessClass::parse("scope"), Some(AccessClass::Scope));
    assert_eq!(
        AccessClass::parse("stored_unverified"),
        Some(AccessClass::StoredUnverified)
    );
    for bad in ["PUBLIC", "Scope", "everyone", "private", ""] {
        assert_eq!(AccessClass::parse(bad), None);
    }

    let mut unverified_fields = valid_fields();
    unverified_fields.insert(String::from("access_class"), json!("stored_unverified"));
    let unverified = project(&wrap_record(unverified_fields));
    assert!(unverified.projectable);
    if let Some(view) = &unverified.view {
        assert_eq!(view.access_class, AccessClass::StoredUnverified);
        assert_eq!(view.initial_state(), RowState::Unverified);
    } else {
        assert!(unverified.view.is_some());
    }

    let mut public_fields = valid_fields();
    public_fields.insert(String::from("access_class"), json!("public"));
    let public = project(&wrap_record(public_fields));
    assert!(public.projectable);
    if let Some(view) = &public.view {
        assert_eq!(view.access_class, AccessClass::Public);
        assert_eq!(view.initial_state(), RowState::Fresh);
    } else {
        assert!(public.view.is_some());
    }
}

#[test]
fn offline_replay_content_id_strict_profile_and_lowercase_hex_validation() {
    let mut sha_fields = valid_fields();
    sha_fields.insert(String::from("content_id"), json!(VALID_CID_SHA256));
    let ok = project(&wrap_record(sha_fields));
    assert!(ok.projectable);
    assert!(ok.reports.is_empty());

    let bad_cids = [
        "content/raw-blake3-256.0123456789ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef",
        "content/raw-blake3-256.0123456789abcdef",
        "content/unknown-profile.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "",
    ];

    for bad in bad_cids {
        let mut fields = valid_fields();
        fields.insert(String::from("content_id"), json!(bad));
        let proj = project(&wrap_record(fields));
        assert!(!proj.projectable, "expected rejection for cid: {bad}");
        assert_eq!(proj.identity(), None);
        assert_eq!(proj.reports.len(), 1);
        assert_eq!(proj.reports[0].path, "content_id");
        assert_eq!(proj.reports[0].reason, Reason::TypeMismatch);
    }
}

#[test]
fn offline_replay_spoofed_host_and_filename_are_relocated_never_trusted() {
    let mut fields = valid_fields();
    fields.insert(String::from("host"), json!("attacker-host"));
    fields.insert(String::from("filename"), json!("innocent.txt"));

    let proj = project(&wrap_record(fields));
    assert!(proj.projectable);
    if let Some(view) = &proj.view {
        assert_eq!(view.host.as_deref(), Some("workstation-1"));
        assert_eq!(view.filename.as_deref(), Some("report.pdf"));
    } else {
        assert!(proj.view.is_some());
    }

    let report_pairs: Vec<(&str, Reason)> = proj
        .reports
        .iter()
        .map(|r| (r.path.as_str(), r.reason))
        .collect();
    assert_eq!(
        report_pairs,
        vec![
            ("host", Reason::Unconvertible),
            ("filename", Reason::Unconvertible),
        ]
    );
    if let Some(extras) = &proj.extras {
        assert_eq!(extras.get("host"), Some(&json!("attacker-host")));
        assert_eq!(extras.get("filename"), Some(&json!("innocent.txt")));
    } else {
        assert!(proj.extras.is_some());
    }
}

#[test]
fn offline_replay_non_object_extras_and_fields_block_projection_safely() {
    let malformed = json!({
        "schema_version": 1,
        "extras": [1, 2, 3],
        "fields": "not-a-map",
    });

    let proj = project(&malformed);
    assert!(!proj.projectable);
    assert_eq!(proj.identity(), None);
    assert!(
        proj.reports
            .iter()
            .any(|r| r.path == "$extras" && r.reason == Reason::TypeMismatch)
    );
    assert!(
        proj.reports
            .iter()
            .any(|r| r.path == "$fields" && r.reason == Reason::TypeMismatch)
    );
    if let Some(extras) = &proj.extras {
        assert!(extras.get("$relocated").is_some_and(Value::is_array));
    } else {
        assert!(proj.extras.is_some());
    }
}

#[test]
fn offline_replay_dollar_prefixed_unknown_field_and_non_array_relocated_preservation() {
    let mut fields = valid_fields();
    fields.insert(String::from("$injected"), json!("opaque"));
    let record = json!({
        "schema_version": 1,
        "fields": Value::Object(fields),
        "extras": {
            "$relocated": "producer-marker",
        },
    });

    let proj = project(&record);
    assert!(proj.projectable);
    assert_eq!(proj.reports.len(), 1);
    assert_eq!(proj.reports[0].path, "$injected");
    assert_eq!(proj.reports[0].reason, Reason::UnknownField);

    if let Some(extras) = &proj.extras {
        assert_eq!(
            extras.get("$relocated"),
            Some(&json!([
                "producer-marker",
                {
                    "path": "$injected",
                    "value": "opaque",
                    "reason": "unknown-field",
                }
            ]))
        );
    } else {
        assert!(proj.extras.is_some());
    }
}

#[test]
fn offline_replay_canonical_json_and_artifact_id_are_key_order_invariant() {
    let first = json!({
        "schema_version": 1,
        "fields": {
            "b": 2,
            "a": {"y": true, "x": "café"},
        },
        "extras": {},
    });
    let second = json!({
        "extras": {},
        "fields": {
            "a": {"x": "café", "y": true},
            "b": 2,
        },
        "schema_version": 1,
    });
    let tampered = json!({
        "extras": {},
        "fields": {
            "a": {"x": "cafe", "y": true},
            "b": 2,
        },
        "schema_version": 1,
    });

    assert_eq!(canonical_json(&first), canonical_json(&second));
    let id1 = artifact_id(&first);
    let id2 = artifact_id(&second);
    let id3 = artifact_id(&tampered);

    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
    assert!(id1.starts_with("sha256:"));
    assert_eq!(id1.len(), "sha256:".len() + 64);
}

#[test]
fn offline_replay_pins_archive_member_traversal_and_u64_overflow_boundaries() {
    // Pins current contract boundary: ArchiveMember::read does not reject `..`
    // traversal segments, embedded `!/` separators, or `offset + length` u64 overflow.
    let mut fields = valid_fields();
    fields.insert(
        String::from("locator"),
        json!("laptop/workstation-1/archives/backup.tar"),
    );
    fields.insert(
        String::from("archive_member"),
        json!({
            "path": "../escape!/spoof.txt",
            "offset": u64::MAX,
            "length": 1_u64,
        }),
    );

    let proj = project(&wrap_record(fields));
    assert!(proj.projectable);
    assert!(proj.reports.is_empty());
    if let Some(view) = &proj.view {
        assert_eq!(
            view.display_path.as_deref(),
            Some("/archives/backup.tar!/../escape!/spoof.txt")
        );
        assert_eq!(view.filename.as_deref(), Some("spoof.txt"));
        assert_eq!(
            derive_filename("/archives/backup.tar!/../escape!/spoof.txt").as_deref(),
            Some("spoof.txt")
        );
        if let Some(member) = &view.archive_member {
            assert_eq!(member.offset, u64::MAX);
            assert_eq!(member.length, 1);
            assert_eq!(member.offset.checked_add(member.length), None);
        } else {
            assert!(view.archive_member.is_some());
        }
    } else {
        assert!(proj.view.is_some());
    }
}

#[test]
fn offline_replay_pins_label_c0_rejection_and_bidi_override_boundary() {
    // C0 control character in signer blocks projection.
    let mut c0_fields = valid_fields();
    c0_fields.insert(String::from("signer"), json!("peer\ninjected"));
    let c0_proj = project(&wrap_record(c0_fields));
    assert!(!c0_proj.projectable);
    assert_eq!(c0_proj.reports[0].path, "signer");
    assert_eq!(c0_proj.reports[0].reason, Reason::TypeMismatch);

    // Over-length label (> MAX_LABEL_BYTES) blocks projection.
    let mut long_fields = valid_fields();
    long_fields.insert(
        String::from("namespace"),
        json!("a".repeat(MAX_LABEL_BYTES + 1)),
    );
    let long_proj = project(&wrap_record(long_fields));
    assert!(!long_proj.projectable);
    assert_eq!(long_proj.reports[0].path, "namespace");
    assert_eq!(long_proj.reports[0].reason, Reason::TypeMismatch);

    // Pins current boundary: Unicode bidi override (U+202E) is not treated as a control char.
    let mut bidi_fields = valid_fields();
    bidi_fields.insert(
        String::from("display_path"),
        json!("/docs/invoice_\u{202e}fdp.exe"),
    );
    let bidi_proj = project(&wrap_record(bidi_fields));
    assert!(bidi_proj.projectable);
    assert!(bidi_proj.reports.is_empty());
}
