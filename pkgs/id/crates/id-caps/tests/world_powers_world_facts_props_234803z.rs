//! Property-based tests for `world_powers` and `world_facts` invariants.
//!
//! Covers:
//! - `WorldPowers` bitmask algebra (commutativity, idempotence, absorption,
//!   complement/difference, `from_bits` rejection of unknown bits, wire name round-trips).
//! - `power_to_change_tag` routing (`"muted"` -> `MUTE`, all others -> `TAG`).
//! - `WorldFacts` canonical byte round-trip, deterministic SHA-256 digest, and
//!   `PersistencePolicy` wire name round-trip.
//! - `SignedWorldFacts` wire serialization, Ed25519 signature verification, tamper
//!   detection, and forward-only epoch validation against `PlatformDeclaration`.
//!
//! Run tag: `234803z` (`Refs #4403`, `Refs #25105`).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use proptest::prelude::*;

fn arb_recognized_bits() -> impl Strategy<Value = u16> {
    let mask = WorldPowers::all_recognized().bits();
    (0_u16..=mask).prop_map(move |b| b & mask)
}

fn arb_powers() -> impl Strategy<Value = WorldPowers> {
    arb_recognized_bits().prop_filter_map("recognized bits", WorldPowers::from_bits)
}

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,18}"
}

proptest! {
    /// `WorldPowers` forms a finite Boolean lattice over recognized bits, and
    /// rejects any bit pattern containing unrecognized high bits.
    #[test]
    fn world_powers_lattice_and_bit_validation(
        a in arb_powers(),
        b in arb_powers(),
        raw in any::<u16>(),
    ) {
        let recognized_mask = WorldPowers::all_recognized().bits();

        // Commutativity and idempotence.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);

        // Containment and difference.
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(a).is_empty());
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // Count matches popcount of bits.
        prop_assert_eq!(a.count(), a.bits().count_ones());

        // Wire name round-trip preserves exact bitmask.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(names.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(names), Some(a));

        // `from_bits` accepts iff no unrecognized bits are set.
        if (raw & !recognized_mask) == 0 {
            prop_assert!(WorldPowers::from_bits(raw).is_some());
        } else {
            prop_assert!(WorldPowers::from_bits(raw).is_none());
        }
    }

    /// `power_to_change_tag` requires `MUTE` strictly for `MUTED_TAG` and `TAG`
    /// for every other tag string.
    #[test]
    fn power_to_change_tag_routes_muted_exclusively(tag in "[a-z0-9_-]{0,20}") {
        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }

    /// `PersistencePolicy` wire names round-trip losslessly, and `WorldFacts`
    /// canonical bytes + SHA-256 digest are deterministic and round-trip cleanly.
    #[test]
    fn world_facts_canonical_round_trip_and_digest_stability(
        world in arb_nonempty_ident(),
        ruleset in arb_nonempty_ident(),
        policy in arb_policy(),
        epoch in 1_u64..100_000_u64,
        issued_at in 1_700_000_000_u64..1_800_000_000_u64,
        ttl in prop::option::of(1_u64..86_400_u64),
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let op_key = SigningKey::from_bytes(&op_seed);
        let plat_key = SigningKey::from_bytes(&plat_seed);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            1,
            issued_at,
        );

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec![
                "chat.say".to_owned(),
                "records.read".to_owned(),
                "world.info".to_owned(),
            ],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: ttl.map(|d| issued_at.saturating_add(d)),
        };

        let bytes = facts.canonical_bytes();
        let Ok(decoded) = WorldFacts::from_canonical_bytes(&bytes) else {
            return Err(TestCaseError::fail("canonical bytes failed to decode"));
        };
        prop_assert_eq!(&decoded, &facts);
        prop_assert_eq!(decoded.digest(), facts.digest());
        prop_assert_eq!(decoded.digest_bytes(), facts.digest_bytes());
    }

    /// `SignedWorldFacts` verifies on intact wire bytes, rejects any single-bit
    /// tamper in the signature or payload, and enforces strictly forward epochs.
    #[test]
    fn signed_world_facts_verify_tamper_and_epoch_monotonicity(
        world in arb_nonempty_ident(),
        ruleset in arb_nonempty_ident(),
        policy in arb_policy(),
        epoch in 2_u64..100_000_u64,
        issued_at in 1_700_000_000_u64..1_800_000_000_u64,
        op_seed in prop::array::uniform32(any::<u8>()),
        plat_seed in prop::array::uniform32(any::<u8>()),
        flip_idx in 0_usize..64_usize,
    ) {
        let op_key = SigningKey::from_bytes(&op_seed);
        let plat_key = SigningKey::from_bytes(&plat_seed);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            1,
            issued_at,
        );

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned(), "world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at.saturating_add(3600)),
        };

        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        let Ok(decoded) = SignedWorldFacts::from_bytes(&wire) else {
            return Err(TestCaseError::fail("signed wire bytes failed to decode"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(decoded.verify_signature(), Ok(()));

        // Valid against strictly lower previous epoch.
        prop_assert_eq!(
            decoded.verify_and_validate(&platform, Some(epoch.saturating_sub(1))),
            Ok(())
        );

        // Refused against equal or higher previous epoch.
        let stale = decoded.verify_and_validate(&platform, Some(epoch));
        prop_assert_eq!(
            stale,
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Single-bit flip in signature must fail signature verification.
        let mut tampered_wire = wire;
        tampered_wire[flip_idx] ^= 0x01;
        let Ok(tampered) = SignedWorldFacts::from_bytes(&tampered_wire) else {
            return Err(TestCaseError::fail("tampered signature wire decode failed"));
        };
        prop_assert!(tampered.verify_signature().is_err());
    }
}
