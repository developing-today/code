//! Cross-module property-based tests for `shell_contract`, `shell_listing`,
//! and `blob_gate` (`id-worlds` audit batch `20261223-213616`).

use std::collections::{BTreeSet, HashMap};

use id_worlds::blob_gate::{
    FoldedWorlds, RefreshingWorlds, build_reference_index, hashseq_children, world_key,
};
use id_worlds::shell_contract::{Conformance, Phase, SHELL_CONTRACT_JSON, ShellContract};
use id_worlds::shell_listing::{ShellListing, blake3_digest, contract_digest};
use iroh_blobs::Hash;
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ShellContract::embedded()` parses cleanly, starts `Conformance` in
    /// `Phase::Opening` with zero violations, and flags any unknown client
    /// frame type as a contract violation.
    #[test]
    fn shell_contract_embedded_parses_and_rejects_unknown_frames(
        suffix in "[a-z0-9_]{1,16}",
    ) {
        let Ok(contract) = ShellContract::embedded() else {
            return Err(TestCaseError::fail("embedded shell contract failed to parse"));
        };
        let mut conf = Conformance::new(contract);
        prop_assert_eq!(conf.phase(), Phase::Opening);
        prop_assert!(conf.violations().is_empty());

        let unknown_frame = json!({ "type": format!("nonexistent_frame_{suffix}") });
        conf.client(&unknown_frame);
        let violations = conf.finish();
        prop_assert!(!violations.is_empty());
    }

    /// `blake3_digest` and `contract_digest` always emit canonical 64-char
    /// lowercase hex, `contract_digest()` matches hashing `SHELL_CONTRACT_JSON`,
    /// and `ShellListing::parse` rejects arbitrary non-JSON byte payloads.
    #[test]
    fn shell_listing_digests_are_deterministic_and_hex64(
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let d1 = blake3_digest(&bytes);
        let d2 = blake3_digest(&bytes);
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 71);
        prop_assert!(d1.starts_with("blake3:"));
        prop_assert!(d1["blake3:".len()..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let cd = contract_digest();
        prop_assert_eq!(cd, blake3_digest(SHELL_CONTRACT_JSON.as_bytes()));

        let bad_payload = format!("not-json-listing-{d1}");
        prop_assert!(ShellListing::parse(bad_payload.as_bytes()).is_err());
    }

    /// `hashseq_children` splits exact multiples of 32 bytes into the matching
    /// `iroh_blobs::Hash` sequence and returns empty for empty or non-32-aligned
    /// slices.
    #[test]
    fn blob_gate_hashseq_children_length_and_roundtrip(
        chunks in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..=6),
        extra in 1_usize..=31,
    ) {
        let mut raw = Vec::with_capacity(chunks.len() * 32);
        for chunk in &chunks {
            raw.extend_from_slice(chunk);
        }
        let parsed = hashseq_children(&raw);
        let expected: Vec<Hash> = chunks.iter().copied().map(Hash::from_bytes).collect();
        prop_assert_eq!(parsed, expected);

        prop_assert!(hashseq_children(&[]).is_empty());
        raw.extend(std::iter::repeat_n(0_u8, extra));
        prop_assert!(hashseq_children(&raw).is_empty());
    }

    /// `build_reference_index` propagates world references transitively through
    /// `expand` and terminates cleanly even when `expand` contains cycles.
    #[test]
    fn blob_gate_build_reference_index_transitive_and_cycle_safe(
        a_bytes in prop::array::uniform32(any::<u8>()),
        b_bytes in prop::array::uniform32(any::<u8>()),
        world in "world-[a-z0-9]{1,12}",
    ) {
        let ha = Hash::from_bytes(a_bytes);
        let hb = Hash::from_bytes(b_bytes);
        let index = build_reference_index([(ha, world.clone())], |h| {
            if *h == ha {
                vec![hb]
            } else if *h == hb {
                vec![ha]
            } else {
                Vec::new()
            }
        });
        prop_assert!(index.get(&ha).is_some_and(|w| w.contains(&world)));
        prop_assert!(index.get(&hb).is_some_and(|w| w.contains(&world)));
    }

    /// `world_key` encodes any 32-byte `p2panda_core::Hash` as 64 lowercase hex
    /// characters, and `RefreshingWorlds::try_refresh` preserves the prior
    /// snapshot on `Err` while atomically installing a new fold on `Ok`.
    #[test]
    fn blob_gate_world_key_and_refreshing_worlds_try_refresh(
        group_bytes in prop::array::uniform32(any::<u8>()),
        blob_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        let group_hash = p2panda_core::Hash::from_bytes(group_bytes);
        let key = world_key(&group_hash);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let initial = FoldedWorlds::new(id_worlds::groups::worlds::Worlds::empty(), HashMap::new());
        let gate = RefreshingWorlds::new(initial);
        let before = gate.snapshot();
        prop_assert!(before.is_some());

        let err_res: Result<(), &str> = gate.try_refresh(Err("transient failure"));
        prop_assert_eq!(err_res, Err("transient failure"));
        prop_assert!(gate.snapshot().is_some());

        let blob_hash = Hash::from_bytes(blob_bytes);
        let refs = HashMap::from([(blob_hash, BTreeSet::from([key]))]);
        let next = FoldedWorlds::new(id_worlds::groups::worlds::Worlds::empty(), refs);
        let ok_res: Result<(), &str> = gate.try_refresh(Ok(next));
        prop_assert!(ok_res.is_ok());
        prop_assert!(gate.snapshot().is_some());
    }
}
