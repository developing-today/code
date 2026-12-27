//! Hybrid Logical Clock (HLC) monotonicity, 12-byte wire round-trip, drift
//! checking, and quarantine admission tests for `id-core` (Refs #3447).

use std::error::Error;

use id_core::hlc::{Hlc, HlcClock, Quarantine};

#[test]
fn hlc_clock_stays_monotonic_and_roundtrips_12_byte_wire_encoding() -> Result<(), Box<dyn Error>> {
    let mut clock = HlcClock::new(5_000);
    assert_eq!(clock.max_offset_ms(), 5_000);

    let t1 = clock.now(10_000)?;
    let t2 = clock.now(10_000)?;
    let t3 = clock.now(9_500)?;
    assert!(t1 < t2 && t2 < t3);
    assert_eq!(clock.last(), t3);

    for ts in [t1, t2, t3] {
        let encoded = ts.to_bytes();
        assert_eq!(Hlc::from_bytes(encoded), ts);
    }

    // Remote timestamp within max_offset_ms advances the clock cleanly.
    let ahead_ok = Hlc {
        physical_ms: 14_000,
        logical: 2,
    };
    assert!(clock.check(ahead_ok, 10_000).is_ok());
    let observed = clock.observe(ahead_ok, 10_000)?;
    assert!(observed > ahead_ok);

    // Remote timestamp beyond max_offset_ms is rejected by check and observe.
    let too_far = Hlc {
        physical_ms: 20_000,
        logical: 0,
    };
    assert!(clock.check(too_far, 10_000).is_err());
    assert!(clock.observe(too_far, 10_000).is_err());

    // Quarantine holds ahead-of-drift envelopes and releases them once local time catches up.
    let mut quarantine: Quarantine<&'static str> = Quarantine::new(4);
    assert!(quarantine.is_empty());
    let _held = quarantine.hold(too_far, "future-op");
    assert_eq!(quarantine.len(), 1);
    assert!(quarantine.release(&mut clock, 10_000).is_empty());
    let released = quarantine.release(&mut clock, 16_000);
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].1, "future-op");
    assert!(quarantine.is_empty());
    Ok(())
}
