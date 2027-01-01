//! Integration tests for `id_sync::namespace_refresh` (#22006).

use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, OfflineAnswer, REFRESH_CENTRE_PER_MILLE, Singleflight, Staleness,
    Verified, offline_answer, refresh_at,
};

#[test]
fn refresh_at_is_deterministic_bounded_and_before_expiry() {
    assert_eq!(REFRESH_CENTRE_PER_MILLE, 750);
    assert_eq!(JITTER_PER_MILLE, 200);

    let granted_at = 10_000u64;
    let ttl_ms = 60_000u64;
    let min_expected = granted_at + 36_000; // 75% * (1 - 20%) = 60%
    let max_expected = granted_at + 54_000; // 75% * (1 + 20%) = 90%

    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0u8..16 {
        let requester = [seed; 32];
        let name = format!("hub-{seed}.id");
        let first = refresh_at(granted_at, ttl_ms, &requester, name.as_bytes());
        let second = refresh_at(granted_at, ttl_ms, &requester, name.as_bytes());
        assert_eq!(first, second);
        assert!(first >= min_expected);
        assert!(first <= max_expected);
        assert!(first < granted_at + ttl_ms);
        distinct.insert(first);
    }
    assert!(distinct.len() > 1);

    // Near u64::MAX, saturating arithmetic never panics or wraps below granted_at.
    let near_max = refresh_at(u64::MAX - 10, 1_000, &[1u8; 32], b"edge.id");
    assert!(near_max >= u64::MAX - 10);
}

#[test]
fn singleflight_coalesces_waiters_and_lands_in_arrival_order() {
    let mut sf: Singleflight<String> = Singleflight::new();
    assert!(sf.is_empty());
    assert_eq!(sf.len(), 0);

    let key = "ns:alpha".to_owned();
    assert!(!sf.in_flight(&key));
    assert_eq!(sf.join(&key), Flight::Lead);
    assert!(sf.in_flight(&key));
    assert_eq!(sf.len(), 1);
    assert!(!sf.is_empty());

    let w1 = sf.join(&key);
    let w2 = sf.join(&key);
    let (id1, id2) = match (w1, w2) {
        (Flight::Wait(a), Flight::Wait(b)) => (a, b),
        _ => {
            assert!(false, "subsequent joins must wait");
            return;
        }
    };
    assert_ne!(id1, id2);

    // Landing returns waiters in exact arrival order and clears the flight.
    assert_eq!(sf.land(&key), vec![id1, id2]);
    assert!(!sf.in_flight(&key));
    assert!(sf.is_empty());

    // Landing an absent key is a safe no-op; next join leads again.
    assert!(sf.land(&key).is_empty());
    assert_eq!(sf.join(&key), Flight::Lead);
}

#[test]
fn offline_answer_labels_within_lease_and_stale() {
    let empty: Option<&Verified<&str>> = None;
    assert_eq!(offline_answer(empty, 5_000), None);

    let verified = Verified {
        value: "binding-v1",
        verified_at: 1_000,
        ttl_ms: 500,
    };

    assert_eq!(
        offline_answer(Some(&verified), 1_000),
        Some(OfflineAnswer {
            value: "binding-v1",
            staleness: Staleness::WithinLease { age_ms: 0 },
        })
    );
    assert_eq!(
        offline_answer(Some(&verified), 1_499),
        Some(OfflineAnswer {
            value: "binding-v1",
            staleness: Staleness::WithinLease { age_ms: 499 },
        })
    );
    assert_eq!(
        offline_answer(Some(&verified), 1_501),
        Some(OfflineAnswer {
            value: "binding-v1",
            staleness: Staleness::Stale { age_ms: 501 },
        })
    );
}
