//! Cross-module property-based tests for `world_cache`, `world_caller_context`,
//! and `runtime_memo` (run 20261223-064449, Refs #20785).
//!
//! ABI scope: host-side native Rust property test exercising `id_worlds`
//! cache, caller-context, and runtime-memo primitives in-process. Does not
//! export or invoke Wasm32 guest `plaza_*` (`../../../examples/roc-world/ABI.md`),
//! browser Wasm32 `web_*` (`../../../examples/roc-web-wasm/ABI.md`), or native
//! `x64musl` stdio (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoSet, RuntimeMemoSetError,
    RuntimeMemoSlot, RuntimeMemoSlotError,
};
use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, cache_key, dll_closure_hash,
    validate_lru_bytes,
};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
    WorldCallerVerifierConfigError,
};
use proptest::prelude::*;
use serde_json::json;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

fn arb_jurisdiction() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn arb_memo_input() -> impl Strategy<Value = RuntimeMemoInput> {
    (
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
        any::<[u8; 32]>(),
    )
        .prop_map(
            |(visibility_scope, program, runtime_profile, state, input)| RuntimeMemoInput {
                visibility_scope,
                program,
                runtime_profile,
                state,
                input,
            },
        )
}

fn mint_hs256_token(
    secret: &[u8],
    issuer: &str,
    audience: &str,
    binding_id: &str,
    jurisdiction: WorldCallerJurisdiction,
    issued_at: u64,
    expires_at: u64,
) -> Result<String, String> {
    let header_json = serde_json::to_vec(&json!({
        "alg": "HS256",
        "typ": WORLD_CALLER_CONTEXT_TYPE,
    }))
    .map_err(|e| e.to_string())?;
    let claims_json = serde_json::to_vec(&json!({
        "iss": issuer,
        "aud": audience,
        "sub": binding_id,
        "jurisdiction": jurisdiction.as_str(),
        "iat": issued_at,
        "exp": expires_at,
    }))
    .map_err(|e| e.to_string())?;
    let header_b64 = URL_SAFE_NO_PAD.encode(header_json);
    let claims_b64 = URL_SAFE_NO_PAD.encode(claims_json);
    let signing_input = format!("{header_b64}.{claims_b64}");
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|e| e.to_string())?;
    mac.update(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig_b64}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_world_caller_context_config_and_hs256_time_window(
        secret_len in 0usize..=48,
        secret_byte in any::<u8>(),
        issuer in "[a-z]{3,12}",
        audience in "[a-z]{3,12}",
        binding_bytes in any::<[u8; 16]>(),
        jurisdiction in arb_jurisdiction(),
        issued_at in 1u64..=1_900_000_000u64,
    ) {
        let secret = vec![secret_byte; secret_len];
        let verifier_res = WorldCallerContextVerifier::new(&secret, &issuer, &audience);
        if secret_len < 32 {
            prop_assert!(matches!(
                verifier_res,
                Err(WorldCallerVerifierConfigError::SecretTooShort)
            ));
            return Ok(());
        }
        let verifier = match verifier_res {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verifier init failed: {err}"))),
        };
        prop_assert!(matches!(
            WorldCallerContextVerifier::new(&secret, "   ", &audience),
            Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        ));

        let binding_id: String = binding_bytes.iter().map(|b| format!("{b:02x}")).collect();
        let expires_at = issued_at + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;
        let token = match mint_hs256_token(
            &secret,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction,
            issued_at,
            expires_at,
        ) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(err)),
        };

        let expected = VerifiedWorldCaller {
            binding_id: binding_id.clone(),
            jurisdiction,
        };
        prop_assert_eq!(verifier.verify(&token, issued_at), Ok(expected.clone()));
        prop_assert_eq!(verifier.verify(&token, expires_at - 1), Ok(expected));
        prop_assert_eq!(verifier.verify(&token, expires_at), Err(InvalidWorldCallerContext));
        prop_assert_eq!(verifier.verify(&token, issued_at - 1), Err(InvalidWorldCallerContext));

        // Non-30s lifetime is refused uniformly even with valid MAC.
        let bad_ttl_token = match mint_hs256_token(
            &secret,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction,
            issued_at,
            expires_at + 1,
        ) {
            Ok(t) => t,
            Err(err) => return Err(TestCaseError::fail(err)),
        };
        prop_assert_eq!(verifier.verify(&bad_ttl_token, issued_at), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn prop_runtime_memo_key_slot_and_set_invariants(
        input in arb_memo_input(),
        entrypoint in "[a-zA-Z0-9_.:/-]{1,32}",
        fuel_spent in 0u64..=1_000_000u64,
        fuel_ceiling in 0u64..=1_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        max_result_bytes in 0usize..=160,
    ) {
        let key_a = match RuntimeMemoKey::derive(input, &entrypoint) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("derive failed: {err:?}"))),
        };
        let key_b = match RuntimeMemoKey::derive(input, &entrypoint) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("derive repeat failed: {err:?}"))),
        };
        prop_assert_eq!(key_a, key_b);
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );
        prop_assert_eq!(
            RuntimeMemoKey::derive(input, "bad entrypoint with spaces"),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, max_result_bytes);
        let store_res = slot.store_execution(input, &entrypoint, fuel_spent, &payload);
        if payload.len() > max_result_bytes {
            prop_assert_eq!(store_res, Err(RuntimeMemoSlotError::ResultTooLarge));
        } else {
            prop_assert_eq!(store_res, Ok(()));
            let lookup_res = slot.lookup(input, &entrypoint, fuel_ceiling);
            if fuel_spent > fuel_ceiling {
                prop_assert_eq!(
                    lookup_res,
                    Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
                );
            } else {
                prop_assert_eq!(lookup_res, Ok(Some(payload.as_slice())));
            }
            slot.clear();
            prop_assert_eq!(slot.lookup(input, &entrypoint, fuel_spent), Ok(None));
        }

        // RuntimeMemoSet enforces entry and byte budgets without evicting existing entries.
        let mut set = RuntimeMemoSet::new(input.visibility_scope, 1, max_result_bytes);
        let set_store = set.store_execution(input, &entrypoint, fuel_spent, &payload);
        if payload.len() > max_result_bytes {
            prop_assert_eq!(set_store, Err(RuntimeMemoSetError::ByteLimit));
        } else {
            prop_assert_eq!(set_store, Ok(()));
            let mut other = input;
            other.state[0] = other.state[0].wrapping_add(1);
            prop_assert_eq!(
                set.store_execution(other, &entrypoint, fuel_spent, &[]),
                Err(RuntimeMemoSetError::EntryLimit)
            );
            // Existing entry remains intact after rejected insertion.
            prop_assert_eq!(
                set.lookup(input, &entrypoint, fuel_spent),
                Ok(Some(payload.as_slice()))
            );
            prop_assert_eq!(set.remove(input, &entrypoint), Ok(true));
            prop_assert_eq!(set.remove(input, &entrypoint), Ok(false));
            // Re-storing after removal succeeds cleanly.
            prop_assert_eq!(
                set.store_execution(input, &entrypoint, fuel_spent, &payload),
                Ok(())
            );
        }
    }

    #[test]
    fn prop_world_cache_key_separation_validation_and_author_scope(
        mut dlls in prop::collection::vec("[a-f0-9]{8,16}", 0..=6),
        source_hash in "[a-f0-9]{16}",
        iface_hash in "[a-f0-9]{16}",
        author_a in "[a-z0-9]{4,12}",
        author_b in "[a-z0-9]{4,12}",
        artifact in prop::collection::vec(any::<u8>(), 1..=96),
        lru_bytes in 1u64..=128u64,
        max_module_bytes in 1u64..=128u64,
    ) {
        // DLL closure hash is order-invariant.
        let h1 = dll_closure_hash(&dlls);
        dlls.reverse();
        let h2 = dll_closure_hash(&dlls);
        prop_assert_eq!(&h1, &h2);

        // validate_lru_bytes matches lru_bytes >= max_module_bytes.
        let valid_budget = validate_lru_bytes(lru_bytes, max_module_bytes).is_ok();
        prop_assert_eq!(valid_budget, lru_bytes >= max_module_bytes);

        // Whole-world key never collides with per-function key.
        let world_input = CacheKeyInput {
            platform_tree_hash: "platform-p1".to_owned(),
            source_closure_hash: source_hash,
            dll_closure_hash: h1,
            compiler_blake3: "compiler-c1".to_owned(),
            target: "wasm32".to_owned(),
            interface_hash: None,
        };
        let mut fn_input = world_input.clone();
        fn_input.interface_hash = Some(iface_hash);
        prop_assert_ne!(cache_key(&world_input), cache_key(&fn_input));

        let tmp = match tempfile::tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let cache = match WorldCache::open(tmp.path().to_path_buf(), lru_bytes) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };

        let outcome = match cache.store(&world_input, &author_a, CacheScope::Author, &artifact, "roc-test") {
            Ok(o) => o,
            Err(err) => return Err(TestCaseError::fail(format!("store failed: {err}"))),
        };
        if (artifact.len() as u64) > lru_bytes {
            prop_assert_eq!(outcome, StoreOutcome::Oversize);
            prop_assert_eq!(cache.entry_count(), 0);
        } else {
            prop_assert_eq!(outcome, StoreOutcome::Stored);
            prop_assert_eq!(cache.entry_count(), 1);
            match cache.lookup(&world_input, &author_a) {
                Ok(Lookup::Hit { artifact: got, .. }) => prop_assert_eq!(got, artifact),
                other => return Err(TestCaseError::fail(format!("expected Hit, got {other:?}"))),
            }
            if author_a != author_b {
                prop_assert!(matches!(cache.lookup(&world_input, &author_b), Ok(Lookup::Miss)));
            }
            let evicted = cache.invalidate_compiler("compiler-c1");
            prop_assert_eq!(evicted, 1);
            prop_assert_eq!(cache.entry_count(), 0);
        }
    }
}
