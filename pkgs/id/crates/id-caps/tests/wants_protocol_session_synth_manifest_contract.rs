//! Contract tests pinning `id_caps::session_synth::manifest` storage scope
//! lattices, `WorldPreflightManifest` build/validate/digest/signature invariants,
//! canonical JSON & CBOR roundtrips, RFC 9110 `ETag`/`If-None-Match`, and
//! fail-closed `PreflightManifestError` paths.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 3. Response Events and Error Codes`)
//! vs `pkgs/id/crates/id-caps/src/session_synth/manifest.rs`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::session_synth::{
    BuiltinSurface, MAX_PREFLIGHT_MANIFEST_BYTES, PREFLIGHT_PROTOCOL_VERSION,
    PreflightManifestError, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    WORLD_PREFLIGHT_SCHEMA_VERSION, WorldPreflightManifest, default_surface_identity,
    web_html_platform_declaration,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

fn sample_manifest() -> Result<WorldPreflightManifest, PreflightManifestError> {
    let requirements = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![
            CapExpr::Atom {
                cap: String::from("Ui"),
                params: BTreeMap::new(),
            },
            CapExpr::Atom {
                cap: String::from("RocJson"),
                params: BTreeMap::new(),
            },
        ]),
        optional: Vec::new(),
    };

    let mut host_ceiling = CapOfferSet::default();
    host_ceiling.caps.insert(String::from("Ui"), BTreeMap::new());
    host_ceiling
        .caps
        .insert(String::from("RocJson"), BTreeMap::new());
    host_ceiling
        .caps
        .insert(String::from("Line"), BTreeMap::new());

    let decl = web_html_platform_declaration(
        default_surface_identity(BuiltinSurface::WebHtml),
        1,
        1_700_000_000,
    );
    let storage = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        Some(1_048_576),
        Some(64),
    );

    WorldPreflightManifest::build(
        "world-alpha",
        "sha256:0123456789abcdef",
        PurityLevel::L1Pure,
        vec![String::from("web_html"), String::from("web_html")],
        &requirements,
        &host_ceiling,
        None,
        vec![decl],
        Some(storage),
        &PROVIDER_REGISTRY,
    )
}

#[test]
fn storage_scope_kind_and_access_mode_wire_names_and_ordering_hold() {
    assert!(StorageScopeKind::PerWorldUser < StorageScopeKind::PerWorld);
    assert!(StorageScopeKind::PerWorld < StorageScopeKind::PerUser);
    assert!(StorageAccessMode::Ro < StorageAccessMode::Rw);

    let scopes = [
        (StorageScopeKind::PerWorldUser, "per-world-user"),
        (StorageScopeKind::PerWorld, "per-world"),
        (StorageScopeKind::PerUser, "per-user"),
    ];
    for (kind, wire) in scopes {
        assert_eq!(kind.wire_name(), wire);
        assert_eq!(StorageScopeKind::from_wire_name(wire), Some(kind));
    }
    assert_eq!(StorageScopeKind::from_wire_name("per_user"), None);
    assert_eq!(StorageScopeKind::from_wire_name(""), None);

    let modes = [(StorageAccessMode::Ro, "ro"), (StorageAccessMode::Rw, "rw")];
    for (mode, wire) in modes {
        assert_eq!(mode.wire_name(), wire);
        assert_eq!(StorageAccessMode::from_wire_name(wire), Some(mode));
    }
    assert_eq!(StorageAccessMode::from_wire_name("read-write"), None);
}

#[test]
fn storage_scope_policy_narrow_takes_lattice_meet_and_partition_digest_isolates_scopes() {
    let wide = StorageScopePolicy::new(
        StorageScopeKind::PerUser,
        StorageAccessMode::Rw,
        Some(10_000),
        None,
    );
    let narrow_input = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Ro,
        Some(4_096),
        Some(16),
    );

    let met = wide.narrow(&narrow_input);
    assert_eq!(met.scope, StorageScopeKind::PerWorld);
    assert_eq!(met.mode, StorageAccessMode::Ro);
    assert_eq!(met.max_bytes, Some(4_096));
    assert_eq!(met.max_files, Some(16));
    assert_eq!(met.disclosure, met.default_disclosure());
    assert!(met.disclosure.contains("per-world"));
    assert!(met.disclosure.contains("read-only"));
    assert!(met.disclosure.contains("max_bytes=4096"));
    assert!(met.disclosure.contains("max_files=16"));

    let pk_a = [0x11_u8; 32];
    let pk_b = [0x22_u8; 32];

    // PerWorldUser isolates on both world_id and user_pk.
    let pwu = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Ro,
        None,
        None,
    );
    assert_ne!(
        pwu.partition_digest("w1", &pk_a),
        pwu.partition_digest("w2", &pk_a)
    );
    assert_ne!(
        pwu.partition_digest("w1", &pk_a),
        pwu.partition_digest("w1", &pk_b)
    );

    // PerWorld ignores user_pk but isolates by world_id.
    let pw = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Ro,
        None,
        None,
    );
    assert_eq!(
        pw.partition_digest("w1", &pk_a),
        pw.partition_digest("w1", &pk_b)
    );
    assert_ne!(
        pw.partition_digest("w1", &pk_a),
        pw.partition_digest("w2", &pk_a)
    );

    // PerUser ignores world_id but isolates by user_pk.
    let pu = StorageScopePolicy::new(
        StorageScopeKind::PerUser,
        StorageAccessMode::Ro,
        None,
        None,
    );
    assert_eq!(
        pu.partition_digest("w1", &pk_a),
        pu.partition_digest("w2", &pk_a)
    );
    assert_ne!(
        pu.partition_digest("w1", &pk_a),
        pu.partition_digest("w1", &pk_b)
    );

    // Access mode separates Ro vs Rw partition digests.
    let pu_rw = StorageScopePolicy::new(
        StorageScopeKind::PerUser,
        StorageAccessMode::Rw,
        None,
        None,
    );
    assert_ne!(
        pu.partition_digest("w1", &pk_a),
        pu_rw.partition_digest("w1", &pk_a)
    );
}

#[test]
fn world_preflight_manifest_build_canonical_json_cbor_and_etag_roundtrip() {
    let manifest_res = sample_manifest();
    assert!(manifest_res.is_ok());
    let Ok(manifest) = manifest_res else {
        return;
    };

    assert_eq!(manifest.schema_version, WORLD_PREFLIGHT_SCHEMA_VERSION);
    assert_eq!(manifest.protocol_version, PREFLIGHT_PROTOCOL_VERSION);
    assert_eq!(manifest.supported_platforms, vec![String::from("web_html")]);
    assert_eq!(manifest.manifest_digest_hex().len(), 64);
    assert!(manifest.verify_digest().is_ok());
    assert!(manifest.validate(&PROVIDER_REGISTRY).is_ok());

    // Canonical JSON roundtrip.
    let json_res = manifest.to_canonical_json();
    assert!(json_res.is_ok());
    if let Ok(json) = json_res {
        let parsed = WorldPreflightManifest::from_canonical_json(&json, &PROVIDER_REGISTRY);
        assert_eq!(parsed, Ok(manifest.clone()));
    }

    // Canonical CBOR roundtrip.
    let cbor_res = manifest.to_canonical_cbor();
    assert!(cbor_res.is_ok());
    if let Ok(cbor) = cbor_res {
        let parsed = WorldPreflightManifest::from_canonical_cbor(&cbor, &PROVIDER_REGISTRY);
        assert_eq!(parsed, Ok(manifest.clone()));
    }

    // RFC 9110 ETag and If-None-Match semantics.
    let etag = manifest.etag();
    assert_eq!(etag, format!("\"{}\"", manifest.manifest_digest_hex()));
    assert!(manifest.matches_if_none_match("*"));
    assert!(manifest.matches_if_none_match(&etag));
    assert!(manifest.matches_if_none_match(&format!("W/{etag}")));
    assert!(manifest.matches_if_none_match(&format!(
        "\"{}\", {etag}",
        "0".repeat(64)
    )));
    assert!(!manifest.matches_if_none_match(manifest.manifest_digest_hex()));
    assert!(!manifest.matches_if_none_match(&format!("w/{etag}")));
    assert!(!manifest.matches_if_none_match(&format!("\"{}\"", "0".repeat(64))));
}

#[test]
fn world_preflight_manifest_sign_verify_and_tamper_detection() {
    let manifest_res = sample_manifest();
    assert!(manifest_res.is_ok());
    let Ok(mut manifest) = manifest_res else {
        return;
    };

    let signing_key = SigningKey::from_bytes(&[0x42_u8; 32]);
    assert!(manifest.sign(&signing_key).is_ok());
    assert!(manifest.signature.is_some());
    assert!(manifest.verify_signature().is_ok());

    // Tampering a signed field invalidates both digest and signature verification.
    let mut tampered = manifest;
    tampered.world_id = String::from("world-beta");
    assert!(tampered.verify_digest().is_err());
    assert!(tampered.verify_signature().is_err());
}

#[test]
fn world_preflight_manifest_enforces_payload_size_and_fail_closed_validation() {
    let oversized_json = " ".repeat(MAX_PREFLIGHT_MANIFEST_BYTES + 1);
    assert_eq!(
        WorldPreflightManifest::from_canonical_json(&oversized_json, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::PayloadTooLarge {
            bytes: MAX_PREFLIGHT_MANIFEST_BYTES + 1,
            max: MAX_PREFLIGHT_MANIFEST_BYTES,
        })
    );

    let oversized_cbor = vec![0_u8; MAX_PREFLIGHT_MANIFEST_BYTES + 1];
    assert_eq!(
        WorldPreflightManifest::from_canonical_cbor(&oversized_cbor, &PROVIDER_REGISTRY),
        Err(PreflightManifestError::PayloadTooLarge {
            bytes: MAX_PREFLIGHT_MANIFEST_BYTES + 1,
            max: MAX_PREFLIGHT_MANIFEST_BYTES,
        })
    );

    // Empty world_id fails closed with InvalidField.
    let empty_reqs = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    let empty_world = WorldPreflightManifest::build(
        "",
        "sha256:0123456789abcdef",
        PurityLevel::L1Pure,
        vec![String::from("web_html")],
        &empty_reqs,
        &CapOfferSet::default(),
        None,
        Vec::new(),
        None,
        &PROVIDER_REGISTRY,
    );
    assert!(matches!(
        empty_world,
        Err(PreflightManifestError::InvalidField {
            field: "world_id",
            ..
        })
    ));

    // Unregistered / wildcard capability fails closed with DisallowedCapability.
    let bad_reqs = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::Atom {
            cap: String::from("RegistryProbe"),
            params: BTreeMap::new(),
        },
        optional: Vec::new(),
    };
    let disallowed = WorldPreflightManifest::build(
        "world-alpha",
        "sha256:0123456789abcdef",
        PurityLevel::L1Pure,
        vec![String::from("web_html")],
        &bad_reqs,
        &CapOfferSet::default(),
        None,
        Vec::new(),
        None,
        &PROVIDER_REGISTRY,
    );
    assert!(matches!(
        disallowed,
        Err(PreflightManifestError::DisallowedCapability { .. })
    ));
}
