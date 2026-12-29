//! Integration contract tests for `id-core` Hybrid Logical Clocks (`hlc`) and
//! versioned ID shape/hash-profile registry (`id_shape`) (`Refs #3447`,
//! `Refs #22897`, `Refs #10180`, `Refs #9113`).

use id_core::hlc::{Hlc, HlcClock, Quarantine};
use id_core::id_shape::{
    DIGEST_BYTES, HashProfile, ID_SHAPE_VERSION, MAX_ARRAY_SLOTS, MAX_DERIVED_PAYLOAD_BYTES,
    MAX_ENCODED_BYTES, MAX_SLOT_BYTES, ParsePolicy,
};

#[test]
fn hlc_bytes_monotonicity_and_drift_quarantine_hold() {
    let sample = Hlc {
        physical_ms: 1_700_000_000_000,
        logical: 7,
    };
    let encoded = sample.to_bytes();
    assert_eq!(Hlc::from_bytes(encoded), sample);

    let mut clock = HlcClock::new(5_000);
    assert_eq!(clock.max_offset_ms(), 5_000);

    let t1 = match clock.now(1_000) {
        Ok(ts) => ts,
        Err(_) => {
            assert!(false, "expected first local HLC tick to succeed");
            return;
        }
    };
    let t2 = match clock.now(1_000) {
        Ok(ts) => ts,
        Err(_) => {
            assert!(false, "expected second local HLC tick to succeed");
            return;
        }
    };
    assert!(t2 > t1);
    assert_eq!(clock.last(), t2);

    let near_remote = Hlc {
        physical_ms: 2_500,
        logical: 0,
    };
    assert!(clock.check(near_remote, 1_000).is_ok());
    let observed = match clock.observe(near_remote, 1_000) {
        Ok(ts) => ts,
        Err(_) => {
            assert!(false, "expected within-bound remote HLC to be observed");
            return;
        }
    };
    assert!(observed > near_remote);

    let far_remote = Hlc {
        physical_ms: 10_000,
        logical: 0,
    };
    match clock.check(far_remote, 1_000) {
        Err(drift) => {
            assert_eq!(drift.remote, far_remote);
            assert_eq!(drift.local_ms, 1_000);
            assert_eq!(drift.ahead_ms, 9_000);
            assert_eq!(drift.max_offset_ms, 5_000);
        }
        Ok(()) => {
            assert!(false, "expected far-future remote HLC to trigger drift");
            return;
        }
    }

    let mut quarantine = Quarantine::new(4);
    assert!(quarantine.is_empty());
    let _ = quarantine.hold(far_remote, "env-1");
    assert_eq!(quarantine.len(), 1);
    let released = quarantine.release(&mut clock, 10_000);
    assert_eq!(released.len(), 1);
    assert_eq!(released[0].1, "env-1");
    assert!(quarantine.is_empty());
}

#[test]
fn id_shape_bounds_hash_profiles_and_parse_policy_are_pinned() {
    assert_eq!(ID_SHAPE_VERSION, 1);
    assert_eq!(DIGEST_BYTES, 32);
    assert_eq!(MAX_ARRAY_SLOTS, 1024);
    assert_eq!(MAX_SLOT_BYTES, 65_536);
    assert_eq!(MAX_DERIVED_PAYLOAD_BYTES, 65_536);
    assert_eq!(MAX_ENCODED_BYTES, 1 << 20);

    for profile in HashProfile::ALL {
        assert_eq!(HashProfile::from_token(profile.token()), Some(profile));
        assert!(ParsePolicy::ALL.admits(profile));
    }
    assert_eq!(HashProfile::from_token("unknown-hash-profile"), None);

    let only_blake3 = ParsePolicy::only(HashProfile::RawBlake3_256);
    assert!(only_blake3.admits(HashProfile::RawBlake3_256));
    assert!(!only_blake3.admits(HashProfile::AtlasChunkSha256Utf8));

    let digest = match HashProfile::RawBlake3_256.digest(b"id-core-contract") {
        Ok(bytes) => bytes,
        Err(_) => {
            assert!(false, "expected blake3 digest to succeed");
            return;
        }
    };
    assert_eq!(digest.len(), DIGEST_BYTES);
}
