//! Cross-module property-based tests for `platform_declaration`,
//! `library_manifest`, and `abuse_terms` invariants in `id-caps`.
//!
//! Run 91 (`014848z`) additive producer audit batch.
//! Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::platform_declaration::{
    PlatformDeclaration, PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::world_caps::PRODUCTION_CATALOG_ENTRIES;
use proptest::prelude::*;

const VALID_CATALOG_REQS: &[&str] = &[
    "RocCap",
    "records.read",
    "time.now",
    "chat.say",
    "world.info",
];

/// The production catalog version a requirement name currently carries;
/// manifest pins are valid only at exactly this version (#5956 §1).
fn catalog_version(name: &str) -> u32 {
    PRODUCTION_CATALOG_ENTRIES
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.version)
        .expect("VALID_CATALOG_REQS names catalog entries")
}

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn make_platform_decl(
    key: &SigningKey,
    epoch: u64,
    issued_at: u64,
    use_roc_world: bool,
) -> PlatformDeclaration {
    let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
    if use_roc_world {
        roc_world_platform_declaration(identity, epoch, issued_at)
    } else {
        gemini_platform_declaration(identity, epoch, issued_at)
    }
}

fn render_manifest(
    name: &str,
    version: &str,
    kind: &str,
    build_mode: &str,
    reqs: &[(&str, Option<u32>)],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "library \"{name}\" version=\"{version}\" {{");
    let _ = writeln!(out, "    kind \"{kind}\"");
    let _ = writeln!(out, "    build-mode \"{build_mode}\"");
    let _ = writeln!(out, "    hash \"blake3:9f2a\"");
    let _ = writeln!(out, "    license \"MIT\"");
    if !reqs.is_empty() {
        let _ = writeln!(out, "    platform {{");
        for (req, pin) in reqs {
            if let Some(ver) = pin {
                let _ = writeln!(out, "        requires \"{req}\" version={ver}");
            } else {
                let _ = writeln!(out, "        requires \"{req}\"");
            }
        }
        let _ = writeln!(out, "    }}");
    }
    let _ = writeln!(out, "}}");
    out
}

proptest! {
    /// Property 1: `PlatformDeclaration` canonical bytes and digest are
    /// deterministic, `SignedPlatformDeclaration::sign` verifies under its own
    /// identity, and tampering or wrong-key signing fails with `BadSignature`.
    #[test]
    fn prop_platform_declaration_canonical_digest_and_sign_verify_roundtrip(
        seed_byte in 1_u8..=250_u8,
        epoch in 1_u64..=100_000_u64,
        issued_at in 1_000_000_u64..=2_000_000_000_u64,
        use_roc_world in any::<bool>(),
    ) {
        let key = signing_key(seed_byte);
        let wrong_key = signing_key(seed_byte.wrapping_add(1));
        let decl = make_platform_decl(&key, epoch, issued_at, use_roc_world);

        let bytes_a = decl.canonical_bytes();
        let bytes_b = decl.canonical_bytes();
        prop_assert_eq!(bytes_a, bytes_b);

        let digest_a = decl.digest();
        let digest_b = decl.digest();
        prop_assert_eq!(&digest_a, &digest_b);
        prop_assert_eq!(digest_a.len(), 64);
        prop_assert!(digest_a.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert_eq!(signed.digest(), digest_a);
        prop_assert_eq!(signed.verify_and_validate(None), Ok(()));

        let mut tampered = signed.clone();
        tampered.declaration.epoch = epoch.saturating_add(1);
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));

        let wrong_signed = SignedPlatformDeclaration::sign(decl, &wrong_key);
        prop_assert_eq!(
            wrong_signed.verify_and_validate(None),
            Err(PlatformRefusal::BadSignature)
        );
    }

    /// Property 2: Forward-only epoch enforcement and expiry validation /
    /// `is_expired_at` boundary semantics hold for all combinations.
    #[test]
    fn prop_platform_declaration_epoch_monotonicity_and_expiry_bounds(
        epoch in 0_u64..=500_u64,
        prev_epoch in 0_u64..=500_u64,
        issued_at in 100_u64..=10_000_u64,
        expires_at in 0_u64..=20_000_u64,
        now_secs in 0_u64..=25_000_u64,
    ) {
        let key = signing_key(7);
        let mut decl = make_platform_decl(&key, epoch, issued_at, true);

        let epoch_res = validate_platform_declaration(&decl, Some(prev_epoch));
        if epoch > prev_epoch {
            prop_assert_eq!(epoch_res, Ok(()));
        } else {
            prop_assert_eq!(
                epoch_res,
                Err(PlatformRefusal::EpochNotForward {
                    previous: prev_epoch,
                    offered: epoch,
                })
            );
        }

        prop_assert!(!decl.is_expired_at(now_secs));

        decl.expires_at = Some(expires_at);
        let exp_res = validate_platform_declaration(&decl, None);
        if expires_at > issued_at {
            prop_assert_eq!(exp_res, Ok(()));
        } else {
            prop_assert_eq!(exp_res, Err(PlatformRefusal::ExpiryNotAfterIssue));
        }
        prop_assert_eq!(decl.is_expired_at(now_secs), now_secs >= expires_at);
    }

    /// Property 3: Invalid format versions, unknown capabilities, duplicate
    /// entries, and reserved-extension drift are refused with stable codes.
    #[test]
    fn prop_platform_declaration_refuses_bad_format_unknown_cap_duplicates_and_reserved_drift(
        bad_format in 2_u32..=100_u32,
        suffix in 0_u16..=1000_u16,
    ) {
        let key = signing_key(11);
        let base = make_platform_decl(&key, 5, 1_700_000_000, false);

        let mut bad_fmt = base.clone();
        bad_fmt.format_version = bad_format;
        let fmt_err = validate_platform_declaration(&bad_fmt, None);
        prop_assert_eq!(fmt_err, Err(PlatformRefusal::UnsupportedFormat(bad_format)));
        prop_assert_eq!(PlatformRefusal::UnsupportedFormat(bad_format).code(), "unsupported_format");

        let mut unknown = base.clone();
        let bogus = format!("unknown.cap.{suffix}");
        unknown.offered_capabilities.push(bogus.clone());
        let unk_err = validate_platform_declaration(&unknown, None);
        prop_assert_eq!(unk_err, Err(PlatformRefusal::UnknownCapability(bogus)));

        let mut dup = base.clone();
        if let Some(first) = dup.components.first().cloned() {
            dup.components.push(first.clone());
            prop_assert_eq!(
                validate_platform_declaration(&dup, None),
                Err(PlatformRefusal::DuplicateEntry(first))
            );
        }

        let mut drifted = base;
        drifted.reserved_extensions.pop();
        prop_assert_eq!(
            validate_platform_declaration(&drifted, None),
            Err(PlatformRefusal::ReservedExtensionsMismatch)
        );
        prop_assert_eq!(
            PlatformRefusal::ReservedExtensionsMismatch.code(),
            "reserved_extensions_mismatch"
        );
    }

    /// Property 4: Pure `LibraryManifest` documents parse cleanly across all
    /// non-URL kinds and build modes with zero requirements and migrations.
    #[test]
    fn prop_library_manifest_pure_roundtrip_across_kinds_and_build_modes(
        lib_idx in 0_u16..=500_u16,
        major in 0_u8..=9_u8,
        minor in 0_u8..=20_u8,
        patch in 0_u8..=50_u8,
        kind_idx in 0_u8..2_u8,
        mode_idx in 0_u8..3_u8,
    ) {
        let name = format!("pure-lib-{lib_idx}");
        let version = format!("{major}.{minor}.{patch}");
        let (kind_str, expected_kind) = if kind_idx == 0 {
            ("dll-library", LibraryKind::DllLibrary)
        } else {
            ("source-library", LibraryKind::SourceLibrary)
        };
        let (mode_str, expected_mode) = match mode_idx {
            0 => ("dll", BuildMode::Dll),
            1 => ("compile-in", BuildMode::CompileIn),
            _ => ("dual", BuildMode::Dual),
        };

        let text = render_manifest(&name, &version, kind_str, mode_str, &[]);
        // Kind and build mode must agree (#5969 §5): dll mode goes with a
        // dll-library, compile-in with a source-library, dual with either.
        // Mismatched pairs now fail closed at parse instead of parsing.
        let agrees = matches!(
            (expected_kind, expected_mode),
            (LibraryKind::DllLibrary, BuildMode::Dll | BuildMode::Dual)
                | (LibraryKind::SourceLibrary, BuildMode::CompileIn | BuildMode::Dual)
        );
        if !agrees {
            prop_assert!(
                LibraryManifest::parse(&text).is_err(),
                "mismatched kind/build-mode must fail closed"
            );
            return Ok(());
        }
        match LibraryManifest::parse(&text) {
            Ok(parsed) => {
                prop_assert_eq!(parsed.name.as_str(), name.as_str());
                prop_assert_eq!(parsed.version.as_str(), version.as_str());
                prop_assert_eq!(parsed.kind, expected_kind);
                prop_assert_eq!(parsed.kind.as_str(), kind_str);
                prop_assert_eq!(parsed.build_mode, expected_mode);
                prop_assert_eq!(parsed.build_mode.as_str(), mode_str);
                prop_assert!(parsed.is_pure());
                prop_assert!(!parsed.has_migrations());
                prop_assert!(!parsed.is_url_library());
            }
            Err(err) => {
                prop_assert!(false, "expected pure manifest to parse, got {err}");
            }
        }
    }

    /// Property 5: `LibraryManifest` requirements and optional version pins
    /// round-trip faithfully, `is_pure()` matches emptiness, and unknown
    /// catalog entries fail closed.
    #[test]
    fn prop_library_manifest_requirements_pinning_and_unknown_catalog_fail_closed(
        mask in 0_u8..32_u8,
        pin_mask in 0_u8..32_u8,
        pin_ver in 1_u32..=5_u32,
        bogus_id in 0_u16..=500_u16,
    ) {
        let mut reqs: Vec<(&str, Option<u32>)> = Vec::new();
        let mut expected_names: BTreeSet<&str> = BTreeSet::new();
        for (bit, &cap_name) in VALID_CATALOG_REQS.iter().enumerate() {
            if (mask & (1_u8 << bit)) != 0 {
                // A pin is only meaningful at the catalog's own version:
                // the parser now fail-closes on any other pin (#5956 §1),
                // so valid manifests pin the catalog version. pin_ver is
                // exercised separately below as the wrong-pin case.
                let pin = if (pin_mask & (1_u8 << bit)) != 0 {
                    Some(catalog_version(cap_name))
                } else {
                    None
                };
                reqs.push((cap_name, pin));
                expected_names.insert(cap_name);
            }
        }

        let text = render_manifest("cap-lib", "1.2.3", "source-library", "compile-in", &reqs);
        match LibraryManifest::parse(&text) {
            Ok(parsed) => {
                prop_assert_eq!(parsed.is_pure(), reqs.is_empty());
                prop_assert_eq!(parsed.requirement_names(), expected_names);
                for (cap_name, pin) in &reqs {
                    prop_assert!(parsed.requires(cap_name));
                    prop_assert_eq!(parsed.pinned_version(cap_name), *pin);
                }
            }
            Err(err) => {
                prop_assert!(false, "expected valid manifest to parse, got {err}");
            }
        }

        // A pin that differs from the catalog version fails closed (#5956 §1).
        if let Some((cap_name, _)) = reqs.iter().find(|(_, pin)| pin.is_some()) {
            if pin_ver != catalog_version(cap_name) {
                let wrong_pin_reqs: Vec<(&str, Option<u32>)> =
                    vec![(cap_name, Some(pin_ver))];
                let wrong_pin_text = render_manifest(
                    "cap-lib",
                    "1.2.3",
                    "source-library",
                    "compile-in",
                    &wrong_pin_reqs,
                );
                prop_assert!(LibraryManifest::parse(&wrong_pin_text).is_err());
            }
        }

        let bogus_name = format!("bogus.cap.{bogus_id}");
        let mut bad_reqs: Vec<(&str, Option<u32>)> = reqs;
        bad_reqs.push((bogus_name.as_str(), None));
        let bad_text = render_manifest(
            "cap-lib",
            "1.2.3",
            "source-library",
            "compile-in",
            &bad_reqs,
        );
        prop_assert!(LibraryManifest::parse(&bad_text).is_err());
    }

    /// Property 6: Missing or duplicated required fields in a library manifest
    /// fail closed on parse.
    #[test]
    fn prop_library_manifest_duplicate_or_missing_required_fields_fail_closed(
        omit_idx in 0_u8..4_u8,
        dup_idx in 0_u8..4_u8,
        lib_num in 0_u16..=200_u16,
    ) {
        let fields = [
            "    kind \"source-library\"",
            "    build-mode \"compile-in\"",
            "    hash \"blake3:9f2a\"",
            "    license \"MIT\"",
        ];

        let mut missing = format!("library \"m-{lib_num}\" version=\"1.0.0\" {{\n");
        for (idx, line) in fields.iter().enumerate() {
            if idx != usize::from(omit_idx) {
                let _ = writeln!(missing, "{line}");
            }
        }
        missing.push_str("}\n");
        prop_assert!(LibraryManifest::parse(&missing).is_err());

        let mut duplicated = format!("library \"d-{lib_num}\" version=\"1.0.0\" {{\n");
        for (idx, line) in fields.iter().enumerate() {
            let _ = writeln!(duplicated, "{line}");
            if idx == usize::from(dup_idx) {
                let _ = writeln!(duplicated, "{line}");
            }
        }
        duplicated.push_str("}\n");
        prop_assert!(LibraryManifest::parse(&duplicated).is_err());
    }

    /// Property 7: `RateTerms::validate` and `AbuseTerms::validate` enforce
    /// exact lower/upper bounds and the `burst >= window_secs` refill invariant.
    #[test]
    fn prop_abuse_terms_rate_terms_validation_boundary_invariants(
        burst in 0_u32..=(MAX_BURST + 500),
        window_secs in 0_u32..=(MAX_WINDOW_SECS + 500),
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let terms = AbuseTerms { chat: rate };
        let expected_ok = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;

        prop_assert_eq!(rate.validate().is_ok(), expected_ok);
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);
    }

    /// Property 8: Valid `RateTerms` produce positive `frames_per_sec`, exact
    /// `frame_burst`, zero byte caps, and symmetric `AbusePolicy` buckets.
    #[test]
    fn prop_abuse_terms_bucket_limits_and_chat_policy_invariants(
        window_secs in 1_u32..=MAX_WINDOW_SECS,
        extra_burst in 0_u32..=5_000_u32,
    ) {
        let burst = window_secs.saturating_add(extra_burst).min(MAX_BURST);
        let rate = RateTerms::new(burst, window_secs);
        prop_assert!(rate.validate().is_ok());

        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let policy = AbuseTerms { chat: rate }.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    /// Property 9: `AbuseTerms` round-trips through JSON, defaults `{}` to the
    /// historical chat cap, and rejects unknown fields at both object levels.
    #[test]
    fn prop_abuse_terms_serde_json_roundtrip_and_deny_unknown_fields(
        window_secs in 1_u32..=MAX_WINDOW_SECS,
        extra_burst in 0_u32..=2_000_u32,
        extra_val in 0_u32..=100_u32,
    ) {
        let burst = window_secs.saturating_add(extra_burst).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        match serde_json::to_string(&terms) {
            Ok(json) => match serde_json::from_str::<AbuseTerms>(&json) {
                Ok(decoded) => prop_assert_eq!(decoded, terms),
                Err(err) => prop_assert!(false, "AbuseTerms decode failed: {err}"),
            },
            Err(err) => prop_assert!(false, "AbuseTerms encode failed: {err}"),
        }

        match serde_json::from_str::<AbuseTerms>("{}") {
            Ok(defaulted) => {
                prop_assert_eq!(defaulted.chat.burst, DEFAULT_CHAT_BURST);
                prop_assert_eq!(defaulted.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
            }
            Err(err) => prop_assert!(false, "default JSON decode failed: {err}"),
        }

        let unknown_outer = format!(
            "{{\"chat\":{{\"burst\":{burst},\"window_secs\":{window_secs}}},\"extra\":{extra_val}}}"
        );
        prop_assert!(serde_json::from_str::<AbuseTerms>(&unknown_outer).is_err());

        let unknown_inner = format!(
            "{{\"chat\":{{\"burst\":{burst},\"window_secs\":{window_secs},\"extra\":{extra_val}}}}}"
        );
        prop_assert!(serde_json::from_str::<AbuseTerms>(&unknown_inner).is_err());
    }

    /// Property 10: Cross-module admission gate combining signed
    /// `PlatformDeclaration`, parsed `LibraryManifest`, and validated
    /// `AbuseTerms`: admission succeeds iff the declaration verifies with a
    /// forward epoch, the platform offers every manifest requirement, and the
    /// chat abuse terms validate.
    #[test]
    fn prop_xmod_platform_declaration_library_manifest_and_abuse_terms_admission_gate(
        prev_epoch in 1_u64..=10_u64,
        offered_epoch in 1_u64..=15_u64,
        use_roc_world in any::<bool>(),
        burst in 1_u32..=120_u32,
        window_secs in 1_u32..=60_u32,
    ) {
        let key = signing_key(33);
        let decl = make_platform_decl(&key, offered_epoch, 1_700_000_000, use_roc_world);
        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        let platform_ok = signed.verify_and_validate(Some(prev_epoch)).is_ok();
        prop_assert_eq!(platform_ok, offered_epoch > prev_epoch);

        let reqs = [("time.now", Some(1)), ("chat.say", None)];
        let text = render_manifest("world-chat-lib", "1.0.0", "source-library", "compile-in", &reqs);
        let Ok(manifest) = LibraryManifest::parse(&text) else {
            prop_assert!(false, "world-chat-lib manifest should parse");
            return Ok(());
        };
        let caps_offered = manifest
            .requirement_names()
            .into_iter()
            .all(|cap| decl.offers_capability(cap));
        prop_assert_eq!(caps_offered, use_roc_world);

        let abuse = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        let abuse_ok = abuse.validate().is_ok();
        prop_assert_eq!(abuse_ok, burst >= window_secs);

        let admitted = platform_ok && caps_offered && abuse_ok;
        prop_assert_eq!(
            admitted,
            (offered_epoch > prev_epoch) && use_roc_world && (burst >= window_secs)
        );
    }
}
