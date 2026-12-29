//! Property-based tests covering `id_caps::abuse_terms`, `id_caps::world_facts`,
//! and `id_caps::http_request` invariants and cross-module composition.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::http_request::{
    HTTP_REQUEST_CAP, HostHeaderBinding, HttpMethod, MAX_HTTP_RESPONSE_HEADERS,
    SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS, bindings_for, filter_response_headers,
    http_request_result_value, validate_host_header_bindings, validate_http_request,
};
use id_caps::platform_declaration::{PlatformDeclaration, roc_world_platform_declaration};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_persistence_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

fn fixture_platform(seed: [u8; 32]) -> PlatformDeclaration {
    let key = SigningKey::from_bytes(&seed);
    roc_world_platform_declaration(
        ProviderIdentity::from_verifying_key(&key.verifying_key()),
        1,
        1_700_000_000,
    )
}

fn make_valid_world_facts(
    operator_seed: [u8; 32],
    platform: &PlatformDeclaration,
    world: String,
    ruleset: String,
    epoch: u64,
    persistence_policy: PersistencePolicy,
    issued_at: u64,
    expires_at: Option<u64>,
    cap_mask: u8,
) -> (SigningKey, WorldFacts) {
    let key = SigningKey::from_bytes(&operator_seed);
    let mut caps = Vec::new();
    if cap_mask & 1 != 0 {
        caps.push(String::from("chat.say"));
    }
    if cap_mask & 2 != 0 {
        caps.push(String::from("records.read"));
    }
    if cap_mask & 4 != 0 || caps.is_empty() {
        caps.push(String::from("world.info"));
    }
    let facts = WorldFacts {
        format_version: WORLD_FACTS_FORMAT_VERSION,
        hash_algorithm: String::from(FACTS_HASH_ALGORITHM),
        world,
        operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
        epoch,
        ruleset,
        exercised_capabilities: caps,
        persistence_policy,
        platform_digest: platform.digest(),
        issued_at,
        expires_at,
    };
    (key, facts)
}

proptest! {
    #[test]
    fn abuse_terms_rate_bounds_and_policy_projection(
        burst in prop_oneof![0_u32..=5, 1_u32..=MAX_BURST, (MAX_BURST + 1)..=(MAX_BURST + 50)],
        window_secs in prop_oneof![0_u32..=5, 1_u32..=MAX_WINDOW_SECS, (MAX_WINDOW_SECS + 1)..=(MAX_WINDOW_SECS + 50)],
    ) {
        let rate = RateTerms::new(burst, window_secs);
        // Production `RateTerms::validate` also refuses burst < window_secs:
        // the evaluator refills in whole units/sec, so such a term would
        // refill at zero per second and never recover.
        let expected_ok = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;
        prop_assert_eq!(rate.validate().is_ok(), expected_ok);

        let terms = AbuseTerms { chat: rate };
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        if expected_ok {
            let limits = rate.bucket_limits();
            prop_assert_eq!(limits.frame_burst, u64::from(burst));
            prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
            prop_assert_eq!(limits.bytes_per_sec, 0);
            prop_assert_eq!(limits.byte_burst, 0);

            let policy = terms.chat_policy();
            prop_assert_eq!(policy.authorized, limits);
            prop_assert_eq!(policy.pre_authorization, limits);
            prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
        }
    }

    #[test]
    fn abuse_terms_json_roundtrip_and_unknown_field_rejection(
        burst in 1_u32..=MAX_BURST,
        window_secs in 1_u32..=MAX_WINDOW_SECS,
        extra_key in "[a-z]{3,12}",
    ) {
        let default_terms = AbuseTerms::default();
        prop_assert_eq!(default_terms.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(default_terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(default_terms.validate().is_ok());

        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        let serialized = serde_json::to_string(&terms);
        prop_assert!(serialized.is_ok());
        if let Ok(json_str) = serialized {
            let decoded: Result<AbuseTerms, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(parsed, terms);
            }
        }

        if extra_key != "chat" {
            let mut obj = serde_json::Map::new();
            obj.insert(
                String::from("chat"),
                json!({ "burst": burst, "window_secs": window_secs }),
            );
            obj.insert(extra_key, json!(true));
            let decoded: Result<AbuseTerms, _> =
                serde_json::from_value(serde_json::Value::Object(obj));
            prop_assert!(decoded.is_err());
        }
    }

    #[test]
    fn world_facts_persistence_policy_name_bijection(
        policy in arb_persistence_policy(),
        unknown in "[a-z]{1,12}-[a-z]{1,12}",
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        if unknown != "ephemeral"
            && unknown != "local-durable"
            && unknown != "replicated-durable"
        {
            prop_assert_eq!(PersistencePolicy::from_name(&unknown), None);
        }
    }

    #[test]
    fn world_facts_canonical_wire_and_signature_roundtrip(
        platform_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        world in "[a-z][a-z0-9-]{2,20}",
        ruleset in "[a-z][a-z0-9-]{2,20}",
        epoch in 1_u64..10_000,
        policy in arb_persistence_policy(),
        issued_at in 1_700_000_000_u64..1_800_000_000,
        expiry_delta in proptest::option::of(1_u64..86_400),
        cap_mask in 1_u8..=7,
        flip_idx in 0_usize..64,
    ) {
        let platform = fixture_platform(platform_seed);
        let expires_at = expiry_delta.map(|d| issued_at.saturating_add(d));
        let (key, facts) = make_valid_world_facts(
            operator_seed,
            &platform,
            world,
            ruleset,
            epoch,
            policy,
            issued_at,
            expires_at,
            cap_mask,
        );

        let canonical = facts.canonical_bytes();
        let decoded_facts = WorldFacts::from_canonical_bytes(&canonical);
        prop_assert_eq!(decoded_facts, Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);

        let signed = SignedWorldFacts::sign(facts, &key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));
        prop_assert_eq!(signed.verify_and_validate(&platform, Some(epoch - 1)), Ok(()));

        let mut tampered = signed;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(WorldFactsRefusal::BadSignature));
    }

    #[test]
    fn world_facts_refuses_non_forward_epoch_and_bad_expiry(
        platform_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        epoch in 1_u64..5_000,
        extra_prev in 0_u64..500,
        issued_at in 1_700_000_000_u64..1_800_000_000,
        back_delta in 0_u64..10_000,
    ) {
        let platform = fixture_platform(platform_seed);
        let (_key, facts) = make_valid_world_facts(
            operator_seed,
            &platform,
            String::from("arena-one"),
            String::from("standard-facet"),
            epoch,
            PersistencePolicy::LocalDurable,
            issued_at,
            None,
            7,
        );

        let previous = epoch.saturating_add(extra_prev);
        let err = validate_world_facts(&facts, &platform, Some(previous));
        prop_assert_eq!(
            err.clone(),
            Err(WorldFactsRefusal::EpochNotForward {
                previous,
                offered: epoch,
            })
        );
        if let Err(refusal) = err {
            prop_assert_eq!(refusal.code(), "epoch_not_forward");
        }

        let mut bad_expiry = facts;
        bad_expiry.expires_at = Some(issued_at.saturating_sub(back_delta));
        let exp_err = validate_world_facts(&bad_expiry, &platform, None);
        prop_assert_eq!(exp_err.clone(), Err(WorldFactsRefusal::ExpiryNotAfterIssue));
        if let Err(refusal) = exp_err {
            prop_assert_eq!(refusal.code(), "expiry_not_after_issue");
        }
    }

    #[test]
    fn world_facts_refuses_duplicate_and_unknown_capabilities(
        platform_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        unknown_suffix in "[a-z]{4,12}",
    ) {
        let platform = fixture_platform(platform_seed);
        let (_key, mut dup_facts) = make_valid_world_facts(
            operator_seed,
            &platform,
            String::from("arena-dup"),
            String::from("standard-facet"),
            1,
            PersistencePolicy::Ephemeral,
            1_700_000_100,
            None,
            1,
        );
        dup_facts.exercised_capabilities.push(String::from("chat.say"));
        let dup_err = validate_world_facts(&dup_facts, &platform, None);
        prop_assert_eq!(
            dup_err,
            Err(WorldFactsRefusal::DuplicateEntry(String::from("chat.say")))
        );

        let (_key2, mut unknown_facts) = make_valid_world_facts(
            operator_seed,
            &platform,
            String::from("arena-unk"),
            String::from("standard-facet"),
            1,
            PersistencePolicy::Ephemeral,
            1_700_000_100,
            None,
            1,
        );
        let unknown_cap = format!("unknown.{unknown_suffix}");
        unknown_facts.exercised_capabilities.push(unknown_cap.clone());
        let unk_err = validate_world_facts(&unknown_facts, &platform, None);
        prop_assert_eq!(unk_err, Err(WorldFactsRefusal::UnknownCapability(unknown_cap)));
    }

    #[test]
    fn http_method_parse_case_insensitivity_and_semantics(
        method in arb_http_method(),
        lowercase in any::<bool>(),
        bad_method in "[A-Z]{7,14}",
    ) {
        let raw = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            String::from(method.as_str())
        };
        let parsed = HttpMethod::parse(&raw);
        prop_assert_eq!(parsed, Ok(method));

        // Production `allows_body` is `!matches!(self, Get)` — DELETE may
        // carry a body; only GET may not.
        let expected_body = !matches!(method, HttpMethod::Get);
        let expected_idem = matches!(method, HttpMethod::Get | HttpMethod::Put | HttpMethod::Delete);
        prop_assert_eq!(method.allows_body(), expected_body);
        prop_assert_eq!(method.idempotent(), expected_idem);

        prop_assert!(HttpMethod::parse(&bad_method).is_err());
    }

    #[test]
    fn http_request_validate_allowlist_and_body_rules(
        method in arb_http_method(),
        header_idx in 0_usize..SAFE_REQUEST_HEADERS.len(),
        path_seg in "[a-z0-9]{1,16}",
        body_text in "[a-z0-9 ]{1,32}",
    ) {
        let safe_header = SAFE_REQUEST_HEADERS[header_idx];
        let upper_header = safe_header.to_ascii_uppercase();
        let url = format!("https://api.example.com/{path_seg}");

        let mut headers = serde_json::Map::new();
        headers.insert(upper_header, json!("text/plain"));

        let payload = if method.allows_body() {
            json!({
                "url": url,
                "method": method.as_str(),
                "headers": headers,
                "body": body_text,
            })
        } else {
            json!({
                "url": url,
                "method": method.as_str(),
                "headers": headers,
            })
        };

        let validated = validate_http_request(&payload);
        prop_assert!(validated.is_ok());
        if let Ok(req) = validated {
            prop_assert_eq!(req.host.as_str(), "api.example.com");
            prop_assert_eq!(req.method, method);
            prop_assert_eq!(req.headers.len(), 1);
            prop_assert_eq!(req.headers[0].0.as_str(), safe_header);
        }

        if !method.allows_body() {
            let bad_body_payload = json!({
                "url": "https://api.example.com/no-body",
                "method": method.as_str(),
                "body": body_text,
            });
            prop_assert!(validate_http_request(&bad_body_payload).is_err());
        }

        let forbidden_header_payload = json!({
            "url": "https://api.example.com/auth-blocked",
            "method": "GET",
            "headers": { "Authorization": "Bearer secret" },
        });
        prop_assert!(validate_http_request(&forbidden_header_payload).is_err());
    }

    #[test]
    fn http_request_response_header_filter_and_cross_module_bridge(
        platform_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        resp_idx in 0_usize..SAFE_RESPONSE_HEADERS.len(),
        status in 200_u16..=299,
        burst in 1_u32..=1_000,
        window_secs in 1_u32..=600,
    ) {
        let safe_resp = SAFE_RESPONSE_HEADERS[resp_idx];
        let raw_headers = vec![
            (safe_resp.to_ascii_uppercase(), String::from("ok-value")),
            (String::from("Set-Cookie"), String::from("session=secret")),
            (String::from("X-Internal-Secret"), String::from("drop-me")),
        ];
        let filtered = filter_response_headers(
            raw_headers.iter().map(|(k, v)| (k.as_str(), v.as_bytes())),
        );
        prop_assert!(filtered.len() <= MAX_HTTP_RESPONSE_HEADERS);
        prop_assert_eq!(filtered.get(safe_resp).map(String::as_str), Some("ok-value"));
        prop_assert!(!filtered.contains_key("set-cookie"));
        prop_assert!(!filtered.contains_key("x-internal-secret"));

        let binding = HostHeaderBinding {
            entry: String::from("api.example.com"),
            header: String::from("x-api-key"),
            secret: String::from("service_token"),
        };
        let validated_bindings = validate_host_header_bindings(&[binding]);
        prop_assert!(validated_bindings.is_ok());
        if let Ok(bindings) = validated_bindings {
            // Production `bindings_for` takes a request URL and matches it
            // via `http_fetch_entry_admits(&binding.entry, url)`, not a
            // bare host name.
            prop_assert_eq!(bindings_for(&bindings, "https://api.example.com/status").len(), 1);
            prop_assert!(bindings_for(&bindings, "https://other.example.com/status").is_empty());
        }

        // Construct a validate()-clean term from the generated values:
        // production also requires burst >= window_secs (see above).
        let abuse = AbuseTerms {
            chat: RateTerms::new(burst.max(window_secs), window_secs),
        };
        prop_assert!(abuse.validate().is_ok());

        let platform = fixture_platform(platform_seed);
        let (key, facts) = make_valid_world_facts(
            operator_seed,
            &platform,
            String::from("bridge-world"),
            String::from("standard-facet"),
            1,
            PersistencePolicy::ReplicatedDurable,
            1_700_000_100,
            Some(1_700_003_700),
            7,
        );
        let signed = SignedWorldFacts::sign(facts, &key);
        prop_assert_eq!(signed.verify_and_validate(&platform, None), Ok(()));

        let result_val = http_request_result_value(
            "req-1",
            "https://api.example.com/status",
            status,
            filtered,
            "b2s=",
            2,
        );
        prop_assert_eq!(HTTP_REQUEST_CAP, "http.request");
        prop_assert!(result_val.is_ok());
    }
}
