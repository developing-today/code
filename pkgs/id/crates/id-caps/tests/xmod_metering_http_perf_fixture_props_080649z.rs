//! Cross-module property-based tests for `metering_schedule`, `http_fetch_url`,
//! and `platform_performance_fixture` (Run 143, `080649z`; Refs #20785, #4403, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::metering_schedule::{
    Calibration, CalibrationCase, FunctionClass, FunctionMeter, HostUnits, MeterLimits,
    MeterRefusal, MeteringError, MeteringSchedule, Priced, ScheduleHistory, WorkDimension,
    WorkSample, route,
};
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::PerformanceEvidenceRefusal;
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use proptest::prelude::*;

fn arb_dimension() -> impl Strategy<Value = WorkDimension> {
    prop_oneof![
        Just(WorkDimension::RowsVisited),
        Just(WorkDimension::BytesHashed),
        Just(WorkDimension::FramesDecoded),
        Just(WorkDimension::BytesRead),
        Just(WorkDimension::BytesWritten),
    ]
}

fn arb_host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,8}\\.[a-z]{2,5}"
}

fn sample_declaration(seed: u8) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        &key,
    );
    (key, decl)
}

proptest! {
    #[test]
    fn metering_schedule_pricing_div_ceil_and_overflow(
        version in 1_u32..1_000_u32,
        dim in arb_dimension(),
        rate in any::<u64>(),
        amount in any::<u64>(),
    ) {
        let schedule = MeteringSchedule::new(version).with_rate("graph", dim, rate);
        prop_assert_eq!(schedule.version(), version);
        prop_assert_eq!(schedule.rate("graph", dim), Some(rate));
        prop_assert_eq!(WorkDimension::from_name(dim.name()), Some(dim));

        let sample = WorkSample::new("graph", [(dim, amount)]);
        let res = schedule.price(&sample);
        if amount == 0 {
            prop_assert_eq!(
                res,
                Ok(Priced {
                    version,
                    units: HostUnits(0),
                })
            );
        } else if let Some(milli) = amount.checked_mul(rate) {
            prop_assert_eq!(
                res,
                Ok(Priced {
                    version,
                    units: HostUnits(milli.div_ceil(1000)),
                })
            );
        } else {
            prop_assert_eq!(res, Err(MeteringError::Overflow));
        }

        // Unknown provider is always refused.
        let unknown_provider = WorkSample::new("missing", [(dim, 1)]);
        prop_assert_eq!(
            schedule.price(&unknown_provider),
            Err(MeteringError::UnknownProvider("missing".to_owned()))
        );
    }

    #[test]
    fn metering_schedule_history_monotonic_and_reprice_isolated(
        v1 in 1_u32..100_u32,
        delta in 1_u32..100_u32,
        rate1 in 1_u64..10_000_u64,
        rate2 in 1_u64..10_000_u64,
        amount in 1_u64..1_000_u64,
    ) {
        let v2 = v1 + delta;
        let s1 = MeteringSchedule::new(v1).with_rate("store", WorkDimension::BytesRead, rate1);
        let s2 = MeteringSchedule::new(v2).with_rate("store", WorkDimension::BytesRead, rate2);

        let mut history = ScheduleHistory::new();
        let sample = WorkSample::new("store", [(WorkDimension::BytesRead, amount)]);
        prop_assert_eq!(history.price(&sample), Err(MeteringError::UnknownVersion(0)));

        prop_assert_eq!(history.publish(s1.clone()), Ok(()));
        // Duplicate or older version is refused.
        prop_assert_eq!(
            history.publish(MeteringSchedule::new(v1)),
            Err(MeteringError::VersionNotNewer { got: v1, last: v1 })
        );
        prop_assert_eq!(history.publish(s2), Ok(()));

        // Reprice under v1 uses v1's rate, while current price uses v2's rate.
        prop_assert_eq!(
            history.reprice(v1, &sample),
            Ok(Priced {
                version: v1,
                units: HostUnits((amount * rate1).div_ceil(1000)),
            })
        );
        prop_assert_eq!(
            history.price(&sample),
            Ok(Priced {
                version: v2,
                units: HostUnits((amount * rate2).div_ceil(1000)),
            })
        );
        prop_assert_eq!(history.at(v1), Some(&s1));
    }

    #[test]
    fn metering_schedule_toml_and_calibration_drift(
        version in 1_u32..500_u32,
        rate in 1_u64..5_000_u64,
        amount in 1_u64..500_u64,
        tolerance_bps in 0_u32..=2_000_u32,
    ) {
        let toml_text = format!(
            "version = {version}\n\n[providers.graph]\nrows_visited = {rate}\n"
        );
        let schedule = MeteringSchedule::from_toml(&toml_text).unwrap();
        let sample = WorkSample::new("graph", [(WorkDimension::RowsVisited, amount)]);
        let priced = schedule.price(&sample).unwrap();

        let exact_cal = Calibration {
            cases: vec![CalibrationCase {
                name: "exact".to_owned(),
                sample,
                expected: priced.units,
            }],
            tolerance_bps,
        };
        prop_assert!(exact_cal.check(&schedule).is_empty());
    }

    #[test]
    fn function_meter_burst_ceiling_refill_and_route(
        burst in 10_u64..200_u64,
        refill in 1_u64..50_u64,
        tick_ceiling in 10_u64..200_u64,
        charge_units in 1_u64..250_u64,
        start_tick in 10_u64..100_u64,
        step in 1_u64..20_u64,
    ) {
        let mut meter = FunctionMeter::new();
        let unmetered = meter.charge(
            "unknown",
            Priced {
                version: 1,
                units: HostUnits(1),
            },
            start_tick,
        );
        prop_assert_eq!(unmetered.refused, Some(MeterRefusal::Unmetered));

        meter.set(
            "fn.a",
            FunctionClass::Provider,
            MeterLimits {
                burst,
                refill_per_tick: refill,
                tick_ceiling,
            },
            start_tick,
        );
        prop_assert_eq!(meter.available("fn.a", start_tick), Some(burst));

        let rec1 = meter.charge(
            "fn.a",
            Priced {
                version: 1,
                units: HostUnits(charge_units),
            },
            start_tick,
        );
        if charge_units > tick_ceiling {
            prop_assert_eq!(rec1.refused, Some(MeterRefusal::TickCeiling));
            prop_assert_eq!(meter.available("fn.a", start_tick), Some(burst));
        } else if charge_units > burst {
            prop_assert_eq!(rec1.refused, Some(MeterRefusal::Burst));
            prop_assert_eq!(meter.available("fn.a", start_tick), Some(burst));
        } else {
            prop_assert_eq!(rec1.refused, None);
            let remaining = burst - charge_units;
            // Backward tick does not refill.
            prop_assert_eq!(meter.available("fn.a", start_tick - 1), Some(remaining));
            // Advancing tick refills up to burst.
            let expected_after = remaining
                .saturating_add(step.saturating_mul(refill))
                .min(burst);
            prop_assert_eq!(meter.available("fn.a", start_tick + step), Some(expected_after));
        }

        let routed = route(vec![unmetered, rec1]);
        prop_assert_eq!(routed.get(&FunctionClass::Guest).map(Vec::len), Some(1));
        prop_assert_eq!(routed.get(&FunctionClass::Provider).map(Vec::len), Some(1));
    }

    #[test]
    fn http_fetch_url_entry_validation_and_host_normalization(
        host in arb_host_label(),
        port in 1_u16..=65_535_u16,
        bad_port in 65_536_u32..=99_999_u32,
    ) {
        let upper_fqdn = format!("{}.", host.to_ascii_uppercase());
        let normalized = normalize_http_fetch_host(&upper_fqdn);
        prop_assert_eq!(&normalized, &host);
        prop_assert_eq!(normalize_http_fetch_host(&normalized), normalized);

        prop_assert_eq!(validate_http_fetch_entry(&upper_fqdn).unwrap(), host.clone());
        let with_port_entry = format!("{upper_fqdn}:{port}");
        let expected_with_port = format!("{host}:{port}");
        prop_assert_eq!(
            validate_http_fetch_entry(&with_port_entry).unwrap(),
            expected_with_port
        );

        // Forbidden entry shapes are rejected. (Hoisted out of
        // prop_assert!: its concat!-based message stringification
        // breaks on nested format! with format arguments.)
        let https_entry = format!("https://{host}");
        let path_entry = format!("{host}/path");
        let user_entry = format!("user@{host}");
        let wildcard_entry = format!("*.{host}");
        let bad_port_entry = format!("{host}:{bad_port}");
        prop_assert!(validate_http_fetch_entry(&https_entry).is_err());
        prop_assert!(validate_http_fetch_entry(&path_entry).is_err());
        prop_assert!(validate_http_fetch_entry(&user_entry).is_err());
        prop_assert!(validate_http_fetch_entry(&wildcard_entry).is_err());
        prop_assert!(validate_http_fetch_entry(&bad_port_entry).is_err());
    }

    #[test]
    fn http_fetch_entry_admits_exact_host_and_port_isolation(
        host in arb_host_label(),
        custom_port in 1_024_u16..=60_000_u16,
    ) {
        let http_default = format!("http://{host}/api");
        let https_default = format!("https://{host}/api");
        let https_custom = format!("https://{host}:{custom_port}/api");
        let sub_url = format!("https://sub.{host}/api");
        let creds_url = format!("https://user:pass@{host}/api");
        let ftp_url = format!("ftp://{host}/file");

        prop_assert_eq!(validate_http_fetch_url(&https_default).unwrap(), host.clone());
        prop_assert!(validate_http_fetch_url(&creds_url).is_err());
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());

        // Bare host admits default ports only, never custom ports or subdomains.
        prop_assert!(http_fetch_entry_admits(&host, &http_default));
        prop_assert!(http_fetch_entry_admits(&host, &https_default));
        prop_assert!(!http_fetch_entry_admits(&host, &https_custom));
        prop_assert!(!http_fetch_entry_admits(&host, &sub_url));
        prop_assert!(!http_fetch_entry_admits(&host, &creds_url));
        prop_assert!(!http_fetch_entry_admits(&host, &ftp_url));

        // Explicit host:port admits only that port.
        let with_port = format!("{host}:{custom_port}");
        prop_assert!(http_fetch_entry_admits(&with_port, &https_custom));
        prop_assert!(!http_fetch_entry_admits(&with_port, &https_default));

        let source = HttpFetchSource {
            entry: with_port,
            capture_lifetime_ms: Some(5_000),
        };
        prop_assert_eq!(
            http_fetch_source_admits(&source, &https_custom),
            http_fetch_entry_admits(&source.entry, &https_custom)
        );
    }

    #[test]
    fn ecs_workload_fixture_digest_and_deterministic_checksum(
        entities in 1_u64..=64_u64,
        updates in 1_u64..=32_u64,
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates).unwrap();
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);

        let digest = fixture.digest();
        prop_assert_eq!(digest.len(), 64);
        prop_assert!(digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        prop_assert_eq!(digest, fixture.digest());

        let other = EcsWorkloadFixture::new(entities, updates + 1).unwrap();
        prop_assert_ne!(fixture.digest(), other.digest());

        // Exact closed-form verification of run_batch() checksum.
        let expected_checksum: u64 = (0..entities).fold(0_u64, |acc, id| {
            let velocity = (id % 17) + 1;
            let final_pos = id + updates * velocity;
            acc.wrapping_add(final_pos)
        });
        prop_assert_eq!(fixture.run_batch(), Ok(expected_checksum));
        prop_assert_eq!(fixture.run_batch(), Ok(expected_checksum));
    }
}

#[test]
fn ecs_workload_fixture_rejects_zero_overflow_and_invalid_measure_inputs() {
    assert_eq!(
        EcsWorkloadFixture::new(0, 1),
        Err(PerformanceFixtureError::ZeroWork)
    );
    assert_eq!(
        EcsWorkloadFixture::new(1, 0),
        Err(PerformanceFixtureError::ZeroWork)
    );
    assert_eq!(
        EcsWorkloadFixture::new(u64::MAX, 2),
        Err(PerformanceFixtureError::WorkCountOverflow)
    );

    let fixture = EcsWorkloadFixture::new(8, 2).unwrap();
    let (key, decl) = sample_declaration(13);
    let guest = GuestRuntimeProfile {
        guest: "roc-world".to_owned(),
        guest_version: "1.0.0".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
    };
    let host = HostProfile {
        name: "runner-a".to_owned(),
        cpu_model: "CPU".to_owned(),
        cpu_cores: 4,
        memory_bytes: 1_024 * 1_024,
        os_release: "linux-6.1".to_owned(),
    };

    assert_eq!(
        fixture.measure_signed_evidence(&decl, &key, &guest, &host, 0, Duration::from_millis(5)),
        Err(PerformanceFixtureError::ZeroSamples)
    );
    assert_eq!(
        fixture.measure_signed_evidence(&decl, &key, &guest, &host, 1, Duration::ZERO),
        Err(PerformanceFixtureError::WindowTooShort)
    );
    let mut bad_host = host.clone();
    bad_host.cpu_cores = 0;
    assert_eq!(
        fixture.measure_signed_evidence(
            &decl,
            &key,
            &guest,
            &bad_host,
            1,
            Duration::from_millis(5)
        ),
        Err(PerformanceFixtureError::InvalidHostProfile)
    );
    let mut blank_guest = guest;
    blank_guest.guest = "   ".to_owned();
    assert_eq!(
        fixture.measure_signed_evidence(
            &decl,
            &key,
            &blank_guest,
            &host,
            1,
            Duration::from_millis(5)
        ),
        Err(PerformanceFixtureError::InvalidEvidence(
            PerformanceEvidenceRefusal::InvalidField("guest")
        ))
    );
}
