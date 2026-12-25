//! Cross-module property-based tests for `world_cache`, `runtime_memo`, and
//! `world_memo_shared` (`id-worlds` audit run `20261224-133346`, pick #3 `[a8843a72cc8a]`).
//!
//! Covers compiled-world cache key domain separation, author isolation, and
//! determinism-proof gating (`world_cache`), volatile runtime memo key/slot/set
//! bounds (`runtime_memo`), and shared pure-call memo key partitioning,
//! admission, and builder quarantine (`world_memo_shared`).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{TrustLedger, VerificationPosture};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoRecord, RuntimeMemoSet,
    RuntimeMemoSetError, RuntimeMemoSlot, RuntimeMemoSlotError,
};
use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, cache_key, dll_closure_hash,
    validate_lru_bytes,
};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value,
};
use proptest::prelude::*;
use tempfile::TempDir;

fn to_hex_32(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

fn arb_runtime_input() -> impl Strategy<Value = RuntimeMemoInput> {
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

fn arb_memo_value() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..64),
        prop::collection::vec(any::<u8>(), 0..64),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `dll_closure_hash` is permutation-invariant, `cache_key` strictly separates
    /// whole-world keys (`interface_hash: None`) from per-function keys
    /// (`interface_hash: Some(...)`), and `validate_lru_bytes` enforces its bound.
    #[test]
    fn prop_world_cache_key_domain_separation_and_dll_order_invariance(
        dlls in prop::collection::vec("[0-9a-f]{8}", 0..6),
        platform in "[0-9a-f]{16}",
        source in "[0-9a-f]{16}",
        compiler in "[0-9a-f]{16}",
        iface in "[0-9a-f]{16}",
        lru_bytes in 0u64..=10_000,
        max_mod_bytes in 1u64..=5_000,
    ) {
        let mut reversed = dlls.clone();
        reversed.reverse();
        let h1 = dll_closure_hash(&dlls);
        let h2 = dll_closure_hash(&reversed);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);

        let world_in = CacheKeyInput {
            platform_tree_hash: platform.clone(),
            source_closure_hash: source.clone(),
            dll_closure_hash: h1.clone(),
            compiler_blake3: compiler.clone(),
            target: "wasm32".to_owned(),
            interface_hash: None,
        };
        let fn_in = CacheKeyInput {
            interface_hash: Some(iface),
            ..world_in.clone()
        };
        let k_world = cache_key(&world_in);
        let k_fn = cache_key(&fn_in);
        prop_assert_ne!(k_world, k_fn);

        let valid = validate_lru_bytes(lru_bytes, max_mod_bytes);
        prop_assert_eq!(valid.is_ok(), lru_bytes >= max_mod_bytes);
    }

    /// `WorldCache` isolates `CacheScope::Author` entries across authors,
    /// gates `CacheScope::Server` hits behind `record_determinism_proof`,
    /// rejects oversize payloads, and purges entries on `invalidate_compiler`.
    #[test]
    fn prop_world_cache_author_isolation_and_determinism_proof(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        compiler_hex in "[0-9a-f]{16}",
        platform_hex in "[0-9a-f]{16}",
        source_hex in "[0-9a-f]{16}",
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
        let cache = WorldCache::open(dir.path().to_path_buf(), 4096)
            .map_err(|err| TestCaseError::fail(format!("WorldCache::open failed: {err}")))?;

        let input = CacheKeyInput {
            platform_tree_hash: platform_hex.clone(),
            source_closure_hash: source_hex,
            dll_closure_hash: dll_closure_hash(&[]),
            compiler_blake3: compiler_hex.clone(),
            target: "wasm32".to_owned(),
            interface_hash: None,
        };

        // Oversize artifact is refused cleanly without changing entry count.
        let oversize = vec![0xABu8; 5000];
        let over_res = cache
            .store(&input, "alice", CacheScope::Author, &oversize, "roc-test")
            .map_err(|err| TestCaseError::fail(format!("oversize store failed: {err}")))?;
        prop_assert!(matches!(over_res, StoreOutcome::Oversize), "expected StoreOutcome::Oversize");
        prop_assert!(cache.is_empty());

        // Author-scoped store hits for alice and misses for bob.
        let stored = cache
            .store(&input, "alice", CacheScope::Author, &payload, "roc-test")
            .map_err(|err| TestCaseError::fail(format!("author store failed: {err}")))?;
        prop_assert!(matches!(stored, StoreOutcome::Stored { .. }), "expected StoreOutcome::Stored");
        prop_assert_eq!(cache.entry_count(), 1);
        prop_assert!(matches!(
            cache.lookup(&input, "alice")
                .map_err(|err| TestCaseError::fail(format!("lookup alice failed: {err}")))?,
            Lookup::Hit(_)
        ), "expected Lookup::Hit");
        prop_assert!(matches!(
            cache.lookup(&input, "bob")
                .map_err(|err| TestCaseError::fail(format!("lookup bob failed: {err}")))?,
            Lookup::Miss
        ), "expected Lookup::Miss");

        // Server-scoped store requires a determinism proof before bob can hit.
        let _ = cache
            .store(&input, "alice", CacheScope::Server, &payload, "roc-test")
            .map_err(|err| TestCaseError::fail(format!("server store failed: {err}")))?;
        prop_assert!(!cache.has_determinism_proof(&compiler_hex, &platform_hex));
        prop_assert!(matches!(
            cache.lookup(&input, "bob")
                .map_err(|err| TestCaseError::fail(format!("unproven lookup failed: {err}")))?,
            Lookup::Miss
        ), "expected Lookup::Miss");

        cache
            .record_determinism_proof(&compiler_hex, &platform_hex)
            .map_err(|err| TestCaseError::fail(format!("record_determinism_proof failed: {err}")))?;
        prop_assert!(cache.has_determinism_proof(&compiler_hex, &platform_hex));
        prop_assert!(matches!(
            cache.lookup(&input, "bob")
                .map_err(|err| TestCaseError::fail(format!("proven lookup failed: {err}")))?,
            Lookup::Hit(_)
        ), "expected Lookup::Hit");

        let removed = cache.invalidate_compiler(&compiler_hex);
        prop_assert_eq!(removed, 1);
        prop_assert!(cache.is_empty());
    }

    /// `RuntimeMemoKey`, `RuntimeMemoRecord`, `RuntimeMemoSlot`, and
    /// `RuntimeMemoSet` enforce entrypoint validation, tamper rejection, scope
    /// isolation, and strict entry/byte budget conservation.
    #[test]
    fn prop_runtime_memo_key_slot_and_set_bounds(
        input in arb_runtime_input(),
        other_scope in any::<[u8; 32]>(),
        entrypoint in "[A-Za-z0-9_.:/-]{1,32}",
        result_bytes in prop::collection::vec(any::<u8>(), 1..64),
        fuel_spent in 1u64..=100_000,
    ) {
        prop_assume!(other_scope != input.visibility_scope);

        prop_assert_eq!(
            RuntimeMemoKey::derive(input, ""),
            Err(RuntimeMemoError::EmptyEntrypoint)
        );
        let key_a = RuntimeMemoKey::derive(input, &entrypoint)
            .map_err(|err| TestCaseError::fail(format!("derive failed: {err}")))?;
        let key_b = RuntimeMemoKey::derive(input, &entrypoint)
            .map_err(|err| TestCaseError::fail(format!("derive repeat failed: {err}")))?;
        prop_assert_eq!(key_a, key_b);

        let rec = RuntimeMemoRecord::from_execution(key_a, fuel_spent, &result_bytes);
        prop_assert_eq!(rec.call(), key_a);
        prop_assert_eq!(rec.fuel_spent(), fuel_spent);
        prop_assert_eq!(rec.verify(key_a, &result_bytes), Ok(()));

        let mut tampered = result_bytes.clone();
        tampered[0] ^= 0xFF;
        prop_assert!(rec.verify(key_a, &tampered).is_err());

        // Slot enforces scope and byte cap.
        let mut wrong_slot = RuntimeMemoSlot::new(other_scope, 1024);
        prop_assert_eq!(
            wrong_slot.store_execution(input, &entrypoint, fuel_spent, &result_bytes),
            Err(RuntimeMemoSlotError::ScopeMismatch)
        );
        let mut slot = RuntimeMemoSlot::new(input.visibility_scope, 1024);
        prop_assert!(slot.is_empty());
        prop_assert!(
            slot.store_execution(input, &entrypoint, fuel_spent, &result_bytes).is_ok()
        );
        prop_assert_eq!(slot.retained_bytes(), result_bytes.len());
        prop_assert_eq!(
            slot.lookup(input, &entrypoint).map(|(_, bytes)| bytes),
            Ok(Some(result_bytes.as_slice()))
        );

        // Set conserves len + remaining_entries and retained_bytes + remaining_bytes.
        let max_entries = 2usize;
        let max_bytes = 256usize;
        let mut set = RuntimeMemoSet::new(input.visibility_scope, max_entries, max_bytes);
        prop_assert!(
            set.store_execution(input, &entrypoint, fuel_spent, &result_bytes).is_ok()
        );
        prop_assert_eq!(set.len() + set.remaining_entries(), max_entries);
        prop_assert_eq!(set.retained_bytes() + set.remaining_bytes(), max_bytes);
        prop_assert_eq!(
            set.lookup(input, &entrypoint).map(|(_, bytes)| bytes),
            Ok(Some(result_bytes.as_slice()))
        );

        let too_big = vec![0u8; max_bytes + 1];
        prop_assert!(matches!(
            set.store_execution(input, &entrypoint, fuel_spent, &too_big),
            Err(RuntimeMemoSetError::ResultTooLarge { .. })
        ), "expected Err(RuntimeMemoSetError::ResultTooLarge)");
    }

    /// `world_memo_shared` partitions `shared_key` by secret and scope, rejects
    /// malformed keys and ineligible offers, serves validly signed offers from
    /// trusted builders, and quarantines dishonest builders during `audit_offer`.
    #[test]
    fn prop_shared_memo_key_partition_admit_and_quarantine(
        key_bytes in any::<[u8; 32]>(),
        secret in any::<[u8; 32]>(),
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,16}",
        scope_b in "[a-z0-9_-]{1,16}",
        val in arb_memo_value(),
    ) {
        prop_assume!(scope_a != scope_b);
        let hex_key = to_hex_32(&key_bytes);
        let sk_a = shared_key(&secret, &scope_a, &hex_key)
            .ok_or_else(|| TestCaseError::fail("valid hex key must partition"))?;
        let sk_b = shared_key(&secret, &scope_b, &hex_key)
            .ok_or_else(|| TestCaseError::fail("valid hex key must partition"))?;
        prop_assert_eq!(sk_a.len(), 64);
        prop_assert_ne!(sk_a, sk_b);
        prop_assert!(shared_key(&secret, &scope_a, "not-hex").is_none());

        let builder = SigningKey::from_bytes(&builder_seed);
        let receipt = sign_value(&builder, &hex_key, &val)
            .ok_or_else(|| TestCaseError::fail("sign_value must succeed for valid hex key"))?;
        let offer = SharedMemoOffer {
            value: val.clone(),
            receipts: vec![receipt],
        };
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder.verifying_key().to_bytes()]),
            spot_check_per_mille: 0,
        };
        let mut ledger = TrustLedger::new();

        // Bad key refuses cleanly.
        prop_assert_eq!(
            admit_offer(
                &MemoEligibility::Eligible,
                &posture,
                &ledger,
                &audit_seed,
                "bad-key",
                &offer,
            ),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );

        // Trusted builder receipt is served.
        let served = admit_offer(
            &MemoEligibility::Eligible,
            &posture,
            &ledger,
            &audit_seed,
            &hex_key,
            &offer,
        );
        prop_assert!(matches!(served, SharedAdmission::Serve { .. }), "expected SharedAdmission::Serve");

        // Auditing against a conflicting recomputed value quarantines the builder.
        let mut conflicting = val;
        conflicting.output.push(0x42);
        let outcome = audit_offer(&mut ledger, &hex_key, &conflicting, &offer)
            .ok_or_else(|| TestCaseError::fail("audit_offer must succeed for valid hex key"))?;
        prop_assert!(!outcome.quarantined.is_empty());
    }
}
