//! `WANTS_PROTOCOL.md` vs `id_caps::session_synth` drift-check contract tests.
//!
//! Pins the undocumented `session_synth` public surface:
//! - Pre-flight schema/protocol version, media type, and byte/count ceilings.
//! - Five NUL-terminated, pairwise-disjoint BLAKE3/Ed25519 domain tags.
//! - Constant-time 32-byte equality (`ct_eq_32`) and lowercase-only hex codecs
//!   (`hex_encode`, `hex_decode_32`, `hex_decode_64`).
//! - Bounded label validation (`validate_bounded_label`) rejecting empty,
//!   trimmed-whitespace, oversized, control, and U+2028/U+2029 inputs.
//! - `StorageScopeKind`, `StorageAccessMode`, and `StorageScopePolicy` lattice
//!   meet (`narrow`) and partition-digest isolation invariants.
//! - `BuiltinSurface` (6 surfaces), alias bridging (`platform_aliases_match`),
//!   deterministic `default_surface_identity`, and core conformance kit pass.
//! - `PreflightManifestError` and `SessionSynthError` `Display`/`Error`/`From`.

use std::collections::BTreeSet;
use std::error::Error as StdError;

use id_caps::session_synth::{
    BuiltinSurface, COMPOUND_EXFIL_USER_FS_PLUS_HTTP, MAX_PLATFORMS_PER_MANIFEST,
    MAX_PREFLIGHT_MANIFEST_BYTES, MAX_RELEASE_DIGEST_BYTES, MAX_WORLD_ID_BYTES,
    PREFLIGHT_MANIFEST_DIGEST_DOMAIN, PREFLIGHT_MANIFEST_SIGNING_DOMAIN, PREFLIGHT_MEDIA_TYPE,
    PREFLIGHT_PROTOCOL_VERSION, PreflightManifestError, SESSION_BUNDLE_DIGEST_DOMAIN,
    SESSION_RECEIPT_DIGEST_DOMAIN, SESSION_STORAGE_SCOPE_DOMAIN, SessionSynthError,
    StorageAccessMode, StorageScopeKind, StorageScopePolicy, SynthVerdict,
    WORLD_PREFLIGHT_SCHEMA_VERSION, all_builtin_surface_declarations, ct_eq_32,
    default_surface_identity, hex_decode_32, hex_decode_64, hex_encode, platform_aliases_match,
    validate_bounded_label, verify_all_builtin_surfaces_conformance,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

#[test]
fn session_synth_constants_and_domain_tags_are_pinned() {
    assert_eq!(WORLD_PREFLIGHT_SCHEMA_VERSION, 1);
    assert_eq!(PREFLIGHT_PROTOCOL_VERSION, 1);
    assert_eq!(
        PREFLIGHT_MEDIA_TYPE,
        "application/vnd.id.preflight+json; version=1"
    );
    assert_eq!(MAX_PREFLIGHT_MANIFEST_BYTES, 256 * 1024);
    assert_eq!(MAX_PLATFORMS_PER_MANIFEST, 32);
    assert_eq!(MAX_WORLD_ID_BYTES, 128);
    assert_eq!(MAX_RELEASE_DIGEST_BYTES, 128);
    assert_eq!(
        COMPOUND_EXFIL_USER_FS_PLUS_HTTP,
        "compound.exfiltration.user_fs_plus_http"
    );

    let domains: [&[u8]; 5] = [
        PREFLIGHT_MANIFEST_DIGEST_DOMAIN,
        PREFLIGHT_MANIFEST_SIGNING_DOMAIN,
        SESSION_BUNDLE_DIGEST_DOMAIN,
        SESSION_RECEIPT_DIGEST_DOMAIN,
        SESSION_STORAGE_SCOPE_DOMAIN,
    ];
    let mut seen = BTreeSet::new();
    for tag in domains {
        assert!(!tag.is_empty(), "domain tag must be non-empty");
        assert_eq!(
            tag.last().copied(),
            Some(0),
            "domain tag must be NUL-terminated"
        );
        assert!(seen.insert(tag), "domain tags must be pairwise disjoint");
    }
    assert_eq!(seen.len(), 5);
}

#[test]
fn hex_codecs_enforce_lowercase_and_exact_lengths() {
    let bytes_32 = [0xab_u8; 32];
    let encoded_32 = hex_encode(&bytes_32);
    assert_eq!(encoded_32.len(), 64);
    assert_eq!(hex_decode_32(&encoded_32, "digest"), Ok(bytes_32));

    let upper_32 = encoded_32.to_ascii_uppercase();
    assert!(matches!(
        hex_decode_32(&upper_32, "digest"),
        Err(PreflightManifestError::InvalidField {
            field: "digest",
            ..
        })
    ));
    assert!(matches!(
        hex_decode_32("deadbeef", "digest"),
        Err(PreflightManifestError::InvalidField {
            field: "digest",
            ..
        })
    ));

    let bytes_64 = [0xcd_u8; 64];
    let encoded_64 = hex_encode(&bytes_64);
    assert_eq!(encoded_64.len(), 128);
    assert_eq!(hex_decode_64(&encoded_64, "sig"), Ok(bytes_64));

    let upper_64 = encoded_64.to_ascii_uppercase();
    assert!(matches!(
        hex_decode_64(&upper_64, "sig"),
        Err(PreflightManifestError::InvalidField { field: "sig", .. })
    ));
    assert!(matches!(
        hex_decode_64(&encoded_32, "sig"),
        Err(PreflightManifestError::InvalidField { field: "sig", .. })
    ));
}

#[test]
fn validate_bounded_label_rejects_invalid_shapes() {
    assert_eq!(
        validate_bounded_label("world-alpha-01", "world_id", 128),
        Ok(())
    );
    assert!(validate_bounded_label("", "world_id", 128).is_err());
    assert!(validate_bounded_label(" leading", "world_id", 128).is_err());
    assert!(validate_bounded_label("trailing ", "world_id", 128).is_err());
    assert!(validate_bounded_label("a\nb", "world_id", 128).is_err());
    assert!(validate_bounded_label("a\0b", "world_id", 128).is_err());
    assert!(validate_bounded_label("a\u{2028}b", "world_id", 128).is_err());
    assert!(validate_bounded_label("a\u{2029}b", "world_id", 128).is_err());
    assert!(validate_bounded_label("12345", "world_id", 4).is_err());
}

#[test]
fn storage_scope_ordering_wire_names_and_partition_isolation() {
    assert!(StorageScopeKind::PerWorldUser < StorageScopeKind::PerWorld);
    assert!(StorageScopeKind::PerWorld < StorageScopeKind::PerUser);
    assert!(StorageAccessMode::Ro < StorageAccessMode::Rw);

    for scope in [
        StorageScopeKind::PerWorldUser,
        StorageScopeKind::PerWorld,
        StorageScopeKind::PerUser,
    ] {
        assert_eq!(
            StorageScopeKind::from_wire_name(scope.wire_name()),
            Some(scope)
        );
    }
    assert_eq!(StorageScopeKind::from_wire_name("unknown"), None);

    for mode in [StorageAccessMode::Ro, StorageAccessMode::Rw] {
        assert_eq!(
            StorageAccessMode::from_wire_name(mode.wire_name()),
            Some(mode)
        );
    }
    assert_eq!(StorageAccessMode::from_wire_name("write"), None);

    let user_a = [0x11_u8; 32];
    let user_b = [0x22_u8; 32];

    let pwu = StorageScopePolicy::new(
        StorageScopeKind::PerWorldUser,
        StorageAccessMode::Rw,
        Some(1024),
        Some(10),
    );
    assert_ne!(
        pwu.partition_digest("world-1", &user_a),
        pwu.partition_digest("world-1", &user_b)
    );
    assert_ne!(
        pwu.partition_digest("world-1", &user_a),
        pwu.partition_digest("world-2", &user_a)
    );

    let pw = StorageScopePolicy::new(
        StorageScopeKind::PerWorld,
        StorageAccessMode::Ro,
        None,
        None,
    );
    assert_eq!(
        pw.partition_digest("world-1", &user_a),
        pw.partition_digest("world-1", &user_b)
    );
    assert_ne!(
        pw.partition_digest("world-1", &user_a),
        pw.partition_digest("world-2", &user_a)
    );

    let pu = StorageScopePolicy::new(StorageScopeKind::PerUser, StorageAccessMode::Ro, None, None);
    assert_eq!(
        pu.partition_digest("world-1", &user_a),
        pu.partition_digest("world-2", &user_a)
    );
    assert_ne!(
        pu.partition_digest("world-1", &user_a),
        pu.partition_digest("world-1", &user_b)
    );
}

#[test]
fn builtin_surfaces_aliases_identities_and_conformance_pass() {
    assert_eq!(BuiltinSurface::ALL.len(), 11);

    let mut seen_names = BTreeSet::new();
    let mut seen_aliases = BTreeSet::new();
    let mut seen_identities = BTreeSet::new();

    for surface in BuiltinSurface::ALL {
        let name = surface.canonical_name();
        let alias = surface.app_manifest_alias();
        assert!(seen_names.insert(name));
        assert!(seen_aliases.insert(alias));
        assert_eq!(BuiltinSurface::parse(name), Some(surface));
        assert_eq!(BuiltinSurface::parse(alias), Some(surface));
        assert!(platform_aliases_match(name, alias));
        assert!(platform_aliases_match(alias, name));

        let id_a = default_surface_identity(surface);
        let id_b = default_surface_identity(surface);
        assert_eq!(id_a, id_b);
        assert!(seen_identities.insert(id_a.0));
    }

    assert_eq!(
        BuiltinSurface::parse("roc-ssh"),
        Some(BuiltinSurface::CliTerminal)
    );
    assert_eq!(
        BuiltinSurface::parse("roc-telnet"),
        Some(BuiltinSurface::CliTerminal)
    );
    assert!(platform_aliases_match("cli_terminal", "roc-ssh"));
    assert!(platform_aliases_match("cli_terminal", "roc-telnet"));
    assert!(!platform_aliases_match("roc-ssh", "roc-telnet"));
    assert!(!platform_aliases_match("web_html", "web_wasm"));

    let identity = default_surface_identity(BuiltinSurface::WebHtml);
    let decls = all_builtin_surface_declarations(identity, 1, 1_700_000_000);
    assert_eq!(decls.len(), 11);

    let reports =
        verify_all_builtin_surfaces_conformance(identity, 1, 1_700_000_000, &PROVIDER_REGISTRY);
    assert_eq!(reports.len(), 11);
    for report in &reports {
        assert!(
            report.all_passed(),
            "built-in surface failed core conformance"
        );
    }
}

#[test]
fn error_types_and_synth_verdict_implement_expected_traits() {
    let manifest_err = PreflightManifestError::UnsupportedVersion {
        field: "schema_version",
        found: 99,
        expected: WORLD_PREFLIGHT_SCHEMA_VERSION,
    };
    let manifest_msg = format!("{manifest_err}");
    assert!(!manifest_msg.is_empty());
    let _: &dyn StdError = &manifest_err;

    let synth_err = SessionSynthError::from(manifest_err);
    let synth_msg = format!("{synth_err}");
    assert!(!synth_msg.is_empty());
    let _: &dyn StdError = &synth_err;

    assert_ne!(SynthVerdict::Start, SynthVerdict::Refused);
    assert_ne!(SynthVerdict::StartDegraded, SynthVerdict::RequiresConsent);
}

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        prop::option::of(0_u64..1_000_000_u64),
        prop::option::of(0_u64..10_000_u64),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

proptest! {
    #[test]
    fn prop_ct_eq_32_matches_equality_and_detects_single_bit_flips(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
        byte_idx in 0_usize..32_usize,
        bit_idx in 0_u8..8_u8,
    ) {
        prop_assert!(ct_eq_32(&a, &a));
        prop_assert_eq!(ct_eq_32(&a, &b), a == b);
        prop_assert_eq!(ct_eq_32(&a, &b), ct_eq_32(&b, &a));

        let mut flipped = a;
        flipped[byte_idx] ^= 1_u8 << bit_idx;
        prop_assert!(!ct_eq_32(&a, &flipped));
    }

    #[test]
    fn prop_hex_roundtrip_32_and_64(
        bytes32 in any::<[u8; 32]>(),
        bytes64 in prop::collection::vec(any::<u8>(), 64),
    ) {
        let enc32 = hex_encode(&bytes32);
        prop_assert_eq!(enc32.len(), 64);
        prop_assert_eq!(hex_decode_32(&enc32, "p32"), Ok(bytes32));

        let mut arr64 = [0_u8; 64];
        arr64.copy_from_slice(&bytes64);
        let enc64 = hex_encode(&arr64);
        prop_assert_eq!(enc64.len(), 128);
        prop_assert_eq!(hex_decode_64(&enc64, "p64"), Ok(arr64));
    }

    #[test]
    fn prop_storage_scope_narrow_is_commutative_associative_idempotent_non_widening(
        a in arb_storage_policy(),
        b in arb_storage_policy(),
        c in arb_storage_policy(),
    ) {
        let ab = a.narrow(&b);
        let ba = b.narrow(&a);
        prop_assert_eq!(&ab, &ba);

        let aa = a.narrow(&a);
        prop_assert_eq!(&aa, &a);

        let ab_c = ab.narrow(&c);
        let a_bc = a.narrow(&b.narrow(&c));
        prop_assert_eq!(&ab_c, &a_bc);

        prop_assert!(ab.scope <= a.scope && ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode && ab.mode <= b.mode);
    }

    #[test]
    fn prop_validate_bounded_label_accepts_non_empty_ascii_tokens(
        s in "[a-zA-Z0-9._-]{1,64}",
    ) {
        prop_assert_eq!(validate_bounded_label(&s, "prop_label", 64), Ok(()));
    }
}
