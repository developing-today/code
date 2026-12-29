#![allow(missing_docs)]

use id_worlds::world_cache::{
    CacheEntry, CacheKeyInput, CacheScope, CacheStats, artifact_hash, cache_key, dll_closure_hash,
};
use proptest::prelude::*;

fn hex64_like() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,32}".prop_map(|s| s)
}

fn cache_scope_strategy() -> impl Strategy<Value = CacheScope> {
    prop_oneof![
        Just(CacheScope::Author),
        Just(CacheScope::Server),
        Just(CacheScope::Public),
    ]
}

proptest! {
    #[test]
    fn dll_closure_hash_is_permutation_invariant_and_64_lowercase_hex(
        mut hashes in prop::collection::vec(hex64_like(), 0..10),
    ) {
        let h_forward = dll_closure_hash(&hashes);
        hashes.reverse();
        let h_reversed = dll_closure_hash(&hashes);

        prop_assert_eq!(&h_forward, &h_reversed);
        prop_assert_eq!(h_forward.len(), 64);
        prop_assert!(h_forward
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }

    #[test]
    fn cache_key_separates_world_and_function_domains(
        platform_tree_hash in hex64_like(),
        source_closure_hash in hex64_like(),
        dll_hash in hex64_like(),
        compiler_blake3 in hex64_like(),
        target in prop_oneof![Just("wasm32".to_owned()), Just("x64musl".to_owned())],
        iface_hash in hex64_like(),
    ) {
        let world_input = CacheKeyInput {
            platform_tree_hash: platform_tree_hash.clone(),
            source_closure_hash: source_closure_hash.clone(),
            dll_closure_hash: dll_hash.clone(),
            compiler_blake3: compiler_blake3.clone(),
            target: target.clone(),
            interface_hash: None,
        };
        let fn_input = CacheKeyInput {
            platform_tree_hash,
            source_closure_hash,
            dll_closure_hash: dll_hash,
            compiler_blake3,
            target,
            interface_hash: Some(iface_hash),
        };

        let world_key = cache_key(&world_input);
        let fn_key = cache_key(&fn_input);

        prop_assert_eq!(world_key.len(), 64);
        prop_assert_eq!(fn_key.len(), 64);
        prop_assert_ne!(world_key, fn_key);
    }

    #[test]
    fn cache_key_is_sensitive_to_every_component(
        a in "[a-z0-9]{4,16}",
        b in "[a-z0-9]{4,16}",
        c in "[a-z0-9]{4,16}",
        d in "[a-z0-9]{4,16}",
    ) {
        let base = CacheKeyInput {
            platform_tree_hash: a.clone(),
            source_closure_hash: b.clone(),
            dll_closure_hash: c.clone(),
            compiler_blake3: d.clone(),
            target: "wasm32".to_owned(),
            interface_hash: None,
        };
        let k_base = cache_key(&base);

        let mut mod_platform = base.clone();
        mod_platform.platform_tree_hash.push('x');
        prop_assert_ne!(&k_base, &cache_key(&mod_platform));

        let mut mod_source = base.clone();
        mod_source.source_closure_hash.push('x');
        prop_assert_ne!(&k_base, &cache_key(&mod_source));

        let mut mod_compiler = base.clone();
        mod_compiler.compiler_blake3.push('x');
        prop_assert_ne!(&k_base, &cache_key(&mod_compiler));

        let mut mod_target = base;
        mod_target.target = "x64musl".to_owned();
        prop_assert_ne!(&k_base, &cache_key(&mod_target));
    }

    #[test]
    fn artifact_hash_is_deterministic_and_bit_sensitive(
        bytes in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in 0usize..256usize,
    ) {
        let h1 = artifact_hash(&bytes);
        let h2 = artifact_hash(&bytes);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);

        let mut mutated = bytes;
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 0x01;
        prop_assert_ne!(h1, artifact_hash(&mutated));
    }

    #[test]
    fn cache_stats_totals_saturate_and_hit_rate_bps_is_bounded(
        hits in any::<u64>(),
        misses in any::<u64>(),
        stores in any::<u64>(),
        lru_evictions in any::<u64>(),
        corrupt_evictions in any::<u64>(),
        invalidations in any::<u64>(),
    ) {
        let stats = CacheStats {
            hits,
            misses,
            stores,
            lru_evictions,
            corrupt_evictions,
            invalidations,
        };
        prop_assert_eq!(stats.total_lookups(), hits.saturating_add(misses));
        prop_assert_eq!(
            stats.total_evictions(),
            lru_evictions
                .saturating_add(corrupt_evictions)
                .saturating_add(invalidations)
        );
        let bps = stats.hit_rate_bps();
        prop_assert!(bps <= 10_000);
        if hits == 0 {
            prop_assert_eq!(bps, 0);
        } else if misses == 0 {
            prop_assert_eq!(bps, 10_000);
        }
    }

    #[test]
    fn cache_entry_and_scope_json_roundtrip(
        key in hex64_like(),
        platform_tree_hash in hex64_like(),
        compiler_blake3 in hex64_like(),
        target in prop_oneof![Just("wasm32".to_owned()), Just("x64musl".to_owned())],
        author in "[a-z0-9_-]{1,16}",
        scope in cache_scope_strategy(),
        art_hash in hex64_like(),
        artifact_bytes in any::<u64>(),
        compiler_version in "[0-9.a-z-]{1,16}",
        created_at in any::<u64>(),
        last_hit_at in any::<u64>(),
        last_used_seq in any::<u64>(),
    ) {
        let entry = CacheEntry {
            key,
            platform_tree_hash,
            compiler_blake3,
            target,
            author,
            scope,
            artifact_hash: art_hash,
            artifact_bytes,
            compiler_version,
            created_at,
            last_hit_at,
            last_used_seq,
        };
        let encoded = serde_json::to_string(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<CacheEntry, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(entry));
        }
    }
}
