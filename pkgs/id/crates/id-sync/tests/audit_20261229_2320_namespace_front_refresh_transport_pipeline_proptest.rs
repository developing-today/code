//! Property-based integration tests for the `namespace_front` +
//! `namespace_refresh` + `transport_negotiation` resolution, singleflight,
//! signed-snapshot admission, and peer-memory fallback pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::namespace_front::{Answer, Fetched, Lookup, ResolverFront, is_current, name_key};
use id_sync::namespace_refresh::{
    Flight, JITTER_PER_MILLE, NamespaceSnapshot, REFRESH_CENTRE_PER_MILLE, Singleflight,
    SnapshotError, SnapshotHolder, Staleness, Verified, offline_answer, refresh_at,
};
use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn namespace_refresh_jitter_singleflight_offline_and_snapshot_invariants(
        seed_reg in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 1..32),
        granted_at in 1_000u64..100_000,
        ttl_ms in 10_000u64..1_000_000,
        gen1 in 1u64..100,
        gen_delta in 1u64..50,
    ) {
        prop_assume!(seed_reg != seed_other);

        // 1. refresh_at stays within production's jitter window. The
        // spread is CENTRE-relative on current production
        // (namespace_refresh.rs:56-57: spread = centre * JITTER_PER_MILLE
        // / 1000 = ttl * 750 * 200 / 1e6 = 15% of ttl), and the delay is
        // additionally clamped to ttl-1 (:73-74) — so the window is
        // [centre - spread, min(centre + spread, ttl - 1)], not the
        // ttl-relative +/-10% the pre-drift constants suggested.
        let due = refresh_at(granted_at, ttl_ms, &requester, &name);
        let centre = ttl_ms * REFRESH_CENTRE_PER_MILLE / 1000;
        let spread = centre * JITTER_PER_MILLE / 1000;
        let lo = granted_at + centre - spread;
        let hi = granted_at + (centre + spread).min(ttl_ms - 1);
        prop_assert!(due >= lo && due <= hi);
        prop_assert_eq!(due, refresh_at(granted_at, ttl_ms, &requester, &name));

        // 2. Singleflight coalesces concurrent callers onto one leader.
        let mut sf = Singleflight::<[u8; 32]>::new();
        let key = name_key(&name);
        prop_assert_eq!(sf.join(&key), Flight::Lead);
        let w1 = sf.join(&key);
        let w2 = sf.join(&key);
        prop_assert!(matches!(w1, Flight::Wait(_)), "expected the asserted variant");
        prop_assert!(matches!(w2, Flight::Wait(_)), "expected the asserted variant");
        prop_assert_ne!(w1, w2);
        prop_assert!(sf.in_flight(&key));
        let landed = sf.land(&key);
        prop_assert_eq!(landed.len(), 2);
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.is_empty());

        // 3. offline_answer badges WithinLease before expiry and Stale at/after expiry.
        let verified = Verified {
            value: 42u64,
            verified_at: granted_at,
            ttl_ms,
        };
        let within = offline_answer(Some(&verified), granted_at + ttl_ms - 1).unwrap();
        prop_assert!(matches!(within.staleness, Staleness::WithinLease { .. }), "expected the asserted variant");
        let stale = offline_answer(Some(&verified), granted_at + ttl_ms).unwrap();
        prop_assert!(matches!(stale.staleness, Staleness::Stale { .. }), "expected the asserted variant");
        prop_assert_eq!(offline_answer::<u64>(None, granted_at), None);

        // 4. Signed NamespaceSnapshot enforces digest, signature, registry, and monotonic generation.
        let reg_key = SigningKey::from_bytes(&seed_reg);
        let other_key = SigningKey::from_bytes(&seed_other);
        let mut holder = SnapshotHolder::new("reg-alpha".to_owned(), reg_key.verifying_key());

        let mut bindings = BTreeMap::new();
        bindings.insert("home".to_owned(), name.clone());
        let snap1 = NamespaceSnapshot {
            registry: "reg-alpha".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed1 = snap1.sign(&reg_key).unwrap();
        let mut bad_digest = signed1.digest;
        bad_digest[0] ^= 0xFF;
        prop_assert_eq!(
            holder.admit(&bad_digest, &signed1),
            Err(SnapshotError::DigestMismatch)
        );

        let wrong_sig = snap1.sign(&other_key).unwrap();
        prop_assert_eq!(
            holder.admit(&wrong_sig.digest, &wrong_sig),
            Err(SnapshotError::BadSignature)
        );

        let wrong_reg = NamespaceSnapshot {
            registry: "reg-beta".to_owned(),
            generation: gen1,
            bindings: bindings.clone(),
        };
        let signed_wrong_reg = wrong_reg.sign(&reg_key).unwrap();
        prop_assert_eq!(
            holder.admit(&signed_wrong_reg.digest, &signed_wrong_reg),
            Err(SnapshotError::WrongRegistry)
        );

        prop_assert!(holder.admit(&signed1.digest, &signed1).is_ok());
        prop_assert_eq!(holder.held().map(|s| s.generation), Some(gen1));
        // Re-admitting same or older generation fails with NotNewer.
        prop_assert_eq!(
            holder.admit(&signed1.digest, &signed1),
            Err(SnapshotError::NotNewer)
        );

        let snap2 = NamespaceSnapshot {
            registry: "reg-alpha".to_owned(),
            generation: gen1 + gen_delta,
            bindings,
        };
        let signed2 = snap2.sign(&reg_key).unwrap();
        prop_assert!(holder.admit(&signed2.digest, &signed2).is_ok());
        prop_assert_eq!(holder.held().map(|s| s.generation), Some(gen1 + gen_delta));
    }

    #[test]
    fn namespace_front_coalesces_waiters_caches_positive_and_negative_and_falls_back_offline(
        requester in any::<[u8; 32]>(),
        raw_name in prop::collection::vec(any::<u8>(), 1..24),
        missing_name in prop::collection::vec(any::<u8>(), 1..24),
        val in any::<u64>(),
        now in 1_000u64..100_000,
        ttl_ms in 10_000u64..100_000,
    ) {
        let key = name_key(&raw_name);
        let miss_key = name_key(&missing_name);
        prop_assume!(key != miss_key);

        let mut front = ResolverFront::<u64>::new(requester, 16);
        prop_assert_eq!(front.lookup(&key, now), Lookup::Fetch { serve: None });
        prop_assert_eq!(front.in_flight(), 1);

        // Second caller while in-flight becomes Wait.
        prop_assert!(matches!(front.lookup(&key, now), Lookup::Wait { serve: None, .. }), "expected the asserted variant");

        let comp = front.complete(&key, Fetched::Found { value: val, ttl_ms }, now);
        prop_assert_eq!(comp.waiters.len(), 1);
        prop_assert_eq!(&comp.answer, &Answer::Found(val));
        prop_assert!(is_current(&comp.answer));
        prop_assert_eq!(front.bindings(), 1);
        prop_assert!(front.refresh_due(&key).is_some());

        // Immediately after completion, lookup returns Fresh without fetching.
        prop_assert_eq!(front.lookup(&key, now + 1), Lookup::Fresh(val));

        // Past lease expiry, lookup fetches again and Unavailable yields Offline(Stale).
        let after_lease = now + ttl_ms + 1;
        prop_assert_eq!(front.lookup(&key, after_lease), Lookup::Fetch { serve: None });
        let offline = front.complete(&key, Fetched::Unavailable, after_lease);
        prop_assert!(matches!(
            offline.answer,
            Answer::Offline(ref ans) if ans.value == val && matches!(ans.staleness, Staleness::Stale { .. })
        ), "expected the asserted variant");
        prop_assert!(!is_current(&offline.answer));

        // Negative result is cached as Absent during its TTL.
        prop_assert_eq!(front.lookup(&miss_key, now), Lookup::Fetch { serve: None });
        let neg = front.complete(&miss_key, Fetched::NotFound { ttl_ms: 5_000 }, now);
        prop_assert_eq!(&neg.answer, &Answer::NotFound);
        prop_assert!(is_current(&neg.answer));
        prop_assert_eq!(front.lookup(&miss_key, now + 1_000), Lookup::Absent);
    }

    #[test]
    fn transport_negotiation_remembers_success_applies_backoff_and_respects_budget(
        now in 1_000u64..100_000,
    ) {
        let policy = FallbackPolicy {
            order: vec!["quic".to_owned(), "relay".to_owned(), "ws".to_owned()],
            probe_deadline_ms: 500,
            total_budget_ms: 2_000,
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 16_000,
        };
        let mut memory = PeerMemory::new();

        // First negotiation: quic fails, relay succeeds -> remembered in PeerMemory.
        let mut neg1 = Negotiation::start("peer-1", &policy, &memory, now);
        prop_assert_eq!(neg1.state(), &NegotiationState::Probing);
        let p1 = neg1.next_probe(now).unwrap();
        prop_assert_eq!(p1.transport.as_str(), "quic");
        neg1.report(&p1, ProbeResult::Failed, now + 100, &mut memory);
        prop_assert_eq!(neg1.state(), &NegotiationState::Probing);

        let p2 = neg1.next_probe(now + 100).unwrap();
        prop_assert_eq!(p2.transport.as_str(), "relay");
        neg1.report(&p2, ProbeResult::Connected, now + 200, &mut memory);
        prop_assert_eq!(neg1.state(), &NegotiationState::Connected("relay".to_owned()));
        prop_assert_eq!(
            memory.fresh_success("peer-1", &policy, now + 300),
            Some("relay")
        );

        // Next plan prioritizes remembered working transport ("relay") first.
        let next_plan = memory.plan("peer-1", &policy, now + 300);
        prop_assert_eq!(next_plan.first().map(String::as_str), Some("relay"));

        // Failing all transports exhausts negotiation cleanly.
        let mut neg2 = Negotiation::start("peer-2", &policy, &memory, now);
        let mut t = now;
        while let Some(probe) = neg2.next_probe(t) {
            t += 100;
            neg2.report(&probe, ProbeResult::Failed, t, &mut memory);
        }
        prop_assert_eq!(neg2.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg2.probes(), 3);
        prop_assert!(memory.ready_at("peer-2", "quic", &policy) >= now + policy.backoff_base_ms);
    }
}
