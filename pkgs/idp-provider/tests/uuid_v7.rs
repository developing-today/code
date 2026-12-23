//! RFC 9562 UUIDv7 conformance tests (code#25383).
//!
//! Named oracles: RFC 9562 §5.7 (field layout), §6.2 Method 1
//! (monotonic `rand_a` counter), §4.1/§4.2 (variant, Nil/Max),
//! and the Appendix A UUIDv7 worked example.

use idp_provider::uuid_v7::{MAX_RAND_A, MAX_RAND_B, MAX_TIMESTAMP_MS, Uuid, UuidV7Generator};

/// The RFC 9562 Appendix A UUIDv7 example: unix_ts_ms
/// 0x017F22E279B0, rand_a 0xCC3, rand_b whose high bits begin
/// 0x18C4... renders as the string below.
#[test]
fn appendix_a_example_layout() {
    let uuid = Uuid::v7_from_parts(0x017f_22e2_79b0, 0xcc3, 0x18c4_dc0c_0c07_398f)
        .expect("fields in range");
    assert_eq!(uuid.to_string(), "017f22e2-79b0-7cc3-98c4-dc0c0c07398f");
    assert_eq!(uuid.timestamp_ms(), Some(0x017f_22e2_79b0));
    assert_eq!(uuid.rand_a(), Some(0xcc3));
    assert_eq!(uuid.version(), Some(7));
    assert!(uuid.is_rfc_variant());
    assert!(uuid.is_v7());
}

#[test]
fn parse_round_trips_canonical_form() {
    let text = "017f22e2-79b0-7cc3-98c4-dc0c0c07398f";
    let uuid = Uuid::parse(text).expect("canonical form parses");
    assert_eq!(uuid.to_string(), text);
    assert_eq!(
        Uuid::parse("017F22E2-79B0-7CC3-98C4-DC0C0C07398F"),
        Some(uuid),
        "upper-case hex is accepted"
    );
    assert_eq!(Uuid::parse("017f22e279b07cc398c4dc0c0c07398f"), None);
    assert_eq!(Uuid::parse("017f22e2-79b0-7cc3-98c4-dc0c0c07398"), None);
    assert_eq!(Uuid::parse("017f22e2-79b0-7cc3-98c4-dc0c0c07398g"), None);
}

#[test]
fn field_widths_are_enforced_not_truncated() {
    assert_eq!(Uuid::v7_from_parts(MAX_TIMESTAMP_MS + 1, 0, 0), None);
    assert_eq!(Uuid::v7_from_parts(0, MAX_RAND_A + 1, 0), None);
    assert_eq!(Uuid::v7_from_parts(0, 0, MAX_RAND_B + 1), None);
    assert!(Uuid::v7_from_parts(MAX_TIMESTAMP_MS, MAX_RAND_A, MAX_RAND_B).is_some());
}

#[test]
fn version_and_variant_bits_on_generated_uuids() {
    // Deterministic splitmix-style sequence: no external crates,
    // and the bit checks below hold for every output regardless.
    let mut state: u64 = 0x853c_49e6_748f_ea9b;
    let mut next_rand = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let mut generator = UuidV7Generator::new();
    for i in 0..1_000u64 {
        let uuid = generator.generate(1_700_000_000_000 + i / 10, next_rand());
        assert_eq!(uuid.0[6] >> 4, 0x7, "ver must be 0111");
        assert_eq!(uuid.0[8] >> 6, 0b10, "var must be 10");
        assert!(uuid.is_v7());
    }
}

/// Track C181: a burst inside one millisecond tick must stay
/// strictly increasing in generation (= lexicographic) order.
#[test]
fn burst_within_one_millisecond_is_strictly_monotonic() {
    let mut generator = UuidV7Generator::new();
    let mut prev = generator.generate(42_000, 0x1111);
    assert_eq!(prev.timestamp_ms(), Some(42_000));
    assert_eq!(prev.rand_a(), Some(0));
    for expected_counter in 1..500u16 {
        let uuid = generator.generate(42_000, 0x2222);
        assert!(uuid > prev, "burst UUIDs must increase monotonically");
        assert_eq!(uuid.timestamp_ms(), Some(42_000));
        assert_eq!(uuid.rand_a(), Some(expected_counter));
        prev = uuid;
    }
}

/// Track C182: counter exhaustion bumps the timestamp by one
/// millisecond rather than wrapping or repeating.
#[test]
fn counter_rollover_bumps_timestamp() {
    let mut generator = UuidV7Generator::new();
    let mut prev = generator.generate(7_777, 0);
    for _ in 0..=MAX_RAND_A {
        let uuid = generator.generate(7_777, 0);
        assert!(uuid > prev);
        prev = uuid;
    }
    // 1 + 4096 generations at one tick: the last must have
    // rolled into the next millisecond with counter 0.
    assert_eq!(prev.timestamp_ms(), Some(7_778));
    assert_eq!(prev.rand_a(), Some(0));
}

/// Track C182: a regressed clock never moves the sequence
/// backwards — the last timestamp is kept and the counter runs.
#[test]
fn clock_regression_is_clamped_to_last_timestamp() {
    let mut generator = UuidV7Generator::new();
    let first = generator.generate(100_000, 5);
    let regressed = generator.generate(99_999, 5);
    assert!(regressed > first);
    assert_eq!(regressed.timestamp_ms(), Some(100_000));
    assert_eq!(generator.last_timestamp_ms(), Some(100_000));
    let forward = generator.generate(100_001, 5);
    assert!(forward > regressed);
    assert_eq!(forward.rand_a(), Some(0), "new tick restarts the counter");
}

/// Track C183: Nil and Max bound every UUIDv7.
#[test]
fn nil_and_max_bound_all_v7() {
    let mut generator = UuidV7Generator::new();
    for ts in [0u64, 1, 1_700_000_000_000, MAX_TIMESTAMP_MS - 1] {
        let uuid = generator.generate(ts, MAX_RAND_B);
        assert!(Uuid::NIL < uuid, "Nil is below every v7");
        assert!(uuid < Uuid::MAX, "every v7 is below Max");
    }
    assert!(Uuid::NIL < Uuid::MAX);
    assert_eq!(Uuid::NIL.version(), None);
    assert!(!Uuid::MAX.is_v7(), "Max has version nibble 1111, not 0111");
}

/// Ordering across milliseconds follows the timestamp first:
/// a later tick with counter 0 beats any earlier-tick UUID.
#[test]
fn later_millisecond_sorts_after_whole_burst() {
    let mut generator = UuidV7Generator::new();
    let mut last_burst = generator.generate(55_000, MAX_RAND_B);
    for _ in 0..100 {
        last_burst = generator.generate(55_000, MAX_RAND_B);
    }
    let next_tick = generator.generate(55_001, 0);
    assert!(next_tick > last_burst);
}
