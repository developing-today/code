//! Property-based invariant tests for `world_cache`, `world_memo`,
//! and `world_memo_shared` (Wave 20 audit, Refs #20785).

use id_worlds::world_cache::{CacheKeyInput, artifact_hash, cache_key, dll_closure_hash};
use id_worlds::world_memo::{MemoEligibility, MemoKeyInput, MemoValue, content_hash, memo_key};
use id_worlds::world_memo_shared::{shared_key, value_result};
use proptest::prelude::*;

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

proptest! {
    #[test]
    fn cache_dll_closure_hash_is_order_invariant_and_lower_hex64(
        mut hashes in prop::collection::vec("[0-9a-f]{8,16}", 0..10),
    ) {
        let forward = dll_closure_hash(&hashes);
        hashes.reverse();
        let reversed = dll_closure_hash(&hashes);
        hashes.sort();
        let sorted = dll_closure_hash(&hashes);

        prop_assert!(is_lower_hex64(&forward));
        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(&forward, &sorted);
    }

    #[test]
    fn cache_key_domain_separates_world_and_function_keys(
        platform_tree_hash in "[0-9a-f]{8,16}",
        source_closure_hash in "[0-9a-f]{8,16}",
        dll_closure_hash_val in "[0-9a-f]{8,16}",
        compiler_blake3 in "[0-9a-f]{8,16}",
        target in prop_oneof![Just("wasm32".to_owned()), Just("x64musl".to_owned())],
        iface in "[0-9a-f]{8,16}",
    ) {
        let world_input = CacheKeyInput {
            platform_tree_hash: platform_tree_hash.clone(),
            source_closure_hash: source_closure_hash.clone(),
            dll_closure_hash: dll_closure_hash_val.clone(),
            compiler_blake3: compiler_blake3.clone(),
            target: target.clone(),
            interface_hash: None,
        };
        let fn_input = CacheKeyInput {
            platform_tree_hash,
            source_closure_hash,
            dll_closure_hash: dll_closure_hash_val,
            compiler_blake3,
            target,
            interface_hash: Some(iface),
        };

        let world_key = cache_key(&world_input);
        let fn_key = cache_key(&fn_input);
        prop_assert!(is_lower_hex64(&world_key));
        prop_assert!(is_lower_hex64(&fn_key));
        prop_assert_ne!(world_key, fn_key);
    }

    #[test]
    fn memo_key_is_deterministic_and_sensitive_to_input_changes(
        artifact in "[0-9a-f]{8,16}",
        interface in "[0-9a-f]{8,16}",
        prior in "[0-9a-f]{8,16}",
        input_a in "[0-9a-f]{8,16}",
        input_b in "[0-9a-f]{8,16}",
        engine in "[a-z0-9._-]{2,10}",
        hw in "[a-z0-9._-]{2,10}",
    ) {
        prop_assume!(input_a != input_b);
        let mk_a = MemoKeyInput {
            artifact_hash: artifact.clone(),
            interface_hash: interface.clone(),
            prior_snapshot_hash: prior.clone(),
            input_hash: input_a,
            engine_config: engine.clone(),
            hardware_class: hw.clone(),
        };
        let mk_b = MemoKeyInput {
            artifact_hash: artifact,
            interface_hash: interface,
            prior_snapshot_hash: prior,
            input_hash: input_b,
            engine_config: engine,
            hardware_class: hw,
        };

        let key_a1 = memo_key(&mk_a);
        let key_a2 = memo_key(&mk_a);
        let key_b = memo_key(&mk_b);
        prop_assert!(is_lower_hex64(&key_a1));
        prop_assert_eq!(&key_a1, &key_a2);
        prop_assert_ne!(key_a1, key_b);
    }

    #[test]
    fn memo_eligibility_requires_certified_pure_and_zero_grants(
        certified_pure in any::<bool>(),
        grants in prop::collection::vec("[a-z*]{1,8}", 0..5),
    ) {
        let elig = MemoEligibility::new(certified_pure, grants.clone());
        prop_assert_eq!(elig.certified_pure(), certified_pure);
        prop_assert_eq!(elig.is_eligible(), certified_pure && grants.is_empty());

        let wildcard = MemoEligibility::new(true, vec!["*".to_owned()]);
        prop_assert!(!wildcard.is_eligible());
    }

    #[test]
    fn shared_key_partitions_by_scope_and_secret_and_rejects_bad_keys(
        secret_a in prop::array::uniform32(any::<u8>()),
        secret_b in prop::array::uniform32(any::<u8>()),
        scope_a in "[a-z]{2,8}",
        scope_b in "[a-z]{2,8}",
        payload in prop::collection::vec(any::<u8>(), 0..32),
        bad_key in "[g-z]{1,64}",
    ) {
        prop_assume!(secret_a != secret_b);
        prop_assume!(scope_a != scope_b);

        let valid_key = content_hash(&payload);
        prop_assert_eq!(&valid_key, &artifact_hash(&payload));
        prop_assert!(is_lower_hex64(&valid_key));

        let Some(k_aa) = shared_key(&secret_a, &scope_a, &valid_key) else {
            return Err(TestCaseError::fail("expected Some for valid hex key"));
        };
        let Some(k_ab) = shared_key(&secret_a, &scope_b, &valid_key) else {
            return Err(TestCaseError::fail("expected Some for scope_b"));
        };
        let Some(k_ba) = shared_key(&secret_b, &scope_a, &valid_key) else {
            return Err(TestCaseError::fail("expected Some for secret_b"));
        };
        prop_assert!(is_lower_hex64(&k_aa));
        prop_assert_ne!(&k_aa, &k_ab);
        prop_assert_ne!(&k_aa, &k_ba);
        prop_assert_eq!(shared_key(&secret_a, &scope_a, &bad_key), None);
    }

    #[test]
    fn shared_value_result_matches_blake3_hashes_and_rejects_malformed_key(
        output in prop::collection::vec(any::<u8>(), 0..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..64),
        key_seed in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let valid_key = content_hash(&key_seed);
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };
        let Some(res) = value_result(&valid_key, &value) else {
            return Err(TestCaseError::fail("expected Some(MemoResult) for valid key"));
        };
        prop_assert_eq!(res.output_hash, *blake3::hash(&output).as_bytes());
        prop_assert_eq!(res.next_snapshot_hash, *blake3::hash(&next_snapshot).as_bytes());
        prop_assert_eq!(value_result("not-a-valid-hex-key", &value), None);
    }
}
