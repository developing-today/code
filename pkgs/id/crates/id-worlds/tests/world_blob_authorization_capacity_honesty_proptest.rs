//! Property-based tests for `world_blob_authorization` and `capacity_honesty` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct CountingOpener {
    partition: Option<&'static str>,
    alias: String,
    service: WorldService,
    lookups: AtomicUsize,
    opens: AtomicUsize,
    creates: AtomicUsize,
}

impl WorldOpener for CountingOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let matched = name == self.alias;
        let service = self.service.clone();
        Box::pin(async move { Ok(matched.then_some(service)) })
    }

    fn exists(&self, name: &str) -> bool {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        name == self.alias
    }

    fn list(&self) -> Vec<String> {
        vec![self.alias.clone()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn build_hub(
    partition: Option<&'static str>,
    world_id: &str,
    alias: &str,
) -> (WorldHub, Arc<CountingOpener>, WorldHandle) {
    let world = WorldHandle::spawn(
        WorldCore::new(world_id, WorldLimits::default()).expect("valid world core"),
    );
    let opener = Arc::new(CountingOpener {
        partition,
        alias: alias.to_owned(),
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        lookups: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        opener.clone(),
        Some("admin".to_owned()),
        alias,
        HubLimits::default(),
    );
    (hub, opener, world)
}

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn dimension_strategy() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

const DAY_SECS: u64 = 86_400;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_blob_auth_matching_jurisdiction_admits_and_revocation_denies(
        jurisdiction in jurisdiction_strategy(),
        world_id in "[a-z][a-z0-9_-]{3,20}",
        alias in "[a-z][a-z0-9_-]{2,14}",
        binding_hex in "[0-9a-f]{32}",
    ) {
        prop_assume!(world_id != alias);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async {
            let (hub, opener, world) =
                build_hub(Some(jurisdiction.as_str()), &world_id, &alias);
            let (participant, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .expect("issue JOIN capability");
            let caller = VerifiedWorldCaller {
                binding_id: binding_hex.clone(),
                jurisdiction,
            };

            let auth = resolve_world_blob_authorization(&hub, Some(&caller), &alias, cap.clone())
                .await
                .expect("matching partition and live JOIN capability must admit");
            prop_assert_eq!(auth.world_id(), world_id.as_str());
            prop_assert_ne!(auth.world_id(), alias.as_str());
            prop_assert_ne!(auth.world_id(), binding_hex.as_str());
            prop_assert_eq!(auth.jurisdiction(), jurisdiction);
            prop_assert_eq!(auth.participant_id(), participant.id);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.revoke(participant.id).await.expect("revoke participant");
            let after_revoke =
                resolve_world_blob_authorization(&hub, Some(&caller), &alias, cap).await;
            prop_assert_eq!(after_revoke, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.shutdown().await.expect("shutdown world");
            Ok(())
        })?;
    }

    #[test]
    fn prop_blob_auth_mismatch_or_unassigned_refuses_before_opener(
        name in "[a-z0-9_-]{1,24}",
        caller_jurisdiction in jurisdiction_strategy(),
        mode in 0u8..4,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async {
            let (partition, caller_opt) = match mode {
                0 => (Some(caller_jurisdiction.as_str()), None),
                1 => (None, Some(VerifiedWorldCaller {
                    binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                    jurisdiction: caller_jurisdiction,
                })),
                2 => {
                    let other = match caller_jurisdiction {
                        WorldCallerJurisdiction::Us => "eu",
                        WorldCallerJurisdiction::Eu => "fedramp",
                        WorldCallerJurisdiction::Fedramp => "us",
                    };
                    (Some(other), Some(VerifiedWorldCaller {
                        binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                        jurisdiction: caller_jurisdiction,
                    }))
                }
                _ => (Some("unknown-partition"), Some(VerifiedWorldCaller {
                    binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                    jurisdiction: caller_jurisdiction,
                })),
            };
            let (hub, opener, world) = build_hub(partition, "immutable-id", "alias");
            let (_, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .expect("issue cap");

            let res = resolve_world_blob_authorization(&hub, caller_opt.as_ref(), &name, cap).await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            prop_assert_eq!(hub.open_count(), 0);

            world.shutdown().await.expect("shutdown world");
            Ok(())
        })?;
    }

    #[test]
    fn prop_blob_auth_unknown_alias_and_foreign_capability_uniform_refusal(
        jurisdiction in jurisdiction_strategy(),
        alias in "[a-z]{3,10}",
        missing_alias in "[a-z]{3,10}",
    ) {
        prop_assume!(alias != missing_alias);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async {
            let (hub, opener, world) =
                build_hub(Some(jurisdiction.as_str()), "world-primary", &alias);
            let foreign_world = WorldHandle::spawn(
                WorldCore::new("world-foreign", WorldLimits::default()).expect("foreign world"),
            );
            let (_, foreign_cap) = foreign_world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .expect("foreign cap");
            let (_, local_cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .expect("local cap");
            let caller = VerifiedWorldCaller {
                binding_id: "abcdef0123456789abcdef0123456789".to_owned(),
                jurisdiction,
            };

            let foreign_res =
                resolve_world_blob_authorization(&hub, Some(&caller), &alias, foreign_cap).await;
            let missing_res =
                resolve_world_blob_authorization(&hub, Some(&caller), &missing_alias, local_cap)
                    .await;
            prop_assert_eq!(foreign_res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(missing_res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.shutdown().await.expect("shutdown local");
            foreign_world.shutdown().await.expect("shutdown foreign");
            Ok(())
        })?;
    }

    #[test]
    fn prop_capacity_forecast_permutation_retry_and_clock_skew_invariance(
        dimension in dimension_strategy(),
        cap in 100u64..=1_000_000,
        now in 10_000_000u64..=1_900_000_000,
        offsets in prop::collection::vec(0u64..=3_000, 1..=10),
        values in prop::collection::vec(0u64..=1_200_000, 1..=10),
        future_delta in 1u64..=10_000,
    ) {
        let thresholds = HonestyThresholds::default();
        let len = offsets.len().min(values.len());
        let mut samples: Vec<CapacitySample> = (0..len)
            .map(|i| CapacitySample {
                at_unix: now - offsets[i],
                value: values[i],
            })
            .collect();

        let base_curve = CapacityCurve {
            dimension,
            cap,
            samples: samples.clone(),
        };
        let base_forecast = forecast(&base_curve, now, &thresholds);
        prop_assert!(base_forecast.is_available());
        let m = base_forecast.measured().expect("measured forecast");

        // Exact mathematical invariants on measured fields.
        prop_assert_eq!(m.remaining, cap.saturating_sub(m.current));
        let expected_permille =
            u32::try_from(u128::from(m.current) * 1000 / u128::from(cap)).unwrap_or(u32::MAX);
        prop_assert_eq!(m.used_permille, expected_permille);
        prop_assert_eq!(m.level == CapacityLevel::Ok, m.reasons.is_empty());
        prop_assert_eq!(m.level.requires_attention(), m.level != CapacityLevel::Ok);

        // Reversed order + duplicate retries + future clock-skew + stale out-of-window sample
        // must produce an identical forecast.
        let dup = samples[0];
        samples.reverse();
        samples.push(dup);
        samples.push(dup);
        samples.push(CapacitySample {
            at_unix: now.saturating_add(future_delta),
            value: cap.saturating_mul(2),
        });
        samples.push(CapacitySample {
            at_unix: now.saturating_sub(thresholds.window_secs + 1),
            value: 0,
        });
        let perturbed = CapacityCurve {
            dimension,
            cap,
            samples,
        };
        prop_assert_eq!(forecast(&perturbed, now, &thresholds), base_forecast);
    }

    #[test]
    fn prop_capacity_forecast_unavailable_guards_no_cap_empty_and_stale(
        dimension in dimension_strategy(),
        cap in 1u64..=100_000,
        now in 10_000_000u64..=1_900_000_000,
        stale_extra in 1u64..=10_000,
        val in 0u64..=50_000,
    ) {
        let thresholds = HonestyThresholds::default();

        // Zero cap -> NoCap.
        let no_cap = forecast(
            &CapacityCurve {
                dimension,
                cap: 0,
                samples: vec![CapacitySample { at_unix: now, value: val }],
            },
            now,
            &thresholds,
        );
        prop_assert!(!no_cap.is_available());
        prop_assert_eq!(no_cap.level(), None);
        prop_assert_eq!(no_cap.measured(), None);
        prop_assert_eq!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Empty samples -> NoSamples.
        let empty = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: Vec::new(),
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            empty.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // Stale sample inside window but older than stale_after_secs -> Stale.
        let stale_at = now - thresholds.stale_after_secs - stale_extra;
        let stale = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: vec![CapacitySample {
                    at_unix: stale_at,
                    value: val,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(stale_at),
            }
        );
    }

    #[test]
    fn prop_capacity_forecast_linear_rise_and_at_cap_invariants(
        dimension in dimension_strategy(),
        rate_per_day in 1u64..=500,
        days in 2u64..=15,
        headroom_days in 1u64..=40,
        over_cap_extra in 0u64..=500,
    ) {
        let now = 1_800_000_000u64;
        let thresholds = HonestyThresholds::default();
        let current = rate_per_day * days;
        let cap = current + rate_per_day * headroom_days;
        let samples: Vec<CapacitySample> = (0..=days)
            .map(|d| CapacitySample {
                at_unix: now - (days - d) * DAY_SECS,
                value: rate_per_day * d,
            })
            .collect();

        let fc = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples,
            },
            now,
            &thresholds,
        );
        let m = fc.measured().expect("rising curve is measured");
        prop_assert_eq!(m.current, current);
        prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: rate_per_day }));
        prop_assert_eq!(m.eta_secs, Some(headroom_days * DAY_SECS));

        // Verify at-or-over-cap invariant.
        let at_cap = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: cap + over_cap_extra,
                }],
            },
            now,
            &thresholds,
        );
        let m_cap = at_cap.measured().expect("at-cap measured");
        prop_assert_eq!(m_cap.remaining, 0);
        prop_assert_eq!(m_cap.eta_secs, Some(0));
        prop_assert_eq!(m_cap.level, CapacityLevel::AtCap);
        prop_assert_eq!(m_cap.reasons.clone(), vec![LevelReason::AtCap]);
    }

    #[test]
    fn prop_capacity_report_orders_dimensions_and_tracks_most_urgent(
        members_val in 0u64..=120,
        storage_val in 0u64..=120,
        fanout_available in any::<bool>(),
    ) {
        let now = 1_800_000_000u64;
        let thresholds = HonestyThresholds::default();
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: 100,
                samples: if fanout_available {
                    vec![CapacitySample { at_unix: now, value: 50 }]
                } else {
                    Vec::new()
                },
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: storage_val }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: members_val }],
            },
        ];

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        let ordered: Vec<CapacityDimension> =
            report.dimensions.iter().map(|d| d.dimension).collect();
        prop_assert_eq!(
            ordered,
            vec![
                CapacityDimension::Members,
                CapacityDimension::StorageBytes,
                CapacityDimension::FanOut,
            ]
        );
        prop_assert_eq!(report.has_unavailable(), !fanout_available);
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(id_worlds::capacity_honesty::DimensionForecast::level)
        );
        prop_assert!(report.dimension(CapacityDimension::Members).is_some());
    }
}
