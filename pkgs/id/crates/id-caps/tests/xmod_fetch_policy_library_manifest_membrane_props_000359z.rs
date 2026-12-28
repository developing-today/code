//! Cross-module property-based tests for `fetch_policy`, `library_manifest`,
//! and `membrane` (Run 137 / 000359z).
//!
//! Covers:
//! - Declarative Level-5 fetch policy SSRF closure, segment-boundary path
//!   matching, credential-header stripping, redirect downgrade/hop limits,
//!   content-addressed recording deduplication, and TTL replay boundaries.
//! - KDL library manifest parsing, kind/build-mode agreement, exact catalog
//!   requirement and version-pin validation, purity predicates, and
//!   fail-closed rejection paths.
//! - E-style membrane derivation trees, atomic transitive revocation,
//!   irreversibility/monotonicity, unknown-handle handling, and cross-module
//!   url-library fetch + membrane capability lifecycle composition.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::composition_purity::CompositionMode;
use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderRegistry};
use proptest::prelude::*;

fn make_rule(
    host: &str,
    schemes: &[&str],
    methods: &[&str],
    path_prefixes: &[&str],
    max_bytes: u64,
    freshness_ttl_ms: Option<u64>,
) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: schemes.iter().map(|s| (*s).to_owned()).collect(),
        methods: methods.iter().map(|m| (*m).to_owned()).collect(),
        path_prefixes: path_prefixes.iter().map(|p| (*p).to_owned()).collect(),
        max_bytes,
        freshness_ttl_ms,
    }
}

fn arb_public_host() -> impl Strategy<Value = String> {
    ("[a-z][a-z0-9]{1,8}", "[a-z][a-z0-9]{1,8}")
        .prop_map(|(sub, dom)| format!("{sub}.{dom}.example.org"))
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,6}"
}

fn arb_private_ipv4() -> impl Strategy<Value = Ipv4Addr> {
    prop_oneof![
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(b, c, d)| Ipv4Addr::new(10, b, c, d)),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(b, c, d)| Ipv4Addr::new(127, b, c, d)),
        (16u8..=31u8, any::<u8>(), any::<u8>()).prop_map(|(b, c, d)| Ipv4Addr::new(172, b, c, d)),
        (any::<u8>(), any::<u8>()).prop_map(|(c, d)| Ipv4Addr::new(192, 168, c, d)),
        (any::<u8>(), any::<u8>()).prop_map(|(c, d)| Ipv4Addr::new(169, 254, c, d)),
        (64u8..=127u8, any::<u8>(), any::<u8>()).prop_map(|(b, c, d)| Ipv4Addr::new(100, b, c, d)),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(b, c, d)| Ipv4Addr::new(0, b, c, d)),
    ]
}

fn arb_private_ipv6() -> impl Strategy<Value = Ipv6Addr> {
    prop_oneof![
        Just(Ipv6Addr::LOCALHOST),
        Just(Ipv6Addr::UNSPECIFIED),
        (0xfc00u16..=0xfdffu16, any::<u16>())
            .prop_map(|(a, b)| Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 1)),
        (0xfe80u16..=0xfebfu16, any::<u16>())
            .prop_map(|(a, b)| Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 1)),
        arb_private_ipv4().prop_map(|v4| v4.to_ipv6_mapped()),
    ]
}

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

proptest! {
    /// Suite 1: SSRF private-address closure and segment-boundary path matching.
    #[test]
    fn fetch_policy_ssrf_and_path_segment_boundary_props(
        host in arb_public_host(),
        prefix_seg in arb_segment(),
        child_seg in arb_segment(),
        priv_v4 in arb_private_ipv4(),
        priv_v6 in arb_private_ipv6(),
        priv_label in "[a-z][a-z0-9]{1,6}",
        priv_suffix in prop_oneof![Just(".local"), Just(".localhost"), Just(".internal")],
    ) {
        // Private IPv4 and IPv6 addresses are always classified as host network.
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(priv_v4)));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(priv_v6)));

        // Public documentation/example IPv4 (93.184.216.34) is not host network.
        prop_assert!(!resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))));

        let prefix = format!("/{prefix_seg}");
        let rule = make_rule(&host, &["https"], &["GET"], &[&prefix], 4096, Some(5_000));
        let policy = FetchPolicy::new(vec![rule]);
        prop_assert!(policy.is_ok());
        if let Ok(policy) = policy {
            // Exact prefix and child segment are admitted.
            let exact_url = format!("https://{host}/{prefix_seg}");
            let child_url = format!("https://{host}/{prefix_seg}/{child_seg}");
            prop_assert!(policy.admit("GET", &exact_url).is_ok());
            prop_assert!(policy.admit("GET", &child_url).is_ok());

            // Sibling prefix sharing string prefix without a '/' boundary is refused.
            let sibling_url = format!("https://{host}/{prefix_seg}extra");
            let sibling_res = policy.admit("GET", &sibling_url);
            prop_assert!(matches!(sibling_res, Err(FetchRefusal::NotAllowed { .. })));

            // Disallowed method and scheme are refused.
            prop_assert!(matches!(
                policy.admit("POST", &exact_url),
                Err(FetchRefusal::NotAllowed { .. })
            ));
            let http_url = format!("http://{host}/{prefix_seg}");
            prop_assert!(matches!(
                policy.admit("GET", &http_url),
                Err(FetchRefusal::NotAllowed { .. })
            ));

            // Private domains and IPs are refused with PrivateAddress.
            let priv_dom_url = format!("https://{priv_label}{priv_suffix}/{prefix_seg}");
            prop_assert!(matches!(
                policy.admit("GET", &priv_dom_url),
                Err(FetchRefusal::PrivateAddress(_))
            ));
            let localhost_url = format!("https://localhost/{prefix_seg}");
            prop_assert!(matches!(
                policy.admit("GET", &localhost_url),
                Err(FetchRefusal::PrivateAddress(_))
            ));
            let priv_v4_url = format!("https://{priv_v4}/{prefix_seg}");
            prop_assert!(matches!(
                policy.admit("GET", &priv_v4_url),
                Err(FetchRefusal::PrivateAddress(_))
            ));
        }
    }

    /// Suite 2: Credential header stripping idempotence and redirect chain invariants.
    #[test]
    fn fetch_policy_credential_stripping_and_redirect_chain_props(
        host in arb_public_host(),
        benign_val in "[a-z0-9]{1,12}",
        secret_val in "[a-z0-9]{4,16}",
        cred_idx in 0usize..5usize,
        uppercase_cred in any::<bool>(),
    ) {
        let cred_name = CREDENTIAL_HEADERS[cred_idx];
        let styled_cred = if uppercase_cred {
            cred_name.to_ascii_uppercase()
        } else {
            cred_name.to_owned()
        };
        let mut headers = vec![
            ("X-Trace-Id".to_owned(), benign_val.clone()),
            (styled_cred, secret_val),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];

        let removed = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed, vec![cred_name.to_owned()]);
        prop_assert_eq!(headers.len(), 2);
        prop_assert_eq!(headers[0].0.as_str(), "X-Trace-Id");
        prop_assert_eq!(headers[0].1.as_str(), benign_val.as_str());
        prop_assert_eq!(headers[1].0.as_str(), "Accept");

        // Second pass is strictly idempotent.
        let removed_again = strip_credential_headers(&mut headers);
        prop_assert!(removed_again.is_empty());
        prop_assert_eq!(headers.len(), 2);

        // RedirectChain: https -> http downgrade is refused without advancing hops.
        let rule = make_rule(&host, &["https", "http"], &["GET"], &["/"], 1024, None);
        if let Ok(policy) = FetchPolicy::new(vec![rule]) {
            let start_url = format!("https://{host}/start");
            let chain_res = RedirectChain::start(&policy, "GET", &start_url);
            prop_assert!(chain_res.is_ok());
            if let Ok(mut chain) = chain_res {
                prop_assert_eq!(chain.hops(), 0);
                prop_assert_eq!(chain.current(), start_url.as_str());

                let downgrade_loc = format!("http://{host}/downgraded");
                let dg = chain.follow(&policy, &downgrade_loc);
                prop_assert!(matches!(dg, Err(FetchRefusal::Downgrade(_))));
                prop_assert_eq!(chain.hops(), 0);
                prop_assert_eq!(chain.current(), start_url.as_str());

                // Follow exactly MAX_REDIRECT_HOPS relative redirects.
                for step in 1..=MAX_REDIRECT_HOPS {
                    let next_loc = format!("/hop-{step}");
                    prop_assert!(chain.follow(&policy, &next_loc).is_ok());
                    prop_assert_eq!(chain.hops(), step);
                }

                // One more redirect always fails with TooManyRedirects.
                let overflow = chain.follow(&policy, "/hop-overflow");
                prop_assert_eq!(overflow, Err(FetchRefusal::TooManyRedirects));
                prop_assert_eq!(chain.hops(), MAX_REDIRECT_HOPS);
            }
        }
    }

    /// Suite 3: RecordingStore size enforcement, BLAKE3 deduplication, and TTL replay.
    #[test]
    fn fetch_policy_recording_store_dedup_and_ttl_props(
        host in arb_public_host(),
        body in prop::collection::vec(any::<u8>(), 0..128),
        fetched_at_ms in 10_000u64..1_000_000u64,
        ttl_ms in 1u64..50_000u64,
        delta_within in 0u64..50_000u64,
        extra_over in 1u64..10_000u64,
    ) {
        let body_len = u64::try_from(body.len()).unwrap_or(u64::MAX);
        let rule = make_rule(&host, &["https"], &["GET"], &["/"], body_len, Some(ttl_ms));
        prop_assert!(check_response_size(&rule, body_len).is_ok());
        prop_assert_eq!(
            check_response_size(&rule, body_len.saturating_add(1)),
            Err(FetchRefusal::TooLarge {
                bytes: body_len.saturating_add(1),
                max_bytes: body_len,
            })
        );

        let mut store = RecordingStore::new();
        prop_assert_eq!(store.body_count(), 0);

        // Recording a body larger than max_bytes fails and stores nothing.
        let mut oversized = body.clone();
        oversized.push(0xAA);
        let url_a = format!("https://{host}/a");
        let url_b = format!("https://{host}/b");
        prop_assert!(matches!(
            store.record(&rule, "GET", &url_a, 200, &oversized, fetched_at_ms),
            Err(FetchRefusal::TooLarge { .. })
        ));
        prop_assert_eq!(store.body_count(), 0);

        // Recording identical bodies under two URLs deduplicates storage.
        let rec_a = store.record(&rule, "GET", &url_a, 200, &body, fetched_at_ms);
        let rec_b = store.record(&rule, "GET", &url_b, 200, &body, fetched_at_ms);
        prop_assert!(rec_a.is_ok());
        prop_assert!(rec_b.is_ok());
        if let (Ok(ra), Ok(rb)) = (rec_a, rec_b) {
            prop_assert_eq!(ra.body_digest, rb.body_digest);
            prop_assert_eq!(ra.body_len, body_len);
            prop_assert_eq!(store.body_count(), 1);
        }

        // Replay within TTL succeeds; replay before fetched_at_ms or after TTL fails.
        let within_ms = fetched_at_ms.saturating_add(delta_within % (ttl_ms + 1));
        let replayed = store.replay(&rule, "GET", &url_a, within_ms);
        prop_assert!(replayed.is_some());
        if let Some((rec, bytes)) = replayed {
            prop_assert_eq!(rec.url.as_str(), url_a.as_str());
            prop_assert_eq!(bytes, body.as_slice());
        }

        let before_ms = fetched_at_ms.saturating_sub(1);
        prop_assert!(store.replay(&rule, "GET", &url_a, before_ms).is_none());

        let expired_ms = fetched_at_ms
            .saturating_add(ttl_ms)
            .saturating_add(extra_over);
        prop_assert!(store.replay(&rule, "GET", &url_a, expired_ms).is_none());

        // Rule with freshness_ttl_ms = None never replays.
        let no_ttl_rule = make_rule(&host, &["https"], &["GET"], &["/"], body_len, None);
        prop_assert!(store.replay(&no_ttl_rule, "GET", &url_a, fetched_at_ms).is_none());
    }

    /// Suite 4: FetchPolicy TOML parsing defaults and fail-closed validation.
    #[test]
    fn fetch_policy_toml_manifest_roundtrip_and_rejection_props(
        host in arb_public_host(),
        max_bytes in 1u64..1_000_000u64,
        seg in arb_segment(),
    ) {
        let toml_ok = format!(
            "[purity]\n[[purity.fetch_allow]]\nhost = \"{host}\"\nmax_bytes = {max_bytes}\npath_prefixes = [\"/{seg}\"]\n"
        );
        let parsed = FetchPolicy::from_manifest_toml(&toml_ok);
        prop_assert!(parsed.is_ok());
        if let Ok(policy) = parsed {
            prop_assert_eq!(policy.rules().len(), 1);
            let r = &policy.rules()[0];
            prop_assert_eq!(r.host.as_str(), host.as_str());
            prop_assert!(r.schemes.contains("https"));
            prop_assert_eq!(r.schemes.len(), 1);
            prop_assert!(r.methods.contains("GET"));
            prop_assert_eq!(r.methods.len(), 1);
            prop_assert_eq!(r.max_bytes, max_bytes);
        }

        // Unknown field is rejected (deny_unknown_fields).
        let toml_unknown = format!(
            "[purity]\n[[purity.fetch_allow]]\nhost = \"{host}\"\nmax_bytes = {max_bytes}\nextra_field = true\n"
        );
        prop_assert!(matches!(
            FetchPolicy::from_manifest_toml(&toml_unknown),
            Err(FetchRefusal::Policy(_))
        ));

        // Bad scheme, lowercase method, and prefix without leading '/' are rejected.
        prop_assert!(matches!(
            FetchPolicy::new(vec![make_rule(&host, &["ftp"], &["GET"], &["/"], max_bytes, None)]),
            Err(FetchRefusal::Policy(_))
        ));
        prop_assert!(matches!(
            FetchPolicy::new(vec![make_rule(&host, &["https"], &["get"], &["/"], max_bytes, None)]),
            Err(FetchRefusal::Policy(_))
        ));
        prop_assert!(matches!(
            FetchPolicy::new(vec![make_rule(&host, &["https"], &["GET"], &[&seg], max_bytes, None)]),
            Err(FetchRefusal::Policy(_))
        ));
    }

    /// Suite 5: LibraryManifest valid KDL parsing, exact catalog pins, and purity predicates.
    #[test]
    fn library_manifest_valid_parse_and_purity_props(
        lib_name in "[a-z][a-z0-9-]{1,10}",
        ver_minor in 1u8..20u8,
        hash_hex in "[0-9a-f]{16}",
        combo_idx in 0usize..7usize,
        req_indices in prop::collection::btree_set(0usize..PRODUCTION_CATALOG_ENTRIES.len(), 0..4),
        pin_versions in any::<bool>(),
        include_migrate in any::<bool>(),
    ) {
        let valid_combos: [(LibraryKind, BuildMode); 7] = [
            (LibraryKind::DllLibrary, BuildMode::Dll),
            (LibraryKind::DllLibrary, BuildMode::Dual),
            (LibraryKind::SourceLibrary, BuildMode::CompileIn),
            (LibraryKind::SourceLibrary, BuildMode::Dual),
            (LibraryKind::UrlLibrary, BuildMode::Dll),
            (LibraryKind::UrlLibrary, BuildMode::CompileIn),
            (LibraryKind::UrlLibrary, BuildMode::Dual),
        ];
        let (kind, mode) = valid_combos[combo_idx];
        let version = format!("1.{ver_minor}.0");
        let prev_version = format!("1.{}.0", ver_minor - 1);

        let mut kdl = String::new();
        let _ = writeln!(kdl, "library \"{lib_name}\" version=\"{version}\" {{");
        let _ = writeln!(kdl, "    kind \"{}\"", kind.as_str());
        let _ = writeln!(kdl, "    build-mode \"{}\"", mode.as_str());
        let _ = writeln!(kdl, "    hash \"blake3:{hash_hex}\"");
        let _ = writeln!(kdl, "    license \"MIT\"");
        if kind == LibraryKind::UrlLibrary {
            let _ = writeln!(kdl, "    source url=\"https://cdn.example.org/{lib_name}.tar\"");
        }
        if include_migrate {
            let _ = writeln!(kdl, "    migrate from=\"{prev_version}\"");
        }
        let _ = writeln!(kdl, "    platform {{");
        for &idx in &req_indices {
            let entry = &PRODUCTION_CATALOG_ENTRIES[idx];
            if pin_versions {
                let _ = writeln!(kdl, "        requires \"{}\" version={}", entry.name, entry.version);
            } else {
                let _ = writeln!(kdl, "        requires \"{}\"", entry.name);
            }
        }
        let _ = writeln!(kdl, "    }}");
        let _ = writeln!(kdl, "}}");

        let parsed = LibraryManifest::parse(&kdl);
        prop_assert!(parsed.is_ok());
        if let Ok(m) = parsed {
            prop_assert_eq!(m.name.as_str(), lib_name.as_str());
            prop_assert_eq!(m.version.as_str(), version.as_str());
            prop_assert_eq!(m.kind, kind);
            prop_assert_eq!(m.build_mode, mode);
            prop_assert_eq!(m.is_url_library(), kind == LibraryKind::UrlLibrary);
            prop_assert_eq!(m.is_pure(), req_indices.is_empty());
            prop_assert_eq!(m.has_migrations(), include_migrate);
            prop_assert_eq!(m.migrates_from(&prev_version), include_migrate);
            prop_assert_eq!(m.requirement_names().len(), req_indices.len());

            let catalog = ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES);
            let expected_structurally_pure = req_indices
                .iter()
                .all(|&idx| catalog.purity_for_name(PRODUCTION_CATALOG_ENTRIES[idx].name).is_pure());
            prop_assert_eq!(m.is_structurally_pure(&catalog), expected_structurally_pure);

            for &idx in &req_indices {
                let entry = &PRODUCTION_CATALOG_ENTRIES[idx];
                prop_assert!(m.requires(entry.name));
                if pin_versions {
                    prop_assert_eq!(m.pinned_version(entry.name), Some(entry.version));
                } else {
                    prop_assert_eq!(m.pinned_version(entry.name), None);
                }
            }
        }
    }

    /// Suite 6: LibraryManifest fail-closed rejection on invalid kinds, pins, wildcards, and duplicates.
    #[test]
    fn library_manifest_fail_closed_rejection_props(
        lib_name in "[a-z][a-z0-9-]{1,8}",
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        bogus_cap in "[a-z]{3,8}",
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];

        // 1. Kind / build-mode mismatch (dll-library + compile-in).
        let mismatch = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"dll-library\"\n    build-mode \"compile-in\"\n    hash \"h1\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&mismatch).is_err());

        // 2. url-library missing source url.
        let missing_src = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"url-library\"\n    build-mode \"dll\"\n    hash \"h1\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&missing_src).is_err());

        // 3. Empty hash refused.
        let empty_hash = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&empty_hash).is_err());

        // 4. Wildcard requirement refused.
        let wildcard = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"h1\"\n    license \"MIT\"\n    platform {{\n        requires \"{bogus_cap}.*\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&wildcard).is_err());

        // 5. Unknown catalog requirement refused.
        let unknown_cap = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"h1\"\n    license \"MIT\"\n    platform {{\n        requires \"nonexistent.{bogus_cap}\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&unknown_cap).is_err());

        // 6. Wrong version pin refused.
        let wrong_pin = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"h1\"\n    license \"MIT\"\n    platform {{\n        requires \"{}\" version={}\n    }}\n}}\n",
            entry.name,
            entry.version.saturating_add(1)
        );
        prop_assert!(LibraryManifest::parse(&wrong_pin).is_err());

        // 7. Duplicate requirement refused.
        let dup_req = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"source-library\"\n    build-mode \"compile-in\"\n    hash \"h1\"\n    license \"MIT\"\n    platform {{\n        requires \"{}\"\n        requires \"{}\"\n    }}\n}}\n",
            entry.name, entry.name
        );
        prop_assert!(LibraryManifest::parse(&dup_req).is_err());
    }

    /// Suite 7: Membrane derivation tree invariants, atomic transitive revocation, and monotonicity.
    #[test]
    fn membrane_transitive_revocation_and_monotonicity_props(
        chain_len in 2usize..7usize,
        sibling_count in 1usize..4usize,
        revoke_at in 0usize..7usize,
        boundary in arb_boundary(),
    ) {
        let mut m = Membrane::new();
        prop_assert!(m.is_empty());

        let root_a = m.grant("records.read");
        prop_assert_eq!(root_a.as_u64(), 0);
        prop_assert!(m.is_root(root_a));
        prop_assert_eq!(m.depth(root_a), Some(0));

        // Build a linear chain under root_a.
        let mut chain = vec![root_a];
        for depth in 1..chain_len {
            let parent = chain[depth - 1];
            let child_res = m.derive(parent, boundary, "records.read");
            prop_assert!(child_res.is_ok());
            if let Ok(child) = child_res {
                prop_assert_eq!(m.parent(child), Some(parent));
                prop_assert_eq!(m.depth(child), Some(depth));
                prop_assert!(m.children(parent).contains(&child));
                prop_assert!(!m.is_root(child));
                chain.push(child);
            }
        }

        // Build an independent sibling root_b with children.
        let root_b = m.grant("clock.now");
        let mut sibling_handles = vec![root_b];
        for _ in 0..sibling_count {
            if let Ok(child) = m.derive(root_b, Boundary::ExternalBridge, "clock.now") {
                sibling_handles.push(child);
            }
        }

        let total = m.len();
        prop_assert_eq!(m.live_count(), total);
        prop_assert_eq!(m.revoked_count(), 0);

        // Revoke a node inside chain.
        let cut = revoke_at % chain.len();
        let target = chain[cut];
        let expected_dead: BTreeSet<HandleId> = chain[cut..].iter().copied().collect();
        let invalidated = m.revoke(target);
        prop_assert_eq!(invalidated, Ok(expected_dead.clone()));

        // Re-revoking any dead handle is idempotent and returns empty set.
        for &dead in &expected_dead {
            prop_assert!(!m.is_live(dead));
            prop_assert!(matches!(m.check(dead), Err(MembraneError::Revoked(_))));
            prop_assert!(matches!(
                m.derive(dead, boundary, "records.read"),
                Err(MembraneError::Revoked(_))
            ));
            prop_assert_eq!(m.revoke(dead), Ok(BTreeSet::new()));
        }

        // Ancestors above cut and sibling tree remain live.
        for &alive in &chain[..cut] {
            prop_assert!(m.is_live(alive));
            prop_assert!(m.check(alive).is_ok());
        }
        for &sib in &sibling_handles {
            prop_assert!(m.is_live(sib));
        }

        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());
        prop_assert_eq!(m.live_handles().len(), m.live_count());
    }

    /// Suite 8: Membrane unknown-handle refusals and boundary/metadata preservation.
    #[test]
    fn membrane_unknown_handle_and_boundary_metadata_props(
        unknown_raw in 10u64..10_000u64,
        cap_name in "[a-z]{3,8}\\.[a-z]{3,8}",
        is_embed in any::<bool>(),
    ) {
        let mut m = Membrane::new();
        let root = m.grant(&cap_name);
        let mode = if is_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let boundary = Boundary::from(mode);
        prop_assert!(boundary.is_in_process());
        prop_assert!(!boundary.is_external());
        prop_assert_eq!(
            boundary.as_str(),
            if is_embed { "embed" } else { "integrate" }
        );
        prop_assert!(Boundary::ExternalBridge.is_external());
        prop_assert!(!Boundary::ExternalBridge.is_in_process());
        prop_assert_eq!(Boundary::ExternalBridge.as_str(), "external_bridge");

        let derived = m.derive(root, boundary, &cap_name);
        prop_assert!(derived.is_ok());
        if let Ok(child) = derived {
            let _ = m.revoke(root);
            // Revoked handles preserve metadata while failing check() with Revoked.
            prop_assert_eq!(m.capability(child), Some(cap_name.as_str()));
            prop_assert_eq!(m.boundary(child), Some(boundary));
            if let Err(err) = m.check(child) {
                prop_assert_eq!(err.code(), "revoked");
            } else {
                prop_assert!(false, "revoked child must fail check()");
            }
        }

        // Unknown handle fails closed across all mutating and read methods.
        let ghost = HandleId(unknown_raw);
        prop_assert!(!m.is_live(ghost));
        prop_assert_eq!(m.capability(ghost), None);
        prop_assert_eq!(m.boundary(ghost), None);
        prop_assert_eq!(m.parent(ghost), None);
        prop_assert_eq!(m.depth(ghost), None);
        prop_assert!(!m.is_root(ghost));
        if let Err(err) = m.check(ghost) {
            prop_assert_eq!(err, MembraneError::UnknownHandle(ghost));
            prop_assert_eq!(err.handle_id(), ghost);
            prop_assert_eq!(err.code(), "unknown_handle");
        } else {
            prop_assert!(false, "unknown handle must fail check()");
        }
        prop_assert_eq!(m.revoke(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(
            m.derive(ghost, boundary, &cap_name),
            Err(MembraneError::UnknownHandle(ghost))
        );
    }

    /// Suite 9: Cross-module url-library fetch admission, recording, and membrane revocation.
    #[test]
    fn xmod_library_manifest_fetch_policy_membrane_composition_props(
        host in arb_public_host(),
        lib_name in "[a-z][a-z0-9]{2,8}",
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now_ms in 5_000u64..100_000u64,
        ttl_ms in 100u64..10_000u64,
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let src_url = format!("https://{host}/libs/{lib_name}.wasm");
        let kdl = format!(
            "library \"{lib_name}\" version=\"1.0.0\" {{\n    kind \"url-library\"\n    build-mode \"dll\"\n    hash \"blake3:deadbeef\"\n    license \"MIT\"\n    source url=\"{src_url}\"\n    platform {{\n        requires \"{}\" version={}\n    }}\n}}\n",
            entry.name, entry.version
        );

        let manifest_res = LibraryManifest::parse(&kdl);
        prop_assert!(manifest_res.is_ok());
        if let Ok(manifest) = manifest_res {
            prop_assert!(manifest.is_url_library());
            prop_assert!(manifest.source_url.is_some());
            if let Some(url) = manifest.source_url.as_deref() {

            // Admit the library's source_url through FetchPolicy and record bytes.
            let rule = make_rule(&host, &["https"], &["GET"], &["/libs"], 1024, Some(ttl_ms));
            if let Ok(policy) = FetchPolicy::new(vec![rule]) {
                let admitted = policy.admit("GET", url);
                prop_assert!(admitted.is_ok());
                if let Ok(matched_rule) = admitted {
                    let mut store = RecordingStore::new();
                    let rec = store.record(matched_rule, "GET", url, 200, &payload, now_ms);
                    prop_assert!(rec.is_ok());
                    prop_assert!(store.replay(matched_rule, "GET", url, now_ms + ttl_ms).is_some());
                    prop_assert!(
                        store
                            .replay(matched_rule, "GET", url, now_ms + ttl_ms + 1)
                            .is_none()
                    );
                }
            }

            }

            // Mint a membrane root for each declared requirement and derive across Embed + ExternalBridge.
            let mut membrane = Membrane::new();
            let mut roots = Vec::new();
            let mut derived_all = Vec::new();
            for req in &manifest.requirements {
                let root = membrane.grant(&req.name);
                roots.push(root);
                if let Ok(emb) = membrane.derive(root, Boundary::Embed, &req.name) {
                    derived_all.push(emb);
                    if let Ok(ext) = membrane.derive(emb, Boundary::ExternalBridge, &req.name) {
                        derived_all.push(ext);
                    }
                }
            }

            // Revoking the library's roots invalidates every derived handle atomically.
            for root in roots {
                let _ = membrane.revoke(root);
            }
            prop_assert_eq!(membrane.live_count(), 0);
            for h in derived_all {
                prop_assert!(!membrane.is_live(h));
            }
        }
    }
}
