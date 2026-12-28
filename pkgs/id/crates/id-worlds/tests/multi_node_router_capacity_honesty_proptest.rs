//! Property-based tests for `multi_node_session::router`
//! (`MultiNodeSessionRouter`) and `capacity_honesty` (`forecast`,
//! `capacity_report`).
//!
//! Refs #20785.

use ed25519_dalek::SigningKey;
use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use id_worlds::multi_node_session::{
    CrossHostTrustStore, MultiNodeSessionError, MultiNodeSessionRouter, ParticipantWorldLink,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn strict_quic_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::IrohQuic,
        read_carrier: CarrierKind::IrohQuic,
        write_carrier: CarrierKind::IrohQuic,
    }
}

fn tls_or_better_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::IrohQuic,
    }
}

fn verifying_key_from_seed(seed: [u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(&seed).verifying_key().to_bytes()
}

proptest! {
    #[test]
    fn router_isolates_capabilities_resume_tokens_and_sibling_worlds(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        resumes in 1_u64..8,
    ) {
        prop_assume!(cap_a != cap_b);
        let key_a = verifying_key_from_seed(seed_a);
        let key_b = verifying_key_from_seed(seed_b);

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::default());
        // Blank world IDs are rejected.
        prop_assert!(matches!(
            router.register_world_authority("   ", key_a, true, strict_quic_policy()),
            Err(MultiNodeSessionError::Trust(_))
        ));

        prop_assert_eq!(
            router.register_world_authority("world-a", key_a, true, strict_quic_policy()),
            Ok(())
        );
        // Duplicate registration is rejected.
        prop_assert_eq!(
            router.register_world_authority("world-a", key_a, true, strict_quic_policy()),
            Err(MultiNodeSessionError::WorldAlreadyRegistered("world-a".to_string()))
        );
        prop_assert_eq!(
            router.register_world_authority("world-b", key_b, true, tls_or_better_policy()),
            Ok(())
        );

        prop_assert_eq!(router.mint_world_join_cap("world-a", cap_a), Ok(()));
        // Re-minting cap_a on world-b is refused as cross-world reuse.
        prop_assert_eq!(
            router.mint_world_join_cap("world-b", cap_a),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-b".to_string(),
                minted_for: "world-a".to_string(),
            })
        );
        prop_assert_eq!(router.mint_world_join_cap("world-b", cap_b), Ok(()));

        // Attaching to world-b with cap_a is refused.
        prop_assert_eq!(
            router.attach_participant("alice", "world-b", cap_a, CarrierKind::IrohQuic, "tok-b"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-b".to_string(),
                minted_for: "world-a".to_string(),
            })
        );

        // Carrier downgrade on world-a (strict QUIC) is refused.
        prop_assert!(matches!(
            router.attach_participant("alice", "world-a", cap_a, CarrierKind::Https, "tok-a"),
            Err(MultiNodeSessionError::Transport(_))
        ));

        let Ok(link_a) = router.attach_participant("alice", "world-a", cap_a, CarrierKind::IrohQuic, "tok-a") else {
            return Err(TestCaseError::fail("attach world-a should succeed"));
        };
        prop_assert!(link_a.connected);
        prop_assert_eq!(link_a.resume_count, 0);

        // Reusing tok-a on world-b is refused.
        prop_assert_eq!(
            router.attach_participant("alice", "world-b", cap_b, CarrierKind::Https, "tok-a"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-b".to_string(),
                minted_for: "world-a".to_string(),
            })
        );

        let Ok(link_b) = router.attach_participant("alice", "world-b", cap_b, CarrierKind::Https, "tok-b") else {
            return Err(TestCaseError::fail("attach world-b should succeed"));
        };
        prop_assert!(link_b.connected);

        // Disconnecting world-a leaves world-b completely connected.
        prop_assert_eq!(router.disconnect_world_link("alice", "world-a"), Ok(()));
        let Some(after_drop_a) = router.link("alice", "world-a") else {
            return Err(TestCaseError::fail("world-a link missing"));
        };
        let Some(after_drop_b) = router.link("alice", "world-b") else {
            return Err(TestCaseError::fail("world-b link missing"));
        };
        prop_assert!(!after_drop_a.connected);
        prop_assert!(after_drop_b.connected);

        // Presenting tok-b to resume world-a is refused.
        prop_assert_eq!(
            router.resume_world_link("alice", "world-a", "tok-b", CarrierKind::IrohQuic),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-a".to_string(),
                minted_for: "world-b".to_string(),
            })
        );
        // Presenting an unknown token to resume world-a is refused.
        prop_assert_eq!(
            router.resume_world_link("alice", "world-a", "unknown-token", CarrierKind::IrohQuic),
            Err(MultiNodeSessionError::InvalidResumeToken {
                world_id: "world-a".to_string(),
            })
        );

        // Valid F12.11 resumes increment resume_count monotonically without disturbing world-b.
        for expected in 1..=resumes {
            let Ok(resumed) = router.resume_world_link("alice", "world-a", "tok-a", CarrierKind::IrohQuic) else {
                return Err(TestCaseError::fail("valid resume must succeed"));
            };
            prop_assert!(resumed.connected);
            prop_assert_eq!(resumed.resume_count, expected);
        }
        let Some(final_b) = router.link("alice", "world-b") else {
            return Err(TestCaseError::fail("world-b link missing after resumes"));
        };
        prop_assert_eq!(final_b.resume_count, 0);
        prop_assert!(final_b.connected);

        // Serde JSON round-trip of the publicly reachable router state.
        // A whole-router round-trip is not expressible under the current
        // production types: the router's maps are keyed by `(String,
        // String)` tuples and `[u8; 32]` capability digests, which
        // serde_json cannot encode as object keys with the derived impls
        // (production's own serde tests round-trip the component types,
        // not the router). Round-trip the trust store and a link instead,
        // including unknown-field rejection on the trust store.
        let Ok(trust_json) = serde_json::to_string(router.trust_store()) else {
            return Err(TestCaseError::fail("trust store serialization failed"));
        };
        let Ok(decoded_trust) = serde_json::from_str::<CrossHostTrustStore>(&trust_json) else {
            return Err(TestCaseError::fail("trust store deserialization failed"));
        };
        prop_assert_eq!(&decoded_trust, router.trust_store());
        let tampered = format!(
            "{{\"unexpected_field\":1,{}}}",
            trust_json.trim_start_matches('{')
        );
        prop_assert!(serde_json::from_str::<CrossHostTrustStore>(&tampered).is_err());

        let Ok(link_json) = serde_json::to_string(final_b) else {
            return Err(TestCaseError::fail("link serialization failed"));
        };
        let Ok(decoded_link) = serde_json::from_str::<ParticipantWorldLink>(&link_json) else {
            return Err(TestCaseError::fail("link deserialization failed"));
        };
        prop_assert_eq!(&decoded_link, final_b);
    }

    #[test]
    fn capacity_honesty_handles_no_cap_future_skew_and_staleness(
        now in 100_000_u64..1_000_000,
        cap in 1_u64..100_000,
        stale_limit in 10_u64..3_600,
        age in 0_u64..10_000,
        future_offset in 1_u64..5_000,
        val in 0_u64..200_000,
    ) {
        let thresholds = HonestyThresholds {
            window_secs: 50_000,
            stale_after_secs: stale_limit,
            ..HonestyThresholds::default()
        };

        // cap == 0 is always Unavailable(NoCap).
        let zero_cap = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 0,
            samples: vec![CapacitySample { at_unix: now, value: val }],
        };
        let zero_fc = forecast(&zero_cap, now, &thresholds);
        prop_assert!(!zero_fc.is_available());
        prop_assert_eq!(
            zero_fc.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Future sample beyond `now` is ignored; only the in-window sample at `now - age` counts.
        let sample_ts = now.saturating_sub(age);
        let curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now.saturating_add(future_offset),
                    value: cap.saturating_mul(2),
                },
                CapacitySample {
                    at_unix: sample_ts,
                    value: val,
                },
            ],
        };
        let fc = forecast(&curve, now, &thresholds);
        if age > stale_limit {
            prop_assert_eq!(
                fc.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::Stale,
                    measured_at_unix: Some(sample_ts),
                }
            );
        } else {
            let Some(m) = fc.measured() else {
                return Err(TestCaseError::fail("fresh sample must be measured"));
            };
            prop_assert_eq!(m.current, val);
            prop_assert_eq!(m.remaining, cap.saturating_sub(val));
            prop_assert_eq!(m.measured_at_unix, sample_ts);
            prop_assert_eq!(m.samples_used, 1);
            prop_assert_eq!(m.trend, None);
            if val >= cap {
                prop_assert_eq!(m.eta_secs, Some(0));
                prop_assert_eq!(m.level, CapacityLevel::AtCap);
                prop_assert!(m.reasons.contains(&LevelReason::AtCap));
            } else {
                prop_assert_eq!(m.eta_secs, None);
            }
        }
    }

    #[test]
    fn capacity_honesty_burst_dedup_and_linear_trend_invariants(
        now in 200_000_u64..1_000_000,
        dt in 60_u64..10_000,
        base in 10_u64..5_000,
        delta in 0_u64..2_000,
        headroom in 1_u64..50_000,
    ) {
        let thresholds = HonestyThresholds {
            window_secs: 100_000,
            stale_after_secs: 3_600,
            ..HonestyThresholds::default()
        };
        let cap = base.saturating_add(delta).saturating_add(headroom);
        let t0 = now - dt;
        let v0 = base;
        let v1 = base.saturating_add(delta);

        // Exact duplicate at t1 collapses to one observation.
        let rising_curve = CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap,
            samples: vec![
                CapacitySample { at_unix: t0, value: v0 },
                CapacitySample { at_unix: now, value: v1 },
                CapacitySample { at_unix: now, value: v1 },
            ],
        };
        let fc = forecast(&rising_curve, now, &thresholds);
        let Some(m) = fc.measured() else {
            return Err(TestCaseError::fail("rising curve must be measured"));
        };
        prop_assert_eq!(m.samples_used, 2);
        prop_assert_eq!(m.current, v1);
        prop_assert_eq!(m.remaining, cap - v1);

        if delta == 0 {
            prop_assert_eq!(m.trend, Some(Trend::Flat));
            prop_assert_eq!(m.eta_secs, None);
        } else {
            prop_assert!(matches!(m.trend, Some(Trend::Rising { .. })), "expected Trend::Rising");
            let Some(eta_s) = m.eta_secs else {
                return Err(TestCaseError::fail("rising curve below cap must have eta_secs"));
            };
            // Exact ceiling of remaining * dt / delta.
            let expected = (u128::from(cap - v1) * u128::from(dt)).div_ceil(u128::from(delta));
            prop_assert_eq!(u128::from(eta_s), expected);
        }

        // Same-second burst picks max value at the newest instant.
        let burst_hi = v1.saturating_add(5);
        let burst_curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: burst_hi.saturating_add(100),
            samples: vec![
                CapacitySample { at_unix: now, value: v1 },
                CapacitySample { at_unix: now, value: burst_hi },
            ],
        };
        let burst_fc = forecast(&burst_curve, now, &thresholds);
        let Some(bm) = burst_fc.measured() else {
            return Err(TestCaseError::fail("burst curve must be measured"));
        };
        prop_assert_eq!(bm.current, burst_hi);
        prop_assert_eq!(bm.samples_used, 2);
        prop_assert_eq!(bm.trend, None);
    }

    #[test]
    fn capacity_report_orders_dimensions_and_breaks_ties_deterministically(
        now in 200_000_u64..1_000_000,
    ) {
        let thresholds = HonestyThresholds::default();
        // Deliberately pass dimensions in reverse order, all AtCap.
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: 100 }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: 100 }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: 100 }],
            },
        ];
        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.dimensions.len(), 3);
        prop_assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
        prop_assert_eq!(report.dimensions[1].dimension, CapacityDimension::StorageBytes);
        prop_assert_eq!(report.dimensions[2].dimension, CapacityDimension::FanOut);
        prop_assert!(!report.has_unavailable());
        prop_assert_eq!(report.highest_level(), Some(CapacityLevel::AtCap));
        let Some(urgent) = report.most_urgent() else {
            return Err(TestCaseError::fail("most_urgent must be present"));
        };
        // Ties break to the first in canonical dimension order (Members).
        prop_assert_eq!(urgent.dimension, CapacityDimension::Members);
    }
}
