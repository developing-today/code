//! Cross-module property-based tests for `cap_baseline`, `http_fetch_url`,
//! and `platform_declaration` in `id-caps` (Refs #20785, Refs #4403).
//!
//! Covers:
//! 1. `cap_baseline` length-framed SHA-256 `baseline_key` collision resistance
//!    and tamper detection (`key_is_current`).
//! 2. `cap_baseline` five re-baselining transitions (`establish`, `accept`,
//!    `accept_minus_denied`, `yolo_auto_accept`, `narrow`, `revoke_class`) and
//!    `BaselineStore` JSON round-trips.
//! 3. `cap_baseline` `evaluate_connect` fail-closed `uncomputable_diff` and
//!    `FirstConnect`/`SameReleaseAndTable`/`Proceed`/`Hold` verdict invariants.
//! 4. `http_fetch_url` `validate_http_fetch_entry` canonicalization, idempotence,
//!    and rejection of schemes, paths, credentials, wildcards, whitespace, and bad ports.
//! 5. `http_fetch_url` `http_fetch_entry_admits` / `http_fetch_source_admits` exact
//!    host/port binding, no implied subdomains, and non-http(s)/credential refusal.
//! 6. `http_fetch_url` bracketed IPv6 host normalization and port binding.
//! 7. `platform_declaration` Ed25519 sign/verify round-trips, deterministic 64-hex
//!    digests, and single-bit tamper rejection (`BadSignature`).
//! 8. `platform_declaration` validation refusal variants, stable `.code()` strings,
//!    forward-only epoch rule, and inclusive `is_expired_at` boundary.
//! 9. `platform_declaration` built-in `gemini` and `roc-world` platform fixtures
//!    under arbitrary keys, epochs, and timestamps.
//! 10. End-to-end cross-module invariant: signed `PlatformDeclaration` offering
//!     `http.fetch` -> `http_fetch_url` source validation/admission -> `cap_diff`
//!     and `BaselineStore` connect/narrowing lifecycle across epochs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_FS_READ_SELECTED,
    CLASS_NET_OUT,
};
use id_caps::cap_diff::message_set;
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits,
    normalize_http_fetch_host, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, PlatformRefusal, RESERVED_EXTENSIONS,
    SignedPlatformDeclaration, gemini_platform_declaration, roc_world_platform_declaration,
    validate_platform_declaration,
};
use id_caps::world_caps::{CATALOG, MAX_HTTP_FETCH_URL_BYTES, PROVIDER_REGISTRY};
use proptest::prelude::*;

const AT_1: &str = "2026-12-25T12:45:23Z";
const AT_2: &str = "2026-12-25T12:46:00Z";
const AT_3: &str = "2026-12-25T12:47:00Z";

fn arb_class_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = [
        CLASS_CHAT_READ,
        CLASS_CHAT_WRITE,
        CLASS_FS_READ_SELECTED,
        CLASS_NET_OUT,
    ];
    (0u8..16u8).prop_map(move |mask| {
        let mut out = BTreeSet::new();
        for (i, &cls) in pool.iter().enumerate() {
            if (mask & (1 << i)) != 0 {
                out.insert(cls.to_owned());
            }
        }
        out
    })
}

fn arb_dns_label() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9]{0,7}"
}

fn arb_hostname() -> impl Strategy<Value = String> {
    (arb_dns_label(), arb_dns_label()).prop_map(|(a, b)| format!("{a}.{b}.example"))
}

fn make_platform_decl(
    key: &SigningKey,
    platform: String,
    epoch: u64,
    issued_at: u64,
    expires_at: Option<u64>,
    offered: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform,
        identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at,
        expires_at,
        components: vec!["core-host".to_owned()],
        offered_capabilities: offered,
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Property 1: `CapBaseline` computes a 64-hex length-framed SHA-256 key,
    /// prevents cross-field concatenation collisions, and detects tampering via
    /// `key_is_current()`.
    #[test]
    fn prop_cap_baseline_key_length_framing_and_integrity(
        left in "[a-z0-9]{1,8}",
        mid in "[a-z0-9]{1,4}",
        right in "[a-z0-9]{1,8}",
        classes in arb_class_subset(),
        table_ver in 1u32..=10,
    ) {
        let w1 = format!("{left}{mid}");
        let r1 = right.clone();
        let w2 = left;
        let r2 = format!("{mid}{right}");
        prop_assume!(w1 != w2 || r1 != r2);

        let mut b1 = CapBaseline::establish(
            &w1,
            &r1,
            classes.clone(),
            table_ver,
            BaselineHistoryKind::Accept,
            AT_1,
        );
        let b2 = CapBaseline::establish(
            &w2,
            &r2,
            classes,
            table_ver,
            BaselineHistoryKind::Accept,
            AT_1,
        );

        prop_assert_eq!(b1.baseline_key.len(), 64);
        prop_assert!(b1.baseline_key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert!(b1.key_is_current());
        prop_assert!(b2.key_is_current());
        prop_assert_ne!(&b1.baseline_key, &b2.baseline_key);

        // Mutating a covered field without refreshing baseline_key invalidates key_is_current.
        b1.table_version = b1.table_version.wrapping_add(1);
        prop_assert!(!b1.key_is_current());
    }

    /// Property 2: All five `CapBaseline` transitions maintain `key_is_current()`,
    /// record accurate history entries, enforce narrowing & revocation rules, and
    /// round-trip through `BaselineStore` JSON serialization.
    #[test]
    fn prop_cap_baseline_five_transitions_and_history_invariants(
        initial in arb_class_subset(),
        next_set in arb_class_subset(),
        denied in arb_class_subset(),
        world_id in "[a-z][a-z0-9-]{1,10}",
    ) {
        let mut b = CapBaseline::establish(
            &world_id,
            "rel-1",
            initial.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Pin,
            AT_1,
        );
        prop_assert_eq!(b.history.len(), 1);
        prop_assert_eq!(b.history[0].kind, BaselineHistoryKind::Pin);
        prop_assert!(b.key_is_current());

        // Narrowing succeeds iff next_set is covered by initial and strictly different.
        let next_refs: BTreeSet<&str> = next_set.iter().map(String::as_str).collect();
        let covered = !b.evaluate(&next_refs).triggers();
        let strictly_different = next_refs != b.message_set();
        let narrowed = b.narrow("rel-2", next_set.clone(), CAP_CLASS_TABLE_VERSION, AT_2);
        prop_assert_eq!(narrowed, covered && strictly_different);
        prop_assert!(b.key_is_current());
        if narrowed {
            prop_assert_eq!(b.history.last().unwrap().kind, BaselineHistoryKind::Narrow);
        }

        // accept_minus_denied excludes every denied class from the remembered baseline.
        let denied_refs: BTreeSet<&str> = denied.iter().map(String::as_str).collect();
        b.accept_minus_denied(
            "rel-3",
            next_set.clone(),
            &denied_refs,
            CAP_CLASS_TABLE_VERSION,
            AT_2,
        );
        prop_assert!(b.key_is_current());
        for d in &denied {
            prop_assert!(!b.message_set().contains(d.as_str()));
        }

        // revoke_class removes an existing class and appends GrantPageEdit; absent returns false.
        let sample_present = b.message_set.first().cloned();
        if let Some(cls) = sample_present {
            prop_assert!(b.revoke_class(&cls, AT_3));
            prop_assert!(!b.message_set().contains(cls.as_str()));
            prop_assert_eq!(b.history.last().unwrap().kind, BaselineHistoryKind::GrantPageEdit);
            prop_assert!(!b.revoke_class(&cls, AT_3));
            prop_assert!(b.key_is_current());
        }

        // yolo_auto_accept updates baseline and appends YoloAutoAccept.
        b.yolo_auto_accept("rel-4", initial, CAP_CLASS_TABLE_VERSION, AT_3);
        prop_assert_eq!(b.history.last().unwrap().kind, BaselineHistoryKind::YoloAutoAccept);
        prop_assert!(b.key_is_current());

        // BaselineStore JSON round-trip preserves everything identically.
        let mut store = BaselineStore::new();
        store.insert(b);
        let json = serde_json::to_string(&store).unwrap();
        let restored: BaselineStore = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(restored, store);
    }

    /// Property 3: `evaluate_connect` handles first-connect, same-release short-circuit,
    /// covered proceed/narrowed, uncovered hold, and fail-closed `None` message_set.
    #[test]
    fn prop_cap_baseline_evaluate_connect_fail_closed_and_verdicts(
        base_set in arb_class_subset(),
        new_set in arb_class_subset(),
    ) {
        let new_refs: BTreeSet<&str> = new_set.iter().map(String::as_str).collect();

        // No baseline + None message_set fails closed with Hold(unknown).
        match evaluate_connect(None, "rel-a", None) {
            ConnectVerdict::Hold(diff) => prop_assert!(diff.has_unknown()),
            other => prop_assert!(false, "expected Hold(unknown), got {other:?}"),
        }

        // No baseline + Some message_set returns FirstConnect.
        match evaluate_connect(None, "rel-a", Some(&new_refs)) {
            ConnectVerdict::FirstConnect { message_set } => {
                let got: BTreeSet<String> = message_set.into_iter().collect();
                prop_assert_eq!(got, new_set.clone());
            }
            other => prop_assert!(false, "expected FirstConnect, got {other:?}"),
        }

        let baseline = CapBaseline::establish(
            "w1",
            "rel-a",
            base_set,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            AT_1,
        );

        // Same release + current table short-circuits.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), "rel-a", None),
            ConnectVerdict::SameReleaseAndTable
        );

        // Different release + None fails closed with Hold(unknown).
        match evaluate_connect(Some(&baseline), "rel-b", None) {
            ConnectVerdict::Hold(diff) => prop_assert!(diff.has_unknown()),
            other => prop_assert!(false, "expected Hold(unknown), got {other:?}"),
        }

        // Different release + Some agrees with baseline.evaluate().
        let expected_diff = baseline.evaluate(&new_refs);
        match evaluate_connect(Some(&baseline), "rel-b", Some(&new_refs)) {
            ConnectVerdict::Hold(diff) => {
                prop_assert!(expected_diff.triggers());
                prop_assert_eq!(diff, expected_diff);
            }
            ConnectVerdict::Proceed { narrowed, .. } => {
                prop_assert!(!expected_diff.triggers());
                prop_assert_eq!(narrowed, new_refs != baseline.message_set());
            }
            other => prop_assert!(false, "unexpected verdict {other:?}"),
        }
    }

    /// Property 4: `validate_http_fetch_entry` canonicalizes hostnames idempotently
    /// and rejects URLs, paths, userinfo, wildcards, whitespace, bad ports, and
    /// oversized strings.
    #[test]
    fn prop_http_fetch_url_entry_validation_and_canonical_normalization(
        host in arb_hostname(),
        trailing_dot in any::<bool>(),
        port in prop::option::of(1u16..=65535u16),
        bad_port in 65536u32..=131072u32,
    ) {
        let mut raw = host.clone();
        if trailing_dot {
            raw.push('.');
        }
        if let Some(p) = port {
            raw.push(':');
            raw.push_str(&p.to_string());
        }

        let canon = validate_http_fetch_entry(&raw).unwrap();
        let expected_host = host.to_ascii_lowercase();
        let expected = match port {
            Some(p) => format!("{expected_host}:{p}"),
            None => expected_host,
        };
        prop_assert_eq!(&canon, &expected);
        // Validation is idempotent.
        prop_assert_eq!(validate_http_fetch_entry(&canon).unwrap(), canon);

        // Reject forbidden forms.
        prop_assert!(validate_http_fetch_entry("").is_err());
        let bad_entry_1 = format!("https://{}", host);
        prop_assert!(validate_http_fetch_entry(&bad_entry_1).is_err());
        let bad_entry_2 = format!("{}/api", host);
        prop_assert!(validate_http_fetch_entry(&bad_entry_2).is_err());
        let bad_entry_3 = format!("user@{}", host);
        prop_assert!(validate_http_fetch_entry(&bad_entry_3).is_err());
        let bad_entry_4 = format!("*.{}", host);
        prop_assert!(validate_http_fetch_entry(&bad_entry_4).is_err());
        let bad_entry_5 = format!(" {}", host);
        prop_assert!(validate_http_fetch_entry(&bad_entry_5).is_err());
        let bad_entry_6 = format!("{}:{}", host, bad_port);
        prop_assert!(validate_http_fetch_entry(&bad_entry_6).is_err());
        prop_assert!(validate_http_fetch_entry(&"a".repeat(MAX_HTTP_FETCH_URL_BYTES + 1)).is_err());
    }

    /// Property 5: `http_fetch_entry_admits` and `http_fetch_source_admits` enforce
    /// exact normalized host matching (no subdomains), strict port binding, and
    /// reject non-http(s) schemes and URL credentials.
    #[test]
    fn prop_http_fetch_url_admission_exact_host_and_port_binding(
        host in arb_hostname(),
        use_https in any::<bool>(),
        custom_port in 1025u16..=65000u16,
    ) {
        prop_assume!(custom_port != 80 && custom_port != 443);
        let scheme = if use_https { "https" } else { "http" };
        let default_port = if use_https { 443u16 } else { 80u16 };

        let bare_entry = format!("{host}.");
        let port_entry = format!("{host}:{custom_port}");
        let src_bare = HttpFetchSource {
            entry: bare_entry.clone(),
            capture_lifetime_ms: Some(5_000),
        };
        let src_port = HttpFetchSource {
            entry: port_entry.clone(),
            capture_lifetime_ms: None,
        };

        let url_default = format!("{scheme}://{host}/v1/data");
        let url_explicit_default = format!("{scheme}://{host}:{default_port}/v1/data");
        let url_custom = format!("{scheme}://{host}:{custom_port}/v1/data");
        let url_sub = format!("{scheme}://sub.{host}/v1/data");
        let url_creds = format!("{scheme}://alice:secret@{host}/v1/data");
        let url_ftp = format!("ftp://{host}/v1/data");

        // Bare entry admits default port (implicit or explicit) only.
        prop_assert!(http_fetch_entry_admits(&bare_entry, &url_default));
        prop_assert_eq!(
            http_fetch_source_admits(&src_bare, &url_default),
            http_fetch_entry_admits(&bare_entry, &url_default)
        );
        prop_assert!(http_fetch_entry_admits(&bare_entry, &url_explicit_default));
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &url_custom));

        // Port entry admits only its explicit port.
        prop_assert!(http_fetch_source_admits(&src_port, &url_custom));
        prop_assert!(!http_fetch_source_admits(&src_port, &url_default));

        // No implied subdomains, no credentials, no non-http(s) schemes.
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &url_sub));
        prop_assert!(validate_http_fetch_url(&url_creds).is_err());
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &url_creds));
        prop_assert!(validate_http_fetch_url(&url_ftp).is_err());
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &url_ftp));
    }

    /// Property 6: Bracketed IPv6 allowlist entries normalize cleanly and enforce
    /// exact port matching.
    #[test]
    fn prop_http_fetch_url_ipv6_bracketed_port_handling(
        seg in 1u16..=0xfffeu16,
        port in 1025u16..=65000u16,
    ) {
        let host_upper = format!("[2001:DB8::{seg:X}]");
        let canon = validate_http_fetch_entry(&host_upper).unwrap();
        prop_assert_eq!(&canon, &normalize_http_fetch_host(&host_upper));

        let url_default = format!("https://{canon}/ping");
        let url_port = format!("https://{canon}:{port}/ping");
        prop_assert!(http_fetch_entry_admits(&host_upper, &url_default));
        prop_assert!(!http_fetch_entry_admits(&host_upper, &url_port));

        let with_port = format!("{host_upper}:{port}");
        prop_assert!(validate_http_fetch_entry(&with_port).is_ok());
        prop_assert!(http_fetch_entry_admits(&with_port, &url_port));
        prop_assert!(!http_fetch_entry_admits(&with_port, &url_default));
    }

    /// Property 7: `SignedPlatformDeclaration::sign` verifies under its own
    /// identity key, produces a deterministic 64-hex digest, and rejects any
    /// signature or payload tampering with `PlatformRefusal::BadSignature`.
    #[test]
    fn prop_platform_declaration_sign_verify_and_tamper_resistance(
        seed in prop::array::uniform32(any::<u8>()),
        platform in "[a-z][a-z0-9-]{1,12}",
        prev_epoch in 0u64..1_000,
        delta_epoch in 1u64..100,
        issued_at in 1_000u64..2_000_000_000,
        ttl in prop::option::of(1u64..86_400),
        flip_idx in 0usize..64,
        flip_bit in 0u8..8,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let epoch = prev_epoch + delta_epoch;
        let expires_at = ttl.map(|t| issued_at + t);
        let decl = make_platform_decl(
            &key,
            platform,
            epoch,
            issued_at,
            expires_at,
            vec!["time.now".to_owned(), "chat.history".to_owned()],
        );

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(Some(prev_epoch)), Ok(()));
        prop_assert_eq!(signed.digest(), decl.digest());
        prop_assert_eq!(signed.digest().len(), 64);

        // Single-bit signature tamper fails with BadSignature.
        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx] ^= 1u8 << flip_bit;
        prop_assert_eq!(bad_sig.verify_signature(), Err(PlatformRefusal::BadSignature));

        // Payload tamper (epoch) fails with BadSignature.
        let mut bad_payload = signed;
        bad_payload.declaration.epoch = bad_payload.declaration.epoch.wrapping_add(1);
        prop_assert_eq!(
            bad_payload.verify_signature(),
            Err(PlatformRefusal::BadSignature)
        );
    }

    /// Property 8: `validate_platform_declaration` enforces every refusal rule
    /// and stable `.code()`, and `is_expired_at` is inclusive of `expires_at`.
    #[test]
    fn prop_platform_declaration_validation_rejection_paths(
        seed in prop::array::uniform32(any::<u8>()),
        bad_ver in 2u32..=100,
        epoch in 1u64..500,
        issued_at in 100u64..1_000_000,
        ttl in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base = make_platform_decl(
            &key,
            "test-plat".to_owned(),
            epoch,
            issued_at,
            Some(issued_at + ttl),
            vec!["time.now".to_owned()],
        );
        prop_assert_eq!(validate_platform_declaration(&base, None), Ok(()));

        // Inclusive expiry boundary.
        prop_assert!(!base.is_expired_at(issued_at + ttl - 1));
        prop_assert!(base.is_expired_at(issued_at + ttl));
        prop_assert!(base.is_expired_at(issued_at + ttl + 1));

        // Unsupported format.
        let mut d = base.clone();
        d.format_version = bad_ver;
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::UnsupportedFormat(bad_ver));
        prop_assert_eq!(err.code(), "unsupported_format");

        // Empty platform name.
        let mut d = base.clone();
        d.platform = "   ".to_owned();
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::EmptyField("platform"));
        prop_assert_eq!(err.code(), "empty_field");

        // Epoch not forward.
        let err = validate_platform_declaration(&base, Some(epoch)).unwrap_err();
        prop_assert_eq!(err.clone(),
            PlatformRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            }
        );
        prop_assert_eq!(err.code(), "epoch_not_forward");

        // Expiry not after issue.
        let mut d = base.clone();
        d.expires_at = Some(issued_at);
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::ExpiryNotAfterIssue);
        prop_assert_eq!(err.code(), "expiry_not_after_issue");

        // Duplicate offered capability.
        let mut d = base.clone();
        d.offered_capabilities = vec!["time.now".to_owned(), "time.now".to_owned()];
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::DuplicateEntry("time.now".to_owned()));
        prop_assert_eq!(err.code(), "duplicate_entry");

        // Unknown capability (outside CATALOG).
        let mut d = base.clone();
        d.offered_capabilities = vec!["definitely.not.in.catalog".to_owned()];
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(),
            PlatformRefusal::UnknownCapability("definitely.not.in.catalog".to_owned())
        );
        prop_assert_eq!(err.code(), "unknown_capability");

        // Reserved extensions mismatch.
        let mut d = base;
        d.reserved_extensions.pop();
        let err = validate_platform_declaration(&d, None).unwrap_err();
        prop_assert_eq!(err.clone(), PlatformRefusal::ReservedExtensionsMismatch);
        prop_assert_eq!(err.code(), "reserved_extensions_mismatch");
    }

    /// Property 9: Built-in `gemini` and `roc-world` platform declarations sign,
    /// verify, validate, and stay distinct for arbitrary keys, epochs, and timestamps.
    #[test]
    fn prop_platform_declaration_builtin_fixtures_and_domain_uniqueness(
        seed in prop::array::uniform32(any::<u8>()),
        epoch in 1u64..10_000,
        issued_at in 1u64..2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());

        let gem = gemini_platform_declaration(id.clone(), epoch, issued_at);
        let roc = roc_world_platform_declaration(id, epoch, issued_at);

        let signed_gem = SignedPlatformDeclaration::sign(gem.clone(), &key);
        let signed_roc = SignedPlatformDeclaration::sign(roc.clone(), &key);

        prop_assert_eq!(signed_gem.verify_and_validate(Some(epoch - 1)), Ok(()));
        prop_assert_eq!(signed_roc.verify_and_validate(Some(epoch - 1)), Ok(()));
        prop_assert_ne!(signed_gem.digest(), signed_roc.digest());
        prop_assert!(!gem.is_expired_at(u64::MAX));
        prop_assert!(!roc.is_expired_at(u64::MAX));

        prop_assert_eq!(gem.component_count(), gem.components.len());
        prop_assert_eq!(roc.capability_count(), roc.offered_capabilities.len());
        for cap in &roc.offered_capabilities {
            prop_assert!(roc.offers_capability(cap));
            prop_assert!(CATALOG.contains(&cap.as_str()));
        }
        for comp in &gem.components {
            prop_assert!(gem.provides_component(comp));
        }
    }

    /// Property 10 (Cross-module): Signed `PlatformDeclaration` offering `http.fetch`
    /// gates `http_fetch_url` source admission and drives `BaselineStore` connect and
    /// automatic narrowing when a subsequent epoch drops `http.fetch`.
    #[test]
    fn prop_xmod_platform_http_fetch_offer_gates_cap_baseline_lifecycle(
        seed in prop::array::uniform32(any::<u8>()),
        host in arb_hostname(),
        epoch1 in 1u64..1_000,
        offer_fetch in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut caps_e1 = vec!["chat.history".to_owned()];
        if offer_fetch {
            caps_e1.push("http.fetch".to_owned());
        }
        let decl1 = make_platform_decl(&key, "edge-plat".to_owned(), epoch1, 1_700_000_000, None, caps_e1);
        let signed1 = SignedPlatformDeclaration::sign(decl1, &key);
        prop_assert_eq!(signed1.verify_and_validate(None), Ok(()));

        // Validate and admit an http.fetch source only when the platform offers http.fetch.
        let canonical_entry = validate_http_fetch_entry(&host).unwrap();
        let src = HttpFetchSource {
            entry: canonical_entry.clone(),
            capture_lifetime_ms: Some(10_000),
        };
        let target_url = format!("https://{canonical_entry}/state");
        let fetch_permitted = signed1.declaration.offers_capability("http.fetch")
            && http_fetch_source_admits(&src, &target_url);
        prop_assert_eq!(fetch_permitted, offer_fetch);

        // Map offered capabilities through cap_diff::message_set into BaselineStore.
        let declared1: BTreeSet<String> = signed1
            .declaration
            .offered_capabilities
            .iter()
            .cloned()
            .collect();
        let msg1_refs = message_set(&PROVIDER_REGISTRY, &declared1, &BTreeSet::new());
        let msg1_owned: BTreeSet<String> = msg1_refs.iter().map(|s| (*s).to_owned()).collect();

        let mut store = BaselineStore::new();
        let rel1 = signed1.digest();
        store.insert(CapBaseline::establish(
            "world-edge",
            &rel1,
            msg1_owned,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            AT_1,
        ));

        // Epoch 2 drops http.fetch (leaving chat.history only).
        let decl2 = make_platform_decl(
            &key,
            "edge-plat".to_owned(),
            epoch1 + 1,
            1_700_000_100,
            None,
            vec!["chat.history".to_owned()],
        );
        let signed2 = SignedPlatformDeclaration::sign(decl2, &key);
        prop_assert_eq!(signed2.verify_and_validate(Some(epoch1)), Ok(()));
        let rel2 = signed2.digest();
        prop_assert_ne!(&rel1, &rel2);

        let declared2: BTreeSet<String> = signed2
            .declaration
            .offered_capabilities
            .iter()
            .cloned()
            .collect();
        let msg2_refs = message_set(&PROVIDER_REGISTRY, &declared2, &BTreeSet::new());
        let verdict = evaluate_connect(store.get("world-edge"), &rel2, Some(&msg2_refs));
        match verdict {
            ConnectVerdict::Proceed { narrowed, .. } => {
                prop_assert_eq!(narrowed, offer_fetch);
            }
            other => prop_assert!(false, "expected Proceed, got {other:?}"),
        }

        // Apply automatic narrowing and verify net.out is no longer covered.
        let msg2_owned: BTreeSet<String> = msg2_refs.iter().map(|s| (*s).to_owned()).collect();
        let changed = store
            .get_mut("world-edge")
            .unwrap()
            .narrow(&rel2, msg2_owned, CAP_CLASS_TABLE_VERSION, AT_2);
        prop_assert_eq!(changed, offer_fetch);
        if offer_fetch {
            let re_add = store.evaluate("world-edge", &BTreeSet::from([CLASS_NET_OUT])).unwrap();
            prop_assert!(re_add.triggers());
        }
    }
}
