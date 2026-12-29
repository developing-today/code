#![allow(missing_docs)]

use id_core::holder_bloom::{
    HEADER_BYTES, HolderBloom, MAX_HASHES, MAX_HINT_BYTES, prioritize, sizing,
};

fn synth_hash(seed: u32) -> [u8; 32] {
    let mut out = [0u8; 32];
    let bytes = seed.to_be_bytes();
    for (idx, slot) in out.iter_mut().enumerate() {
        let mixed = bytes[idx % 4].wrapping_add((idx as u8).wrapping_mul(31));
        *slot = mixed ^ (seed.wrapping_mul(17) as u8);
    }
    out
}

#[test]
fn sizing_bounds_respect_max_hint_bytes_and_max_hashes() {
    let (small_bits, small_hashes) = sizing(0, 1);
    assert!(small_bits >= 8);
    assert!((1..=MAX_HASHES).contains(&small_hashes));

    let (huge_bits, huge_hashes) = sizing(10_000_000, 1_000_000);
    let max_bits = ((MAX_HINT_BYTES - HEADER_BYTES) * 8) as u32;
    assert_eq!(huge_bits, max_bits);
    assert!((1..=MAX_HASHES).contains(&huge_hashes));
}

#[test]
fn build_encode_decode_has_zero_false_negatives_and_world_isolation() {
    let held: Vec<[u8; 32]> = (0..256).map(synth_hash).collect();
    let bloom = HolderBloom::build("public:world-a", held.iter(), 200);
    let wire = bloom.encode();
    assert!(wire.len() >= HEADER_BYTES);
    assert!(wire.len() <= MAX_HINT_BYTES);

    let decoded = HolderBloom::decode("public:world-a", &wire);
    assert_eq!(decoded.as_ref(), Some(&bloom));
    if let Some(ref filter) = decoded {
        for item in &held {
            assert!(filter.may_hold(item));
        }
    }

    // Re-interpreting the same wire bytes under a different world isolates bit positions.
    let other_world = HolderBloom::decode("public:world-b", &wire);
    assert!(other_world.is_some());
    if let Some(ref other) = other_world {
        let collisions = held.iter().filter(|item| other.may_hold(item)).count();
        assert!(collisions < held.len() / 4);
    }
}

#[test]
fn decode_ignores_malformed_oversized_and_dirty_padding_hints() {
    let held = [synth_hash(1), synth_hash(2), synth_hash(3)];
    let bloom = HolderBloom::build("public:check", held.iter(), 100);
    let wire = bloom.encode();

    assert!(HolderBloom::decode("public:check", &[]).is_none());
    assert!(HolderBloom::decode("public:check", &[1, 1, 0, 0, 0]).is_none());

    let mut bad_version = wire.clone();
    bad_version[0] = 99;
    assert!(HolderBloom::decode("public:check", &bad_version).is_none());

    let mut zero_hashes = wire.clone();
    zero_hashes[1] = 0;
    assert!(HolderBloom::decode("public:check", &zero_hashes).is_none());

    let mut too_many_hashes = wire.clone();
    too_many_hashes[1] = MAX_HASHES + 1;
    assert!(HolderBloom::decode("public:check", &too_many_hashes).is_none());

    let zero_bit_len = [1u8, 1, 0, 0, 0, 0];
    assert!(HolderBloom::decode("public:check", &zero_bit_len).is_none());

    // Non-zero spare padding bit in final byte must be rejected (bit_len = 5 => 3 spare high bits).
    let dirty_padding = [1u8, 1, 0, 0, 0, 5, 0b1000_0000];
    assert!(HolderBloom::decode("public:check", &dirty_padding).is_none());

    let oversized = vec![1u8; MAX_HINT_BYTES + 1];
    assert!(HolderBloom::decode("public:check", &oversized).is_none());
}

#[test]
fn prioritize_promotes_likely_holders_while_preserving_all_entries_and_order() {
    let held: Vec<[u8; 32]> = (10..20).map(synth_hash).collect();
    let bloom = HolderBloom::build("public:prio", held.iter(), 1_000);

    let wanted_owned: Vec<[u8; 32]> = vec![
        synth_hash(1),
        synth_hash(12),
        synth_hash(2),
        synth_hash(15),
        synth_hash(3),
    ];
    let wanted: Vec<&[u8; 32]> = wanted_owned.iter().collect();

    assert_eq!(prioritize(&wanted, None), wanted);

    let ordered = prioritize(&wanted, Some(&bloom));
    assert_eq!(ordered.len(), wanted.len());
    // Held items (12, 15) must appear before non-held items while keeping relative order.
    let pos_12 = ordered.iter().position(|h| **h == wanted_owned[1]);
    let pos_15 = ordered.iter().position(|h| **h == wanted_owned[3]);
    assert!(pos_12.is_some());
    assert!(pos_15.is_some());
    assert!(pos_12 < pos_15);
    assert!(ordered[..2].contains(&&wanted_owned[1]));
    assert!(ordered[..2].contains(&&wanted_owned[3]));
}
