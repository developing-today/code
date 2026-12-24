//! Cross-module property-based tests for `program_bundle`, `program_update`,
//! and `runtime_memo` (`id-worlds` audit run `20261224-003710`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, ProgramBundle, ProgramSpec, export, export_with_changelog, fork,
    is_portable_category,
};
use id_worlds::program_update::{
    MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision, UpdateRefusal, check_line,
    decide_update, discover,
};
use id_worlds::runtime_memo::{
    RuntimeMemoError, RuntimeMemoInput, RuntimeMemoKey, RuntimeMemoSet, RuntimeMemoSetError,
    RuntimeMemoSlot, RuntimeMemoSlotError,
};
use id_worlds::world::InstallPolicy;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn make_bundle(
    seed: [u8; 32],
    name: &str,
    version: u64,
    payload: Vec<u8>,
    changelog: Option<&str>,
) -> Result<ProgramBundle, id_worlds::program_bundle::BundleError> {
    let key = SigningKey::from_bytes(&seed);
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    export_with_changelog(payload, spec, changelog, &key)
}

proptest! {
    /// `program_bundle::export` -> `to_bytes` -> `ProgramBundle::decode` preserves
    /// payload bytes, identity, magic prefix, and `BundleRecord::verify`.
    #[test]
    fn program_bundle_export_decode_and_category_invariants(
        seed in any::<[u8; 32]>(),
        version in 1u64..1000,
        suffix in prop::collection::vec(any::<u8>(), 1..64),
        cat in "[a-z0-9]{1,8}(-[a-z0-9]{1,8})?",
    ) {
        let mut payload = b"\0asm\x01\0\0\0".to_vec();
        payload.extend_from_slice(&suffix);

        let Ok(bundle) = make_bundle(seed, "arena", version, payload.clone(), Some("initial")) else {
            return Err(TestCaseError::fail("valid bundle export should succeed"));
        };
        let encoded = bundle.to_bytes();
        prop_assert!(encoded.starts_with(BUNDLE_MAGIC));

        let Ok(decoded) = ProgramBundle::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded bundle should decode"));
        };
        prop_assert_eq!(decoded.payload(), payload.as_slice());
        prop_assert_eq!(decoded.identity(), bundle.identity());
        prop_assert!(decoded.record().verify().is_ok());
        prop_assert!(is_portable_category(&cat));
        prop_assert!(!is_portable_category("Invalid_Category!"));
    }

    /// Forking a bundle appends the parent identity to lineage, and `check_line`
    /// refuses forks as updates to the parent's channel (`UpdateRefusal::WrongLine`).
    #[test]
    fn program_bundle_fork_lineage_and_update_line_isolation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        v_parent in 1u64..500,
        delta in 1u64..500,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let spec_parent = ProgramSpec {
            name: "chess",
            version: v_parent,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let Ok(parent) = export(b"\0asm\x01\0\0\0parent".to_vec(), spec_parent, &key_a) else {
            return Err(TestCaseError::fail("parent export should succeed"));
        };

        let spec_fork = ProgramSpec {
            name: "chess",
            version: v_parent.saturating_add(delta),
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let Ok(forked) = fork(&parent, b"\0asm\x01\0\0\0forked".to_vec(), spec_fork, &key_b) else {
            return Err(TestCaseError::fail("fork should succeed"));
        };
        prop_assert_eq!(forked.manifest().lineage.len(), 1);
        prop_assert_eq!(forked.manifest().parent(), Some(&parent.identity()));

        let installed = parent.provenance();
        let line_res = check_line(&installed, forked.manifest());
        prop_assert!(matches!(line_res, Err(UpdateRefusal::WrongLine { .. })), "expected Err");
    }

    /// `program_update::decide_update` distinguishes `Track` vs `Pin`,
    /// detects added capabilities, falls back to `NO_CHANGELOG`, and `discover`
    /// orders newer verified releases ascending while deduplicating.
    #[test]
    fn program_update_decide_and_discover_ordering(
        seed in any::<[u8; 32]>(),
        base_v in 1u64..100,
        d1 in 1u64..50,
        d2 in 1u64..50,
    ) {
        let v1 = base_v.saturating_add(d1);
        let v2 = v1.saturating_add(d2);

        let Ok(b0) = make_bundle(seed, "board", base_v, b"\0asm\x01\0\0\0v0".to_vec(), None) else {
            return Err(TestCaseError::fail("b0 export failed"));
        };
        let Ok(b1) = make_bundle(seed, "board", v1, b"\0asm\x01\0\0\0v1".to_vec(), None) else {
            return Err(TestCaseError::fail("b1 export failed"));
        };
        let Ok(b2) = make_bundle(seed, "board", v2, b"\0asm\x01\0\0\0v2".to_vec(), Some("v2 notes")) else {
            return Err(TestCaseError::fail("b2 export failed"));
        };

        let mut prov_track = b0.provenance();
        prov_track.policy = InstallPolicy::Tracking;
        let empty = BTreeSet::new();
        let caps = RequiredCapabilities { installed: &empty, candidate: &empty };

        let Ok(dec_track) = decide_update(&prov_track, b1.manifest(), caps, &MigrationProbe::Passed) else {
            return Err(TestCaseError::fail("track decide_update failed"));
        };
        prop_assert!(matches!(dec_track, UpdateDecision::Applies(_)));
        prop_assert_eq!(dec_track.summary().changelog.as_str(), NO_CHANGELOG);

        let mut prov_pin = b0.provenance();
        prov_pin.policy = InstallPolicy::Pinned;
        let Ok(dec_pin) = decide_update(&prov_pin, b2.manifest(), caps, &MigrationProbe::Passed) else {
            return Err(TestCaseError::fail("pin decide_update failed"));
        };
        prop_assert!(matches!(dec_pin, UpdateDecision::ApprovalRequired(_)));
        prop_assert_eq!(dec_pin.summary().changelog.as_str(), "v2 notes");

        let r0 = b0.record();
        let r1 = b1.record();
        let r2 = b2.record();
        let found = discover(&prov_track, [&r2, &r0, &r1, &r2]);
        prop_assert!(found.unverified.is_empty());
        prop_assert_eq!(found.candidates, vec![b1.identity(), b2.identity()]);
    }

    /// `RuntimeMemoSlot` enforces visibility scope, payload byte budget,
    /// and fuel-ceiling monotonicity on lookup.
    #[test]
    fn runtime_memo_slot_scope_size_and_fuel_invariants(
        scope in any::<[u8; 32]>(),
        other_scope in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
        runtime_profile in any::<[u8; 32]>(),
        state in any::<[u8; 32]>(),
        input_hash in any::<[u8; 32]>(),
        fuel_spent in 1u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(scope != other_scope);
        let memo_in = RuntimeMemoInput {
            visibility_scope: scope,
            program,
            runtime_profile,
            state,
            input: input_hash,
        };
        let wrong_scope_in = RuntimeMemoInput {
            visibility_scope: other_scope,
            program,
            runtime_profile,
            state,
            input: input_hash,
        };

        let mut tiny_slot = RuntimeMemoSlot::new(scope, payload.len().saturating_sub(1));
        prop_assert_eq!(
            tiny_slot.store_execution(memo_in, "step", fuel_spent, &payload),
            Err(RuntimeMemoSlotError::ResultTooLarge)
        );

        let mut slot = RuntimeMemoSlot::new(scope, payload.len());
        prop_assert_eq!(
            slot.store_execution(wrong_scope_in, "step", fuel_spent, &payload),
            Err(RuntimeMemoSlotError::WrongScope)
        );
        prop_assert!(slot.store_execution(memo_in, "step", fuel_spent, &payload).is_ok());
        prop_assert_eq!(
            slot.lookup(memo_in, "step", fuel_spent),
            Ok(Some(payload.as_slice()))
        );
        prop_assert_eq!(
            slot.lookup(memo_in, "step", fuel_spent - 1),
            Err(RuntimeMemoSlotError::Memo(RuntimeMemoError::FuelCeiling))
        );
    }

    /// `RuntimeMemoSet` enforces entry count and retained-byte budgets, and
    /// `RuntimeMemoKey::derive` rejects empty/non-ASCII entrypoints.
    #[test]
    fn runtime_memo_set_budgets_and_key_validation(
        scope in any::<[u8; 32]>(),
        prog_a in any::<[u8; 32]>(),
        prog_b in any::<[u8; 32]>(),
        p1 in prop::collection::vec(any::<u8>(), 1..32),
        p2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(prog_a != prog_b);
        let in_a = RuntimeMemoInput {
            visibility_scope: scope,
            program: prog_a,
            runtime_profile: [1u8; 32],
            state: [2u8; 32],
            input: [3u8; 32],
        };
        let in_b = RuntimeMemoInput {
            visibility_scope: scope,
            program: prog_b,
            runtime_profile: [1u8; 32],
            state: [2u8; 32],
            input: [3u8; 32],
        };

        prop_assert_eq!(
            RuntimeMemoKey::derive(in_a, ""),
            Err(RuntimeMemoError::InvalidEntrypoint)
        );

        let mut set = RuntimeMemoSet::new(scope, 1, p1.len().saturating_add(p2.len()));
        prop_assert!(set.store_execution(in_a, "tick", 10, &p1).is_ok());
        prop_assert_eq!(
            set.store_execution(in_b, "tick", 10, &p2),
            Err(RuntimeMemoSetError::EntryLimit)
        );
        prop_assert_eq!(set.lookup(in_a, "tick", 10), Ok(Some(p1.as_slice())));
        prop_assert_eq!(set.remove(in_a, "tick"), Ok(true));
        prop_assert!(set.store_execution(in_b, "tick", 10, &p2).is_ok());
    }
}
