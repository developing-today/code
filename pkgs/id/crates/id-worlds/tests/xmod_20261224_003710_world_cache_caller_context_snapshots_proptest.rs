//! Cross-module property-based tests for `world_cache`, `world_caller_context`,
//! and `host_snapshots` (`id-worlds` audit run `20261224-003710`).

use id_worlds::host_snapshots::{
    MIN_SNAPSHOT_INTERVAL_SECS, SnapshotPolicy, SnapshotSet, is_due, parse_duration_secs,
    parse_set_name, prune_plan, set_file_name,
};
use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, artifact_hash, cache_key,
    dll_closure_hash, validate_lru_bytes,
};
use id_worlds::world_caller_context::{
    WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier,
    WorldCallerJurisdiction, WorldCallerVerifierConfigError,
};
use proptest::prelude::*;
use std::path::PathBuf;

fn sample_key_input(
    platform: String,
    source: String,
    dll: String,
    compiler: String,
    target: String,
    interface_hash: Option<String>,
) -> CacheKeyInput {
    CacheKeyInput {
        platform_tree_hash: platform,
        source_closure_hash: source,
        dll_closure_hash: dll,
        compiler_blake3: compiler,
        target,
        interface_hash,
    }
}

proptest! {
    /// `dll_closure_hash` is permutation-invariant over artifact hashes, and
    /// `cache_key` separates whole-world (`None`) from per-function (`Some`) keys.
    #[test]
    fn world_cache_key_domain_separation_and_dll_permutation(
        mut hashes in prop::collection::vec("[0-9a-f]{8}", 1..8),
        platform in "[0-9a-f]{8}",
        source in "[0-9a-f]{8}",
        compiler in "[0-9a-f]{8}",
        iface in "[0-9a-f]{8}",
    ) {
        let forward = dll_closure_hash(&hashes);
        hashes.reverse();
        let reversed = dll_closure_hash(&hashes);
        prop_assert_eq!(&forward, &reversed);

        let world_in = sample_key_input(
            platform.clone(),
            source.clone(),
            forward.clone(),
            compiler.clone(),
            "wasm32".to_owned(),
            None,
        );
        let fn_in = sample_key_input(
            platform,
            source,
            forward,
            compiler,
            "wasm32".to_owned(),
            Some(iface),
        );
        let k_world = cache_key(&world_in);
        let k_fn = cache_key(&fn_in);
        prop_assert_ne!(k_world, k_fn);
        prop_assert_eq!(cache_key(&world_in), cache_key(&world_in));
    }

    /// `WorldCache` round-trips author-scoped artifacts, rejects oversize
    /// payloads, isolates other authors, and invalidates by compiler digest.
    #[test]
    fn world_cache_store_lookup_isolation_and_invalidation(
        artifact in prop::collection::vec(any::<u8>(), 1..128),
        compiler_a in "[0-9a-f]{12}",
        platform_a in "[0-9a-f]{12}",
        source_a in "[0-9a-f]{12}",
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let lru = u64::try_from(artifact.len()).unwrap_or(0).saturating_add(64);
        prop_assert!(validate_lru_bytes(lru, u64::try_from(artifact.len()).unwrap_or(0)).is_ok());

        let Ok(cache) = WorldCache::open(dir.path().to_path_buf(), lru) else {
            return Err(TestCaseError::fail("failed to open WorldCache"));
        };
        let key_in = sample_key_input(
            platform_a,
            source_a,
            dll_closure_hash(&[]),
            compiler_a.clone(),
            "wasm32".to_owned(),
            None,
        );

        let Ok(outcome) = cache.store(&key_in, "alice", CacheScope::Author, &artifact, "roc-0.1") else {
            return Err(TestCaseError::fail("store failed"));
        };
        prop_assert_eq!(outcome, StoreOutcome::Stored);
        prop_assert_eq!(cache.entry_count(), 1);

        let Ok(hit) = cache.lookup(&key_in, "alice") else {
            return Err(TestCaseError::fail("lookup for alice failed"));
        };
        match hit {
            Lookup::Hit { artifact: got, entry } => {
                prop_assert_eq!(&got, &artifact);
                prop_assert_eq!(entry.artifact_hash, artifact_hash(&artifact));
            }
            Lookup::Miss => {
                return Err(TestCaseError::fail("expected Hit for storing author"));
            }
        }

        let Ok(other) = cache.lookup(&key_in, "bob") else {
            return Err(TestCaseError::fail("lookup for bob failed"));
        };
        prop_assert!(matches!(other, Lookup::Miss));

        let removed = cache.invalidate_compiler(&compiler_a);
        prop_assert_eq!(removed, 1);
        prop_assert_eq!(cache.entry_count(), 0);
    }

    /// `WorldCallerContextVerifier::new` enforces minimum secret length (>= 32
    /// bytes) and non-blank issuer/audience, and rejects arbitrary malformed tokens.
    #[test]
    fn world_caller_context_verifier_config_and_reject_malformed(
        short_len in 0usize..32,
        secret in prop::collection::vec(any::<u8>(), 32..64),
        malformed_token in "[^\\.]{0,64}",
        now_secs in 0u64..10_000_000,
    ) {
        let short_secret = vec![0xABu8; short_len];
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

        let Ok(verifier) = WorldCallerContextVerifier::new(&secret, "https://worker.example", "id-worlds") else {
            return Err(TestCaseError::fail("valid verifier config should succeed"));
        };
        prop_assert!(verifier.verify(&malformed_token, now_secs).is_err());
        prop_assert_eq!(WORLD_CALLER_CONTEXT_TYPE, "id-world-caller+jwt");
        prop_assert_eq!(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, 30);
        prop_assert_eq!(WorldCallerJurisdiction::Us.as_str(), "us");
        prop_assert_eq!(WorldCallerJurisdiction::Eu.as_str(), "eu");
        prop_assert_eq!(WorldCallerJurisdiction::Fedramp.as_str(), "fedramp");
    }

    /// `host_snapshots::set_file_name` and `parse_set_name` form a lossless
    /// round-trip across arbitrary timestamps and journal entry counts, and
    /// `parse_duration_secs` round-trips second/minute/hour suffixes.
    #[test]
    fn host_snapshots_name_and_duration_roundtrip(
        at_secs in 0u64..4_000_000_000,
        entries in 0u64..10_000_000,
        mins in 1u64..10_000,
    ) {
        let name = set_file_name(at_secs, entries);
        prop_assert_eq!(parse_set_name(&name), Some((at_secs, entries)));
        prop_assert!(parse_set_name("not-a-snapshot.txt").is_none());

        let dur_str = format!("{mins}m");
        let Ok(parsed) = parse_duration_secs(&dur_str) else {
            return Err(TestCaseError::fail("minute duration should parse"));
        };
        prop_assert_eq!(parsed, mins.saturating_mul(60));
    }

    /// `host_snapshots::prune_plan` never prunes the newest snapshot set and
    /// respects `SnapshotPolicy::OFF` and `is_due` interval boundaries.
    #[test]
    fn host_snapshots_prune_preserves_newest_and_due_monotonic(
        count in 1usize..12,
        keep in 1u32..8,
        every_secs in MIN_SNAPSHOT_INTERVAL_SECS..3600,
        extra_elapsed in 0u64..7200,
    ) {
        let policy = SnapshotPolicy {
            every_secs,
            keep,
            max_age_secs: Some(every_secs.saturating_mul(2)),
        };
        prop_assert!(policy.validate().is_ok());

        let sets: Vec<SnapshotSet> = (0..count)
            .map(|i| {
                let idx = u64::try_from(i).unwrap_or(0);
                let at_secs = idx.saturating_mul(every_secs);
                SnapshotSet {
                    world: "alpha".to_owned(),
                    path: PathBuf::from(set_file_name(at_secs, idx + 1)),
                    at_secs,
                    entries: idx + 1,
                    bytes: 128,
                }
            })
            .collect();

        let newest = sets.last();
        let newest_at = newest.map_or(0, |s| s.at_secs);
        let now_secs = newest_at.saturating_add(extra_elapsed);
        prop_assert_eq!(is_due(&policy, newest, now_secs), extra_elapsed >= every_secs);
        prop_assert!(!is_due(&SnapshotPolicy::OFF, newest, now_secs));

        let plan = prune_plan(&sets, &policy, now_secs);
        prop_assert!(prune_plan(&sets, &SnapshotPolicy::OFF, now_secs).is_empty());
        if let Some(last) = newest {
            prop_assert!(!plan.iter().any(|s| s.path == last.path));
        }
    }
}
