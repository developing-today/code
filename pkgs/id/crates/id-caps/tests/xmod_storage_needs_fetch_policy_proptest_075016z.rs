//! Cross-module property-based tests for `storage_needs` and `fetch_policy`
//! (`Refs #4403`, `Refs #25105`).
//!
//! Verifies `[storage.needs]` parsing, durability classification, location-field
//! refusal, blob-quota and scratch-restart invariants, `FetchPolicy` path-prefix
//! segment matching, SSRF private-network closure, credential header stripping,
//! redirect downgrade/hop enforcement, and content-addressed `RecordingStore`
//! freshness-TTL replay boundaries.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::storage_needs::{
    LOCATION_FIELDS, NeedKind, NeedSpec, Retention, StorageNeedsError,
    storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn valid_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,14}".prop_map(|s| s)
}

fn valid_public_domain() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}\\.(example|org|net)".prop_map(|s| s)
}

proptest! {
    #[test]
    fn storage_needs_parses_valid_specs_and_rejects_location_and_bounds_violations(
        need_name in valid_need_name(),
        entry_bytes in 1u64..1_000_000u64,
        total_bytes in 100u64..1_000_000u64,
        days in 1u64..3650u64,
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        required_flag in any::<bool>(),
    ) {
        // NeedKind::parse round-trips every NeedKind::ALL variant.
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(
                kind.is_durable(),
                kind != NeedKind::EphemeralSessionScratch
            );
        }

        // Valid durable_journal + ephemeral_session_scratch document.
        let toml_ok = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = {entry_bytes}\n\
             retention = \"days({days})\"\n\
             required = {required_flag}\n"
        );
        let parsed = storage_needs_from_app_toml(&toml_ok);
        prop_assert!(parsed.is_ok());
        if let Ok(sn) = parsed {
            prop_assert!(!sn.is_empty());
            prop_assert!(!sn.is_ephemeral_only());
            let req_count = sn.required().count();
            prop_assert_eq!(req_count, usize::from(required_flag));
            if let Some(need) = sn.needs.get(&need_name) {
                prop_assert_eq!(need.required, required_flag);
                prop_assert_eq!(need.spec.kind(), NeedKind::DurableJournal);
                prop_assert!(matches!(
                    need.spec,
                    NeedSpec::DurableJournal {
                        retention: Retention::Days(d),
                        ..
                    } if d == days
                ), "expected DurableJournal");
            }
        }

        // Ephemeral-only document reports is_ephemeral_only() == true.
        let scratch_ok = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {entry_bytes}\n"
        );
        let parsed_scratch = storage_needs_from_app_toml(&scratch_ok);
        prop_assert!(parsed_scratch.is_ok());
        if let Ok(sn) = parsed_scratch {
            prop_assert!(sn.is_ephemeral_only());
        }

        // Scratch with survives_restart = true is refused.
        let scratch_bad = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {entry_bytes}\n\
             survives_restart = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&scratch_bad),
            Err(StorageNeedsError::ScratchSurvivesRestart {
                need: need_name.clone()
            })
        );

        // BlobQuota with max_object_bytes > max_total_bytes is refused.
        let over_obj = total_bytes.saturating_add(1);
        let blob_bad = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {total_bytes}\n\
             max_object_bytes = {over_obj}\n\
             access = \"private_world\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&blob_bad),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: need_name.clone()
            })
        );

        // Any LOCATION_FIELDS key is refused even without a kind field.
        let loc_field = LOCATION_FIELDS[loc_idx];
        let loc_toml = format!(
            "[storage.needs.{need_name}]\n\
             {loc_field} = \"/tmp/forbidden\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&loc_toml),
            Err(StorageNeedsError::LocationField {
                need: need_name,
                field: loc_field.to_owned()
            })
        );
    }

    #[test]
    fn fetch_policy_enforces_segment_prefixes_ssrf_closure_and_header_stripping(
        domain in valid_public_domain(),
        seg in "[a-z][a-z0-9]{1,8}",
        sub in "[a-z][a-z0-9]{1,8}",
        octet_a in 0u8..=255u8,
        octet_b in 0u8..=255u8,
        cred_idx in 0usize..CREDENTIAL_HEADERS.len(),
    ) {
        let prefix = format!("/{seg}");
        let rule = FetchAllowRule {
            host: domain.clone(),
            schemes: BTreeSet::from(["https".to_owned()]),
            methods: BTreeSet::from(["GET".to_owned()]),
            path_prefixes: vec![prefix.clone()],
            max_bytes: 4096,
            freshness_ttl_ms: Some(1_000),
        };
        let policy_res = FetchPolicy::new(vec![rule]);
        prop_assert!(policy_res.is_ok());
        let Ok(policy) = policy_res else { return Ok(()); };

        // Exact prefix and child segment are admitted.
        let exact_url = format!("https://{domain}/{seg}");
        let child_url = format!("https://{domain}/{seg}/{sub}");
        prop_assert!(policy.admit("GET", &exact_url).is_ok());
        prop_assert!(policy.admit("GET", &child_url).is_ok());

        // Prefix collision without segment boundary is refused.
        let collision_url = format!("https://{domain}/{seg}extra");
        prop_assert!(matches!(
            policy.admit("GET", &collision_url),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed");

        // Disallowed method or scheme is refused.
        prop_assert!(matches!(
            policy.admit("POST", &child_url),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed");
        prop_assert!(matches!(
            policy.admit("GET", &format!("http://{domain}/{seg}")),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed");

        // SSRF private/local addresses are always closed.
        prop_assert!(matches!(
            policy.admit("GET", "https://localhost/api"),
            Err(FetchRefusal::PrivateAddress(_))
        ));
        prop_assert!(matches!(
            policy.admit("GET", "https://svc.internal/api"),
            Err(FetchRefusal::PrivateAddress(_))
        ));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            127, octet_a, octet_b, 1
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            10, octet_a, octet_b, 1
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            169, 254, octet_a, octet_b
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(
            Ipv6Addr::LOCALHOST
        )));
        prop_assert!(!resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            93, 184, 216, 34
        ))));

        // Credential headers are stripped case-insensitively while safe headers stay.
        let cred_upper = CREDENTIAL_HEADERS[cred_idx].to_ascii_uppercase();
        let mut headers = vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            (cred_upper, "secret-value".to_owned()),
            ("User-Agent".to_owned(), "id-caps-test".to_owned()),
        ];
        let removed = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed, vec![CREDENTIAL_HEADERS[cred_idx].to_owned()]);
        prop_assert_eq!(headers.len(), 2);
        prop_assert_eq!(&headers[0].0, "Accept");
        prop_assert_eq!(&headers[1].0, "User-Agent");
    }

    #[test]
    fn redirect_chain_and_recording_store_enforce_hops_downgrade_size_and_ttl(
        domain in valid_public_domain(),
        max_bytes in 16u64..256u64,
        ttl_ms in 10u64..5_000u64,
        fetched_at in 1_000u64..100_000u64,
        payload_len in 0usize..16usize,
    ) {
        let rule = FetchAllowRule {
            host: domain.clone(),
            schemes: BTreeSet::from(["https".to_owned(), "http".to_owned()]),
            methods: BTreeSet::from(["GET".to_owned()]),
            path_prefixes: vec!["/api".to_owned()],
            max_bytes,
            freshness_ttl_ms: Some(ttl_ms),
        };
        let policy_res = FetchPolicy::new(vec![rule.clone()]);
        prop_assert!(policy_res.is_ok());
        let Ok(policy) = policy_res else { return Ok(()); };

        let start_url = format!("https://{domain}/api/0");
        let chain_res = RedirectChain::start(&policy, "GET", &start_url);
        prop_assert!(chain_res.is_ok());
        let Ok(mut chain) = chain_res else { return Ok(()); };

        // HTTPS -> HTTP downgrade is refused even when policy allows http.
        let downgrade = chain.follow(&policy, &format!("http://{domain}/api/plain"));
        prop_assert!(matches!(downgrade, Err(FetchRefusal::Downgrade(_))));
        prop_assert_eq!(chain.hops(), 0);

        // Up to MAX_REDIRECT_HOPS succeed; the next hop fails with TooManyRedirects.
        for hop in 1..=MAX_REDIRECT_HOPS {
            let step = chain.follow(&policy, &format!("/api/{hop}"));
            prop_assert!(step.is_ok());
            prop_assert_eq!(chain.hops(), hop);
        }
        prop_assert_eq!(
            chain.follow(&policy, "/api/overflow"),
            Err(FetchRefusal::TooManyRedirects)
        );

        // RecordingStore enforces max_bytes, deduplicates bodies, and enforces TTL.
        let body = vec![b'x'; payload_len];
        prop_assert!(check_response_size(&rule, max_bytes).is_ok());
        prop_assert!(matches!(
            check_response_size(&rule, max_bytes.saturating_add(1)),
            Err(FetchRefusal::TooLarge { .. })
        ), "expected TooLarge");

        let mut store = RecordingStore::new();
        let rec1 = store.record(&rule, "GET", &start_url, 200, &body, fetched_at);
        let rec2 = store.record(
            &rule,
            "GET",
            &format!("https://{domain}/api/dup"),
            200,
            &body,
            fetched_at,
        );
        prop_assert!(rec1.is_ok());
        prop_assert!(rec2.is_ok());
        prop_assert_eq!(store.body_count(), 1);

        // Replay succeeds inside [fetched_at, fetched_at + ttl_ms], fails outside.
        prop_assert!(store.replay(&rule, "GET", &start_url, fetched_at).is_some());
        prop_assert!(
            store
                .replay(&rule, "GET", &start_url, fetched_at.saturating_add(ttl_ms))
                .is_some()
        );
        prop_assert!(
            store
                .replay(&rule, "GET", &start_url, fetched_at.saturating_sub(1))
                .is_none()
        );
        prop_assert!(
            store
                .replay(
                    &rule,
                    "GET",
                    &start_url,
                    fetched_at.saturating_add(ttl_ms).saturating_add(1)
                )
                .is_none()
        );

        let no_ttl_rule = FetchAllowRule {
            freshness_ttl_ms: None,
            ..rule
        };
        prop_assert!(
            store
                .replay(&no_ttl_rule, "GET", &start_url, fetched_at)
                .is_none()
        );
    }
}
