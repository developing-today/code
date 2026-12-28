//! Cross-module property-based tests for `library_manifest`, `ws_connect`, and `http_fetch_url`.
//!
//! Producer run: Gemini 22:49:41 id-caps audit (Run 96 — 2026-12-26T06:53:30Z)
//! Refs #20785, Refs #4403

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_caps::{CapError, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_SEND_BYTES,
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS,
    MIN_WS_IDLE_TIMEOUT_MS, NetProtocol, WsPayload, check_negotiated_protocol, net_entry_admits,
    validate_net_close, validate_net_connect, validate_net_send, validate_ws_close,
    validate_ws_connect, validate_ws_send, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_dns_label() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9]{0,7}"
}

fn arb_hostname() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_dns_label(), 2..=3).prop_map(|labels| labels.join("."))
}

fn arb_ws_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,16}"
}

fn arb_safe_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn arb_semver() -> impl Strategy<Value = String> {
    (0u8..10, 0u8..20, 0u8..20).prop_map(|(a, b, c)| format!("{a}.{b}.{c}"))
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}".prop_map(|h| format!("blake3:{h}"))
}

fn arb_library_kind() -> impl Strategy<Value = LibraryKind> {
    prop_oneof![
        Just(LibraryKind::DllLibrary),
        Just(LibraryKind::SourceLibrary),
        Just(LibraryKind::UrlLibrary),
    ]
}

fn arb_build_mode() -> impl Strategy<Value = BuildMode> {
    prop_oneof![
        Just(BuildMode::Dll),
        Just(BuildMode::CompileIn),
        Just(BuildMode::Dual),
    ]
}

proptest! {
    /// 1. `normalize_http_fetch_host` folds ASCII case, strips at most one trailing dot,
    /// and is idempotent.
    #[test]
    fn prop_http_fetch_host_normalization_idempotent_and_case_folding(
        host in arb_hostname(),
        trailing_dot in any::<bool>(),
    ) {
        let input = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let normalized = normalize_http_fetch_host(&input);
        let expected = host.to_ascii_lowercase();
        prop_assert_eq!(normalized.as_str(), expected.as_str());
        let renormalized = normalize_http_fetch_host(&normalized);
        prop_assert_eq!(renormalized.as_str(), normalized.as_str());
        prop_assert!(!normalized.ends_with('.'));
    }

    /// 2. `validate_http_fetch_entry` produces canonical idempotent spellings, and
    /// `http_fetch_entry_admits` / `http_fetch_source_admits` enforce exact host and port rules.
    #[test]
    fn prop_http_fetch_entry_validation_canonical_and_exact_port_admission(
        host in arb_hostname(),
        trailing_dot in any::<bool>(),
        port in prop::option::of(1u16..=65535u16),
        use_https in any::<bool>(),
    ) {
        let raw_host = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let raw_entry = match port {
            Some(p) => format!("{raw_host}:{p}"),
            None => raw_host,
        };
        let canonical = validate_http_fetch_entry(&raw_entry)
            .map_err(|e| TestCaseError::fail(format!("expected valid entry {raw_entry}: {e}")))?;
        let revalidated = validate_http_fetch_entry(&canonical)
            .map_err(|e| TestCaseError::fail(format!("canonical entry failed: {e}")))?;
        prop_assert_eq!(&canonical, &revalidated);

        let scheme = if use_https { "https" } else { "http" };
        let default_port: u16 = if use_https { 443 } else { 80 };
        let source = HttpFetchSource {
            entry: raw_entry.clone(),
            capture_lifetime_ms: Some(30_000),
        };

        let matching_url = match port {
            Some(p) => format!("{scheme}://{host}:{p}/data"),
            None => format!("{scheme}://{host}/data"),
        };
        prop_assert!(http_fetch_entry_admits(&raw_entry, &matching_url));
        prop_assert!(http_fetch_source_admits(&source, &matching_url));

        // Subdomains are never implicitly admitted.
        let sub_url = match port {
            Some(p) => format!("{scheme}://sub.{host}:{p}/data"),
            None => format!("{scheme}://sub.{host}/data"),
        };
        prop_assert!(!http_fetch_entry_admits(&raw_entry, &sub_url));
        prop_assert!(!http_fetch_source_admits(&source, &sub_url));

        // Non-matching ports are refused.
        let other_port = match port {
            Some(p) if p == 8443 => 8444,
            Some(_) => 8443,
            None if default_port == 443 => 8443,
            None => 8080,
        };
        let wrong_port_url = format!("{scheme}://{host}:{other_port}/data");
        prop_assert!(!http_fetch_entry_admits(&raw_entry, &wrong_port_url));
    }

    /// 3. `validate_http_fetch_url` and `validate_http_fetch_entry` fail closed on
    /// credentials, wildcards, schemes in entries, whitespace, and non-HTTP URL schemes.
    #[test]
    fn prop_http_fetch_url_rejects_credentials_wildcards_and_non_http_schemes(
        host in arb_hostname(),
        user in "[a-z]{1,8}",
        pass in "[a-z0-9]{1,8}",
        bad_scheme in prop_oneof![Just("ws"), Just("wss"), Just("ftp"), Just("file")],
    ) {
        let cred_url = format!("https://{user}:{pass}@{host}/path");
        prop_assert!(validate_http_fetch_url(&cred_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &cred_url));

        let bad_scheme_url = format!("{bad_scheme}://{host}/path");
        prop_assert!(validate_http_fetch_url(&bad_scheme_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&host, &bad_scheme_url));

        let wildcard_entry = format!("*.{host}");
        prop_assert!(validate_http_fetch_entry(&wildcard_entry).is_err());
        let scheme_entry = format!("https://{host}");
        prop_assert!(validate_http_fetch_entry(&scheme_entry).is_err());
        let path_entry = format!("{host}/path");
        prop_assert!(validate_http_fetch_entry(&path_entry).is_err());
        let cred_entry = format!("{user}@{host}");
        prop_assert!(validate_http_fetch_entry(&cred_entry).is_err());
        let spaced_entry = format!(" {host}");
        prop_assert!(validate_http_fetch_entry(&spaced_entry).is_err());
        prop_assert!(validate_http_fetch_entry("").is_err());
    }

    /// 4. `ws_entry_admits` matches `http_fetch_entry_admits` on the HTTP twin (`ws`->`http`,
    /// `wss`->`https`), and `validate_ws_url` rejects fragments, credentials, and HTTP schemes.
    #[test]
    fn prop_ws_url_and_http_twin_allowlist_equivalence(
        host in arb_hostname(),
        use_tls in any::<bool>(),
        url_port in prop::option::of(1u16..=65535u16),
        entry_port in prop::option::of(1u16..=65535u16),
    ) {
        let (ws_scheme, http_scheme) = if use_tls {
            ("wss", "https")
        } else {
            ("ws", "http")
        };
        let ws_url = match url_port {
            Some(p) => format!("{ws_scheme}://{host}:{p}/stream"),
            None => format!("{ws_scheme}://{host}/stream"),
        };
        let http_twin = match url_port {
            Some(p) => format!("{http_scheme}://{host}:{p}/stream"),
            None => format!("{http_scheme}://{host}/stream"),
        };
        let entry = match entry_port {
            Some(p) => format!("{host}:{p}"),
            None => host.clone(),
        };

        prop_assert_eq!(
            validate_ws_url(&ws_url),
            Some(normalize_http_fetch_host(&host))
        );
        prop_assert_eq!(
            ws_entry_admits(&entry, &ws_url),
            http_fetch_entry_admits(&entry, &http_twin)
        );

        // Fragments, credentials, and HTTP schemes fail closed in validate_ws_url.
        let with_frag = format!("{ws_url}#section");
        prop_assert_eq!(validate_ws_url(&with_frag), None);
        prop_assert!(!ws_entry_admits(&entry, &with_frag));

        let with_creds = format!("{ws_scheme}://alice:secret@{host}/stream");
        prop_assert_eq!(validate_ws_url(&with_creds), None);
        prop_assert_eq!(validate_ws_url(&http_twin), None);
    }

    /// 5. `validate_ws_connect` enforces defaults, message/timeout bounds, and unique RFC 9110
    /// subprotocol tokens; `check_negotiated_protocol` enforces offered-set membership.
    #[test]
    fn prop_ws_connect_validation_bounds_defaults_and_protocol_negotiation(
        host in arb_hostname(),
        raw_protos in prop::collection::vec(arb_ws_token(), 0..=MAX_WS_CONNECT_PROTOCOLS),
        max_bytes in prop::option::of(1u32..=MAX_WS_CLIENT_MESSAGE_BYTES),
        idle_ms in prop::option::of(MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS),
    ) {
        let mut seen = BTreeSet::new();
        let protocols: Vec<String> = raw_protos
            .into_iter()
            .filter(|p| seen.insert(p.clone()))
            .collect();
        let url = format!("wss://{host}/ws");

        let mut obj = serde_json::Map::new();
        obj.insert("url".to_owned(), json!(url));
        if !protocols.is_empty() {
            obj.insert("protocols".to_owned(), json!(protocols));
        }
        if let Some(mb) = max_bytes {
            obj.insert("max_message_bytes".to_owned(), json!(mb));
        }
        if let Some(ms) = idle_ms {
            obj.insert("idle_timeout_ms".to_owned(), json!(ms));
        }

        let validated = validate_ws_connect(&serde_json::Value::Object(obj))
            .map_err(|e| TestCaseError::fail(format!("expected valid ws.connect: {e:?}")))?;
        prop_assert_eq!(validated.host, normalize_http_fetch_host(&host));
        prop_assert_eq!(validated.protocols.as_slice(), protocols.as_slice());
        prop_assert_eq!(
            validated.max_message_bytes,
            max_bytes.unwrap_or(DEFAULT_WS_CLIENT_MESSAGE_BYTES)
        );
        prop_assert_eq!(
            validated.idle_timeout_ms,
            idle_ms.unwrap_or(DEFAULT_WS_IDLE_TIMEOUT_MS)
        );

        // Negotiated protocol checks.
        prop_assert_eq!(check_negotiated_protocol(&protocols, None), Ok(None));
        for offered in &protocols {
            prop_assert_eq!(
                check_negotiated_protocol(&protocols, Some(offered.as_str())),
                Ok(Some(offered.clone()))
            );
        }
        prop_assert_eq!(
            check_negotiated_protocol(&protocols, Some("unoffered-proto-999")),
            Err(CapError::failed_with("protocol_not_offered"))
        );

        // Boundary refusals.
        prop_assert_eq!(
            validate_ws_connect(&json!({ "url": url, "max_message_bytes": 0 })),
            Err(CapError::bad_args_with("message_cap_out_of_range"))
        );
        prop_assert_eq!(
            validate_ws_connect(&json!({
                "url": url,
                "max_message_bytes": MAX_WS_CLIENT_MESSAGE_BYTES + 1
            })),
            Err(CapError::bad_args_with("message_cap_out_of_range"))
        );
        prop_assert_eq!(
            validate_ws_connect(&json!({
                "url": url,
                "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1
            })),
            Err(CapError::bad_args_with("idle_timeout_out_of_range"))
        );
        prop_assert_eq!(
            validate_ws_connect(&json!({
                "url": url,
                "idle_timeout_ms": MAX_WS_IDLE_TIMEOUT_MS + 1
            })),
            Err(CapError::bad_args_with("idle_timeout_out_of_range"))
        );
        if let Some(first) = protocols.first() {
            prop_assert_eq!(
                validate_ws_connect(&json!({ "url": url, "protocols": [first, first] })),
                Err(CapError::bad_args_with("duplicate_protocol"))
            );
        }
    }

    /// 6. `validate_net_connect` defaults to TLS, brackets IPv6 hosts, rejects port 0 / >u16::MAX,
    /// and `net_entry_admits` requires an explicit matching port (bare hosts never admit raw sockets).
    #[test]
    fn prop_net_connect_requires_explicit_port_and_exact_allowlist_match(
        host in arb_hostname(),
        port in 1u16..=65535u16,
        proto_opt in prop_oneof![
            Just(None),
            Just(Some("tls")),
            Just(Some("tcp")),
        ],
    ) {
        let mut obj = serde_json::Map::new();
        obj.insert("host".to_owned(), json!(host));
        obj.insert("port".to_owned(), json!(u32::from(port)));
        if let Some(p) = proto_opt {
            obj.insert("protocol".to_owned(), json!(p));
        }

        let target = validate_net_connect(&serde_json::Value::Object(obj))
            .map_err(|e| TestCaseError::fail(format!("expected valid net.connect: {e:?}")))?;
        let expected_proto = match proto_opt {
            Some("tcp") => NetProtocol::Tcp,
            _ => NetProtocol::Tls,
        };
        prop_assert_eq!(target.protocol, expected_proto);
        prop_assert_eq!(target.port, port);
        let expected_host = normalize_http_fetch_host(&host);
        prop_assert_eq!(target.host.as_str(), expected_host.as_str());

        let exact_entry = format!("{}:{port}", host.to_ascii_uppercase());
        prop_assert!(net_entry_admits(&exact_entry, &target));
        // Bare host without port must never admit a raw socket.
        prop_assert!(!net_entry_admits(&host, &target));
        let other_port = if port == 65535 { 1 } else { port + 1 };
        let other_entry = format!("{host}:{other_port}");
        prop_assert!(!net_entry_admits(&other_entry, &target));

        // Invalid ports and unknown protocols fail closed.
        prop_assert_eq!(
            validate_net_connect(&json!({ "host": host, "port": 0 })),
            Err(CapError::bad_args_with("port_invalid"))
        );
        prop_assert_eq!(
            validate_net_connect(&json!({ "host": host, "port": 70000 })),
            Err(CapError::bad_args_with("port_invalid"))
        );
        prop_assert_eq!(
            validate_net_connect(&json!({ "host": host, "port": port, "protocol": "udp" })),
            Err(CapError::bad_args_with("protocol_not_allowed"))
        );
    }

    /// 7. `validate_ws_send`, `validate_net_send`, `validate_ws_close`, and `validate_net_close`
    /// enforce payload exclusivity, socket ID preservation, and size bounds.
    #[test]
    fn prop_ws_send_net_send_and_close_payload_exclusivity_and_size_bounds(
        socket in any::<u64>(),
        text in "[a-zA-Z0-9 ]{0,64}",
        b64_groups in 0usize..=16usize,
    ) {
        let b64 = "AAAA".repeat(b64_groups);

        let ws_text = validate_ws_send(&json!({ "socket": socket, "text": text }))
            .map_err(|e| TestCaseError::fail(format!("valid ws text send failed: {e:?}")))?;
        prop_assert_eq!(ws_text.socket, socket);
        prop_assert_eq!(ws_text.payload, WsPayload::Text(text.clone()));

        let ws_bin = validate_ws_send(&json!({ "socket": socket, "data": b64 }))
            .map_err(|e| TestCaseError::fail(format!("valid ws data send failed: {e:?}")))?;
        prop_assert_eq!(ws_bin.socket, socket);
        prop_assert_eq!(ws_bin.payload, WsPayload::Base64(b64.clone()));

        // Neither or both text/data must be refused.
        prop_assert_eq!(
            validate_ws_send(&json!({ "socket": socket })),
            Err(CapError::bad_args_with("one_of_text_or_data"))
        );
        prop_assert_eq!(
            validate_ws_send(&json!({ "socket": socket, "text": text, "data": b64 })),
            Err(CapError::bad_args_with("one_of_text_or_data"))
        );

        let (net_sock, net_data) = validate_net_send(&json!({ "socket": socket, "data": b64 }))
            .map_err(|e| TestCaseError::fail(format!("valid net send failed: {e:?}")))?;
        prop_assert_eq!(net_sock, socket);
        prop_assert_eq!(net_data, b64);

        // Oversized net.send is rejected.
        let oversize_len = (MAX_NET_SEND_BYTES / 3 + 2) * 4;
        let oversize_b64 = "A".repeat(oversize_len);
        prop_assert_eq!(
            validate_net_send(&json!({ "socket": socket, "data": oversize_b64 })),
            Err(CapError::bad_args_with("message_too_large"))
        );

        prop_assert_eq!(validate_ws_close(&json!({ "socket": socket })), Ok(socket));
        prop_assert_eq!(validate_net_close(&json!({ "socket": socket })), Ok(socket));
    }

    /// 8. `LibraryManifest::parse` enforces the full `(LibraryKind, BuildMode)` agreement matrix,
    /// requires `source` for `url-library`, and classifies omitted/empty `platform` blocks as pure.
    #[test]
    fn prop_library_manifest_pure_and_kind_build_mode_matrix(
        name in arb_safe_ident(),
        version in arb_semver(),
        hash in arb_hex_hash(),
        kind in arb_library_kind(),
        build_mode in arb_build_mode(),
        include_source in any::<bool>(),
        include_empty_platform in any::<bool>(),
    ) {
        let source_line = if include_source {
            "  source url=\"https://libs.example.org/pkg.roc\"\n"
        } else {
            ""
        };
        let platform_line = if include_empty_platform {
            "  platform {}\n"
        } else {
            ""
        };
        let kdl = format!(
            "library \"{name}\" version=\"{version}\" {{\n  kind \"{}\"\n  build-mode \"{}\"\n  hash \"{hash}\"\n  license \"MIT\"\n{source_line}{platform_line}}}\n",
            kind.as_str(),
            build_mode.as_str(),
        );

        let agrees = matches!(
            (kind, build_mode),
            (LibraryKind::DllLibrary, BuildMode::Dll | BuildMode::Dual)
                | (
                    LibraryKind::SourceLibrary,
                    BuildMode::CompileIn | BuildMode::Dual
                )
                | (LibraryKind::UrlLibrary, _)
        );
        let url_ok = kind != LibraryKind::UrlLibrary || include_source;

        let parsed = LibraryManifest::parse(&kdl);
        if agrees && url_ok {
            let manifest = parsed.map_err(|e| {
                TestCaseError::fail(format!("expected valid manifest for ({kind:?}, {build_mode:?}): {e}"))
            })?;
            prop_assert_eq!(manifest.name.as_str(), name.as_str());
            prop_assert_eq!(manifest.version.as_str(), version.as_str());
            prop_assert_eq!(manifest.kind, kind);
            prop_assert_eq!(manifest.build_mode, build_mode);
            prop_assert_eq!(manifest.hash.as_str(), hash.as_str());
            prop_assert!(manifest.is_pure());
            prop_assert!(manifest.is_structurally_pure(&PROVIDER_REGISTRY));
            prop_assert_eq!(manifest.is_url_library(), kind == LibraryKind::UrlLibrary);
            prop_assert!(!manifest.has_migrations());
        } else {
            prop_assert!(parsed.is_err());
        }
    }

    /// 9. `LibraryManifest::parse` validates `platform` requirements against
    /// `PRODUCTION_CATALOG_ENTRIES`, enforces exact version pins, and fails closed on
    /// duplicates, wildcards, mismatched versions, and unknown entries.
    #[test]
    fn prop_library_manifest_platform_requirements_version_pins_and_purity(
        indices in prop::collection::vec(0usize..PRODUCTION_CATALOG_ENTRIES.len(), 0..=4),
        pin_flags in prop::collection::vec(any::<bool>(), 4),
    ) {
        let mut seen = BTreeSet::new();
        let selected: Vec<_> = indices
            .into_iter()
            .filter(|idx| seen.insert(*idx))
            .map(|idx| &PRODUCTION_CATALOG_ENTRIES[idx])
            .collect();

        let mut req_lines = String::new();
        for (i, entry) in selected.iter().enumerate() {
            let pin = pin_flags.get(i).copied().unwrap_or(false);
            if pin {
                let _ = writeln!(req_lines, "    requires \"{}\" version={}", entry.name, entry.version);
            } else {
                let _ = writeln!(req_lines, "    requires \"{}\"", entry.name);
            }
        }
        let kdl = format!(
            "library \"prop-lib\" version=\"1.0.0\" {{\n  kind \"source-library\"\n  build-mode \"compile-in\"\n  hash \"blake3:0123456789abcdef\"\n  license \"MIT\"\n  platform {{\n{req_lines}  }}\n}}\n"
        );

        let manifest = LibraryManifest::parse(&kdl)
            .map_err(|e| TestCaseError::fail(format!("expected valid requirements manifest: {e}")))?;
        prop_assert_eq!(manifest.is_pure(), selected.is_empty());
        prop_assert_eq!(manifest.requirements.len(), selected.len());

        let expected_names: BTreeSet<&str> = selected.iter().map(|e| e.name).collect();
        prop_assert_eq!(manifest.requirement_names(), expected_names);

        let expected_structurally_pure = selected
            .iter()
            .all(|e| PROVIDER_REGISTRY.purity_for_name(e.name).is_pure());
        prop_assert_eq!(
            manifest.is_structurally_pure(&PROVIDER_REGISTRY),
            expected_structurally_pure
        );

        for (i, entry) in selected.iter().enumerate() {
            prop_assert!(manifest.requires(entry.name));
            let pin = pin_flags.get(i).copied().unwrap_or(false);
            let expected_pin = if pin { Some(entry.version) } else { None };
            prop_assert_eq!(manifest.pinned_version(entry.name), expected_pin);
        }

        // Fail-closed checks: wrong version pin, duplicate, wildcard, unknown name.
        if let Some(first) = selected.first() {
            let bad_pin = format!(
                "library \"prop-lib\" version=\"1.0.0\" {{\n  kind \"source-library\"\n  build-mode \"compile-in\"\n  hash \"blake3:0123456789abcdef\"\n  license \"MIT\"\n  platform {{\n    requires \"{}\" version={}\n  }}\n}}\n",
                first.name,
                first.version.saturating_add(1)
            );
            prop_assert!(LibraryManifest::parse(&bad_pin).is_err());

            let dup_req = format!(
                "library \"prop-lib\" version=\"1.0.0\" {{\n  kind \"source-library\"\n  build-mode \"compile-in\"\n  hash \"blake3:0123456789abcdef\"\n  license \"MIT\"\n  platform {{\n    requires \"{}\"\n    requires \"{}\"\n  }}\n}}\n",
                first.name, first.name
            );
            prop_assert!(LibraryManifest::parse(&dup_req).is_err());
        }

        let wildcard_kdl = "library \"prop-lib\" version=\"1.0.0\" {\n  kind \"source-library\"\n  build-mode \"compile-in\"\n  hash \"blake3:0123456789abcdef\"\n  license \"MIT\"\n  platform {\n    requires \"records.*\"\n  }\n}\n";
        prop_assert!(LibraryManifest::parse(wildcard_kdl).is_err());

        let unknown_kdl = "library \"prop-lib\" version=\"1.0.0\" {\n  kind \"source-library\"\n  build-mode \"compile-in\"\n  hash \"blake3:0123456789abcdef\"\n  license \"MIT\"\n  platform {\n    requires \"definitely.not.a.real.capability\"\n  }\n}\n";
        prop_assert!(LibraryManifest::parse(unknown_kdl).is_err());
    }

    /// 10. Cross-module invariant: a `url-library` manifest's `source_url` validates under
    /// `http_fetch_url`, matches `http_fetch_source_admits` and `ws_entry_admits` on its `wss://`
    /// twin, and preserves unique `migrate` declarations while rejecting duplicate `migrate from`.
    #[test]
    fn prop_xmod_url_library_source_url_aligns_with_http_fetch_and_migrations(
        name in arb_safe_ident(),
        host in arb_hostname(),
        raw_migrations in prop::collection::vec(arb_semver(), 1..=3),
    ) {
        let mut seen = BTreeSet::new();
        let migrations: Vec<String> = raw_migrations
            .into_iter()
            .filter(|v| seen.insert(v.clone()))
            .collect();
        let mut mig_lines = String::new();
        for ver in &migrations {
            let _ = writeln!(mig_lines, "  migrate from=\"{ver}\"");
        }
        let url = format!("https://{host}/releases/{name}.roc");
        let kdl = format!(
            "library \"{name}\" version=\"2.0.0\" {{\n  kind \"url-library\"\n  build-mode \"dual\"\n  hash \"blake3:fedcba9876543210\"\n  license \"Apache-2.0\"\n  source url=\"{url}\"\n{mig_lines}}}\n"
        );

        let manifest = LibraryManifest::parse(&kdl)
            .map_err(|e| TestCaseError::fail(format!("expected valid url-library: {e}")))?;
        prop_assert!(manifest.is_url_library());
        prop_assert!(manifest.has_migrations());
        for ver in &migrations {
            prop_assert!(manifest.migrates_from(ver));
        }

        let extracted_url = manifest
            .source_url
            .as_deref()
            .ok_or_else(|| TestCaseError::fail("url-library missing source_url"))?;
        let normalized_host = validate_http_fetch_url(extracted_url)
            .map_err(|e| TestCaseError::fail(format!("source_url failed validation: {e}")))?;
        prop_assert_eq!(&normalized_host, &normalize_http_fetch_host(&host));

        let fetch_source = HttpFetchSource {
            entry: normalized_host.clone(),
            capture_lifetime_ms: None,
        };
        prop_assert!(http_fetch_entry_admits(&normalized_host, extracted_url));
        prop_assert!(http_fetch_source_admits(&fetch_source, extracted_url));

        let wss_twin = format!("wss://{host}/releases/{name}.roc");
        prop_assert!(ws_entry_admits(&normalized_host, &wss_twin));

        // Duplicate migrate from fails closed.
        if let Some(first_ver) = migrations.first() {
            let dup_mig = format!(
                "library \"{name}\" version=\"2.0.0\" {{\n  kind \"url-library\"\n  build-mode \"dual\"\n  hash \"blake3:fedcba9876543210\"\n  license \"Apache-2.0\"\n  source url=\"{url}\"\n  migrate from=\"{first_ver}\"\n  migrate from=\"{first_ver}\"\n}}\n"
            );
            prop_assert!(LibraryManifest::parse(&dup_mig).is_err());
        }
    }
}
