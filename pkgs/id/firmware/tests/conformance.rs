//! FakeDevice conformance suite for the firmware skeleton (#5783
//! slice 2). Oracle: the conformance model in `id::device_bridge`
//! (PR #7976, bounded by #18694) — every test here names the model
//! behaviour it holds the skeleton to, and the gap test runs the
//! skeleton differentially against `FakeDevice` itself.
//!
//! The whole suite is gated on the `host-test` feature: it is the
//! host harness for the skeleton, never part of a target build.
#![cfg(feature = "host-test")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id::device_bridge::{
    Bridge, FakeDevice, JournalGapSignal, Verdict, example_manifest,
};
use id_firmware::{
    Authenticator, BrokerError, Credential, FakeBroker, FirmwareDevice, JitteredBackoff,
    MIN_TIME_TICK_MS, backoff_delay_ms, device::is_closed_subset, topics,
};

fn provisioned() -> (Authenticator, Credential) {
    let mut auth = Authenticator::new();
    auth.provision("device-1", "token-1");
    (
        auth,
        Credential {
            device_id: "device-1".to_owned(),
            token: "token-1".to_owned(),
        },
    )
}

fn firmware(cred: &Credential) -> FirmwareDevice {
    FirmwareDevice::new("device-1", "worlds/abc", example_manifest(), cred.clone())
}

#[test]
fn topics_follow_the_per_world_prefix() {
    // Oracle: device_bridge topic contract.
    let set = topics("worlds/abc/devices/device-1");
    assert_eq!(set.manifest, "worlds/abc/devices/device-1/manifest");
    assert_eq!(set.wants, "worlds/abc/devices/device-1/wants");
    assert_eq!(set.result, "worlds/abc/devices/device-1/cap/result");
    assert_eq!(set.surface, "worlds/abc/devices/device-1/surface");
    assert_eq!(set.events, "worlds/abc/devices/device-1/events");
}

#[test]
fn connect_publishes_the_retained_manifest() {
    // Oracle: manifest is the only retained document; a late
    // subscriber reads back exactly what the device published.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let mut device = firmware(&cred);
    device.connect(&mut broker).unwrap();
    assert!(device.is_connected());
    let retained = broker.retained_manifest("worlds/abc").unwrap();
    let parsed = id_caps::world_caps::DeviceManifest::from_json(
        &serde_json::from_str(retained).expect("retained manifest is JSON"),
    )
    .unwrap();
    assert_eq!(parsed, example_manifest());
}

#[test]
fn auth_fails_closed() {
    // Oracle: unknown device or wrong credential refuses the
    // connection and nothing is published or delivered.
    let (auth, _) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let wrong = Credential {
        device_id: "device-1".to_owned(),
        token: "wrong".to_owned(),
    };
    let mut device = firmware(&wrong);
    assert_eq!(
        device.connect(&mut broker).unwrap_err(),
        BrokerError::AuthDenied
    );
    assert!(!device.is_connected());
    assert!(broker.retained_manifest("worlds/abc").is_none());
    assert!(broker.received_wants.is_empty());
}

#[test]
fn full_flow_wants_in_result_out() {
    // Oracle: the #2343 acceptance flow — wants in, result out with
    // web-equivalent refusal vocabulary.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let mut device = firmware(&cred);
    device.connect(&mut broker).unwrap();
    device
        .publish_wants(
            &mut broker,
            &[("r1", "device.info", serde_json::json!({}))],
        )
        .unwrap();
    assert_eq!(broker.received_wants.len(), 1);
    let bridge = Bridge::new(BTreeSet::from(["device.info".to_owned()]));
    let verdicts = bridge.evaluate_wants(&broker.received_wants[0]).unwrap();
    assert_eq!(verdicts.len(), 1);
    assert!(matches!(verdicts[0].1, Verdict::Result(_)));
}

#[test]
fn closed_subset_guard_refuses_before_publishing() {
    // Oracle: design #8001 invariant I-1 — anything outside the
    // closed subset is a bug, refused on the device before the wire.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let mut device = firmware(&cred);
    device.connect(&mut broker).unwrap();
    assert!(is_closed_subset("device.info"));
    assert!(!is_closed_subset("shell.exec"));
    let error = device
        .publish_wants(&mut broker, &[("r1", "shell.exec", serde_json::json!({}))])
        .unwrap_err();
    assert!(format!("{error}").contains("outside the closed subset"));
    assert!(broker.received_wants.is_empty());
}

#[test]
fn retained_wants_is_rejected_by_the_broker() {
    // Oracle: a retained wants would replay a stale request; the
    // transport refuses it and the firmware never sends one.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    broker.connect(&cred).unwrap();
    let wants = r#"{"v": 1, "requests": []}"#;
    assert_eq!(
        broker.publish_wants("device-1", wants, true).unwrap_err(),
        BrokerError::RetainedWants
    );
    assert!(broker.received_wants.is_empty());
}

#[test]
fn oversize_wants_is_rejected() {
    // Oracle: the 64 KiB wants bound is enforced at publish time.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let mut device = firmware(&cred);
    device.connect(&mut broker).unwrap();
    let big = "x".repeat(id_caps::world_caps::MAX_ARGS_BYTES);
    let error = device
        .publish_wants(
            &mut broker,
            &[("r1", "device.info", serde_json::json!({"pad": big}))],
        )
        .unwrap_err();
    assert!(format!("{error}").contains("exceeds its wire bound"), "{error}");
}

#[test]
fn tick_enforces_the_minimum_interval() {
    // Oracle: the 1 Hz time.tick floor (PR #7976).
    let (_auth, cred) = provisioned();
    let mut device = firmware(&cred);
    device.tick(1_000).unwrap();
    assert!(device.tick(1_000 + MIN_TIME_TICK_MS - 1).is_err());
    device.tick(1_000 + MIN_TIME_TICK_MS).unwrap();
    assert_eq!(device.journal.len(), 2);
}

#[test]
fn journal_never_exceeds_capacity() {
    // Oracle: I-5 bounded store-and-forward (model bound, #18694).
    let (_auth, cred) = provisioned();
    let mut device = FirmwareDevice::with_journal_capacity(
        "device-1",
        "worlds/abc",
        example_manifest(),
        cred,
        8,
    )
    .unwrap();
    for tick in 0..128_u64 {
        device.tick((tick + 1) * MIN_TIME_TICK_MS).unwrap();
    }
    assert_eq!(device.journal.len(), 8);
}

#[test]
fn gap_after_reconnect_matches_the_fake_device_model() {
    // Oracle: differential run against FakeDevice — after overflow,
    // both retain the newest capacity-sized suffix and surface one
    // contiguous gap range on reconnect.
    let (auth, cred) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let capacity = 4;
    let mut model = FakeDevice::with_journal_capacity(
        "device-1",
        "worlds/abc",
        example_manifest(),
        capacity,
    )
    .unwrap();
    let mut device = FirmwareDevice::with_journal_capacity(
        "device-1",
        "worlds/abc",
        example_manifest(),
        cred.clone(),
        capacity,
    )
    .unwrap();
    for tick in 0..10_u64 {
        let at = (tick + 1) * MIN_TIME_TICK_MS;
        model.tick(at).unwrap();
        device.tick(at).unwrap();
    }
    model.connect(&mut broker, &cred).unwrap();
    // The model published the retained manifest; reconnect the
    // skeleton against a fresh broker over the same authenticator.
    let (auth2, cred2) = provisioned();
    let mut broker2 = FakeBroker::new(auth2);
    device.connect(&mut broker2).unwrap();
    let _ = cred2;
    assert_eq!(device.journal, model.journal);
    assert_eq!(
        device.journal_sequences.iter().copied().collect::<Vec<_>>(),
        vec![8, 9, 10, 11]
    );
    assert_eq!(device.last_reconnect_gap, model.last_reconnect_gap);
    assert_eq!(
        device.last_reconnect_gap,
        Some(JournalGapSignal {
            first_missing_sequence: 1,
            last_missing_sequence: 7,
        })
    );
}

#[test]
fn backoff_grows_caps_and_jitters_per_device() {
    // Oracle: shared capped exponential backoff (model) plus the
    // design §4 per-device jitter — deterministic for one device,
    // divergent across devices, never below the shared base.
    assert_eq!(backoff_delay_ms(0), 500);
    assert_eq!(backoff_delay_ms(100), 30_000);
    let a = JitteredBackoff::from_device_id("device-1");
    let b = JitteredBackoff::from_device_id("device-2");
    for attempt in 0..10_u32 {
        assert_eq!(a.delay_ms(attempt), a.delay_ms(attempt));
        assert!(a.delay_ms(attempt) >= backoff_delay_ms(attempt));
        assert!(a.delay_ms(attempt) < backoff_delay_ms(attempt) + 500);
    }
    assert!((0..10_u32).any(|attempt| a.delay_ms(attempt) != b.delay_ms(attempt)));
}

#[test]
fn failed_connects_drive_the_reconnect_delay() {
    // Oracle: consecutive failures grow the delay the device waits
    // before its next attempt.
    let (auth, _) = provisioned();
    let mut broker = FakeBroker::new(auth);
    let wrong = Credential {
        device_id: "device-1".to_owned(),
        token: "wrong".to_owned(),
    };
    let mut device = firmware(&wrong);
    let first = device.reconnect_delay_ms();
    device.connect(&mut broker).unwrap_err();
    let second = device.reconnect_delay_ms();
    device.connect(&mut broker).unwrap_err();
    let third = device.reconnect_delay_ms();
    assert!(first <= second && second <= third, "{first} {second} {third}");
    assert!(third > first);
}

#[test]
fn encoder_reports_as_key_with_signed_delta() {
    // Oracle: a rotary encoder reports as a Key event with a signed
    // delta in args (bridge model).
    let (_auth, cred) = provisioned();
    let device = firmware(&cred);
    let event = device.encoder_event("volume", -3);
    assert_eq!(event["kind"], "Key");
    assert_eq!(event["args"]["delta"], -3);
}
