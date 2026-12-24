//! Cross-module property tests for `world_cache`, `world_caller_context`,
//! and `world_memo` (`id-worlds` audit batch `20261224-054447`).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, artifact_hash, cache_key,
    dll_closure_hash, validate_lru_bytes,
};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, WORLD_CALLER_CONTEXT_TYPE,
    WorldCallerContextVerifier, WorldCallerJurisdiction, WorldCallerVerifierConfigError,
};
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use proptest::prelude::*;
use sha2::Sha256;
use tempfile::TempDir;

type HmacSha256 = Hmac<Sha256>;

fn binding_id_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{32}"
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn sign_caller_token(
    secret: &[u8],
    issuer: &str,
    audience: &str,
    subject: &str,
    jurisdiction: WorldCallerJurisdiction,
    iat: u64,
    exp: u64,
) -> Result<String, TestCaseError> {
    let header = serde_json::json!({
        "alg": "HS256",
        "typ": WORLD_CALLER_CONTEXT_TYPE,
    });
    let claims = serde_json::json!({
        "iss": issuer,
        "aud": audience,
        "sub": subject,
        "jurisdiction": jurisdiction.as_str(),
        "iat": iat,
        "exp": exp,
    });
    let h_seg = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&header)
            .map_err(|err| TestCaseError::fail(format!("serialize header: {err}")))?,
    );
    let c_seg = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&claims)
            .map_err(|err| TestCaseError::fail(format!("serialize claims: {err}")))?,
    );
    let signing_input = format!("{h_seg}.{c_seg}");
    let mut mac = HmacSha256::new_from_slice(secret)
        .map_err(|err| TestCaseError::fail(format!("hmac init: {err}")))?;
    mac.update(signing_input.as_bytes());
    let sig_seg = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig_seg}"))
}

fn make_cache_input(
    platform: &str,
    source: &str,
    compiler: &str,
    interface: Option<String>,
) -> CacheKeyInput {
    CacheKeyInput {
        platform_tree_hash: platform.to_owned(),
        source_closure_hash: source.to_owned(),
        dll_closure_hash: dll_closure_hash(&[]),
        compiler_blake3: compiler.to_owned(),
        target: "wasm32".to_owned(),
        interface_hash: interface,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_verified_caller_scopes_world_cache_and_pure_memo_isolation(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        caller_a in binding_id_strategy(),
        caller_b in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 1_700_000_000u64..1_800_000_000u64,
        offset in 0u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        artifact in prop::collection::vec(any::<u8>(), 4..256),
        output in prop::collection::vec(any::<u8>(), 1..128),
        next_snap in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(caller_a != caller_b);
        let verifier = WorldCallerContextVerifier::new(&secret, "worker.id", "world.session")
            .map_err(|err| TestCaseError::fail(format!("verifier new: {err}")))?;
        let token_a = sign_caller_token(
            &secret,
            "worker.id",
            "world.session",
            &caller_a,
            jurisdiction,
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        let token_b = sign_caller_token(
            &secret,
            "worker.id",
            "world.session",
            &caller_b,
            jurisdiction,
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        let verified_a = verifier
            .verify(&token_a, iat + offset)
            .map_err(|err| TestCaseError::fail(format!("verify a: {err}")))?;
        let verified_b = verifier
            .verify(&token_b, iat + offset)
            .map_err(|err| TestCaseError::fail(format!("verify b: {err}")))?;
        prop_assert_eq!(verified_a.binding_id.as_str(), caller_a.as_str());
        prop_assert_eq!(verified_a.jurisdiction, jurisdiction);

        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let cache = WorldCache::open(dir.path().join("compile"), 64 * 1024)
            .map_err(|err| TestCaseError::fail(format!("cache open: {err}")))?;
        let memo = PureCallMemo::open(dir.path().join("memo"), 64 * 1024)
            .map_err(|err| TestCaseError::fail(format!("memo open: {err}")))?;

        let c_input = make_cache_input(
            &content_hash(b"platform"),
            &content_hash(b"source"),
            &content_hash(b"compiler"),
            Some(content_hash(b"iface")),
        );
        let outcome = cache
            .store(
                &c_input,
                &verified_a.binding_id,
                CacheScope::Author,
                &artifact,
                "roc-test",
            )
            .map_err(|err| TestCaseError::fail(format!("cache store: {err}")))?;
        prop_assert!(matches!(outcome, StoreOutcome::Stored { .. }), "expected Stored");

        let hit_a = cache
            .lookup(&c_input, &verified_a.binding_id)
            .map_err(|err| TestCaseError::fail(format!("cache lookup a: {err}")))?;
        let miss_b = cache
            .lookup(&c_input, &verified_b.binding_id)
            .map_err(|err| TestCaseError::fail(format!("cache lookup b: {err}")))?;
        prop_assert!(matches!(hit_a, Lookup::Hit { .. }), "expected Hit");
        prop_assert!(matches!(miss_b, Lookup::Miss));

        let m_input = MemoKeyInput {
            artifact_hash: artifact_hash(&artifact),
            interface_hash: content_hash(b"iface"),
            prior_snapshot_hash: content_hash(b"snap0"),
            input_hash: content_hash(b"event0"),
            engine_config: "wasmtime-v1".to_owned(),
            hardware_class: "x86_64".to_owned(),
        };
        let elig = MemoEligibility::new(true, std::iter::empty());
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: next_snap.clone(),
        };
        let m_store = memo
            .store(&m_input, &verified_a.binding_id, CacheScope::Author, &elig, &val)
            .map_err(|err| TestCaseError::fail(format!("memo store: {err}")))?;
        prop_assert!(matches!(m_store, MemoStoreOutcome::Stored { .. }), "expected Stored");

        let m_hit_a = memo
            .lookup(&m_input, &verified_a.binding_id, &elig)
            .map_err(|err| TestCaseError::fail(format!("memo lookup a: {err}")))?;
        let m_miss_b = memo
            .lookup(&m_input, &verified_b.binding_id, &elig)
            .map_err(|err| TestCaseError::fail(format!("memo lookup b: {err}")))?;
        match m_hit_a {
            MemoLookup::Hit { value, .. } => {
                prop_assert_eq!(value.output, output);
                prop_assert_eq!(value.next_snapshot, next_snap);
            }
            other => return Err(TestCaseError::fail(format!("expected memo hit, got {other:?}"))),
        }
        prop_assert!(matches!(m_miss_b, MemoLookup::Miss));
    }

    #[test]
    fn prop_caller_context_time_window_and_config_guards(
        short_len in 0usize..32,
        secret in prop::collection::vec(any::<u8>(), 32..48),
        binding in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 100u64..1_000_000_000u64,
        bad_delta in 1u64..60,
    ) {
        let short_secret = vec![0x42u8; short_len];
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&short_secret, "iss", "aud").err(),
            Some(WorldCallerVerifierConfigError::SecretTooShort)
        );
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&secret, "   ", "aud").err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&secret, "iss", "").err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );

        let verifier = WorldCallerContextVerifier::new(&secret, "iss", "aud")
            .map_err(|err| TestCaseError::fail(format!("verifier new: {err}")))?;
        let valid = sign_caller_token(
            &secret,
            "iss",
            "aud",
            &binding,
            jurisdiction,
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        prop_assert!(verifier.verify(&valid, iat).is_ok());
        prop_assert!(verifier.verify(&valid, iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS - 1).is_ok());
        prop_assert_eq!(
            verifier.verify(&valid, iat - 1),
            Err(InvalidWorldCallerContext)
        );
        prop_assert_eq!(
            verifier.verify(&valid, iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS),
            Err(InvalidWorldCallerContext)
        );

        let wrong_exp = sign_caller_token(
            &secret,
            "iss",
            "aud",
            &binding,
            jurisdiction,
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS + bad_delta,
        )?;
        prop_assert_eq!(verifier.verify(&wrong_exp, iat), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn prop_compile_cache_and_memo_keys_are_domain_separated(
        h1 in hex64_strategy(),
        h2 in hex64_strategy(),
        h3 in hex64_strategy(),
        h4 in hex64_strategy(),
        h5 in hex64_strategy(),
    ) {
        let world_key = cache_key(&make_cache_input(&h1, &h2, &h3, None));
        let func_key = cache_key(&make_cache_input(&h1, &h2, &h3, Some(h4.clone())));
        let m_key = memo_key(&MemoKeyInput {
            artifact_hash: h1.clone(),
            interface_hash: h2.clone(),
            prior_snapshot_hash: h3.clone(),
            input_hash: h4.clone(),
            engine_config: h5.clone(),
            hardware_class: "wasm32".to_owned(),
        });

        prop_assert_eq!(world_key.len(), 64);
        prop_assert_eq!(func_key.len(), 64);
        prop_assert_eq!(m_key.len(), 64);
        prop_assert_ne!(&world_key, &func_key);
        prop_assert_ne!(&world_key, &m_key);
        prop_assert_ne!(&func_key, &m_key);

        let dll_ab = dll_closure_hash(&[h1.clone(), h2.clone()]);
        let dll_ba = dll_closure_hash(&[h2, h1]);
        prop_assert_eq!(dll_ab, dll_ba);
    }

    #[test]
    fn prop_ineligible_memo_refused_while_compile_cache_still_serves(
        caller in binding_id_strategy(),
        cap_name in "[a-z][a-z0-9._]{2,16}",
        certified_pure in any::<bool>(),
        artifact in prop::collection::vec(any::<u8>(), 4..128),
        output in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let cache = WorldCache::open(dir.path().join("compile"), 64 * 1024)
            .map_err(|err| TestCaseError::fail(format!("cache open: {err}")))?;
        let memo = PureCallMemo::open(dir.path().join("memo"), 64 * 1024)
            .map_err(|err| TestCaseError::fail(format!("memo open: {err}")))?;

        let c_input = make_cache_input(
            &content_hash(b"plat"),
            &content_hash(b"src"),
            &content_hash(b"roc"),
            None,
        );
        let stored = cache
            .store(&c_input, &caller, CacheScope::Author, &artifact, "roc-1")
            .map_err(|err| TestCaseError::fail(format!("cache store: {err}")))?;
        prop_assert!(matches!(stored, StoreOutcome::Stored { .. }), "expected Stored");

        let ineligible = if certified_pure {
            MemoEligibility::new(true, [cap_name])
        } else {
            MemoEligibility::new(false, std::iter::empty())
        };
        prop_assert!(!ineligible.is_eligible());

        let m_input = MemoKeyInput {
            artifact_hash: artifact_hash(&artifact),
            interface_hash: content_hash(b"iface"),
            prior_snapshot_hash: content_hash(b"s0"),
            input_hash: content_hash(b"in"),
            engine_config: "cfg".to_owned(),
            hardware_class: "hw".to_owned(),
        };
        let val = MemoValue {
            output,
            next_snapshot: b"s1".to_vec(),
        };
        let m_store = memo
            .store(&m_input, &caller, CacheScope::Author, &ineligible, &val)
            .map_err(|err| TestCaseError::fail(format!("memo store: {err}")))?;
        prop_assert!(matches!(m_store, MemoStoreOutcome::Ineligible));

        let m_lookup = memo
            .lookup(&m_input, &caller, &ineligible)
            .map_err(|err| TestCaseError::fail(format!("memo lookup: {err}")))?;
        prop_assert!(matches!(m_lookup, MemoLookup::Ineligible));
        prop_assert!(matches!(
            cache
                .lookup(&c_input, &caller)
                .map_err(|err| TestCaseError::fail(format!("cache lookup: {err}")))?,
            Lookup::Hit { .. }
        ), "expected Hit");
    }

    #[test]
    fn prop_cache_and_memo_oversize_and_lru_validation(
        caller in binding_id_strategy(),
        budget in 16u64..128,
        extra in 1usize..64,
    ) {
        prop_assert!(validate_lru_bytes(0, 1).is_err());
        prop_assert!(validate_lru_bytes(budget, budget).is_ok());
        prop_assert!(validate_lru_bytes(budget, budget + 1).is_err());

        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let cache = WorldCache::open(dir.path().join("compile"), budget)
            .map_err(|err| TestCaseError::fail(format!("cache open: {err}")))?;
        let memo = PureCallMemo::open(dir.path().join("memo"), budget)
            .map_err(|err| TestCaseError::fail(format!("memo open: {err}")))?;

        let big_bytes = vec![0xABu8; usize::try_from(budget).unwrap_or(128) + extra];
        let c_input = make_cache_input(
            &content_hash(b"p"),
            &content_hash(b"s"),
            &content_hash(b"c"),
            None,
        );
        let c_out = cache
            .store(&c_input, &caller, CacheScope::Author, &big_bytes, "roc-1")
            .map_err(|err| TestCaseError::fail(format!("cache store: {err}")))?;
        prop_assert!(matches!(c_out, StoreOutcome::Oversize));
        prop_assert!(cache.is_empty());

        let m_input = MemoKeyInput {
            artifact_hash: content_hash(b"a"),
            interface_hash: content_hash(b"i"),
            prior_snapshot_hash: content_hash(b"p0"),
            input_hash: content_hash(b"in"),
            engine_config: "cfg".to_owned(),
            hardware_class: "hw".to_owned(),
        };
        let elig = MemoEligibility::new(true, std::iter::empty());
        let m_out = memo
            .store(
                &m_input,
                &caller,
                CacheScope::Author,
                &elig,
                &MemoValue {
                    output: big_bytes,
                    next_snapshot: vec![1],
                },
            )
            .map_err(|err| TestCaseError::fail(format!("memo store: {err}")))?;
        prop_assert!(matches!(m_out, MemoStoreOutcome::Oversize));
        prop_assert_eq!(memo.entry_count(), 0);
    }
}
