//! #8307 acceptance, through the public include path: the
//! seeded-corpus determinism invariant of the shared workload
//! generator (#5891) — same seed, same workload sequence — plus the
//! scheduler's run-level determinism over a recording surface.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Duration;

use common::loadgen::{
    Actor, ChurnCase, ChurnStream, Corpus, ErrorClass, GarbageCase, GarbageStream, MixTable,
    Modifier, OfferedInput, OpError, OpKind, OpenLoopSchedule, Profile, RampSchedule, RunSpec,
    Surface, Target, TargetLocation, Throughput, Workload, guard_target, healthy_within,
    honest_throughput_at_least, no_wedge, pad_json_to, state_bounded,
};

#[test]
fn same_seed_produces_the_same_corpus_sequence() {
    let corpus_a = Corpus::new(0x5891);
    let corpus_b = Corpus::new(0x5891);
    let sequence_a: Vec<Vec<u8>> = (0..64)
        .map(|index| corpus_a.payload(2, index, 48))
        .collect();
    let sequence_b: Vec<Vec<u8>> = (0..64)
        .map(|index| corpus_b.payload(2, index, 48))
        .collect();
    assert_eq!(sequence_a, sequence_b);
    // And the sequence is actually seed-driven, not constant.
    let other = Corpus::new(0x5892);
    assert_ne!(sequence_a[0], other.payload(2, 0, 48));
}

#[derive(Default)]
struct RecordingTarget {
    stream: Vec<(u32, OpKind, Vec<u8>)>,
}

struct Session {
    actor: u32,
}

impl Target<Session> for RecordingTarget {
    fn connect(&mut self, _seed: u64, actor: &Actor) -> Result<Session, OpError> {
        Ok(Session { actor: actor.index })
    }

    fn execute(
        &mut self,
        session: &mut Session,
        op: OpKind,
        payload: &[u8],
    ) -> Result<Duration, OpError> {
        self.stream.push((session.actor, op, payload.to_vec()));
        Ok(Duration::from_micros(5))
    }

    fn disconnect(&mut self, _session: Session) -> Result<(), OpError> {
        Ok(())
    }
}

fn spec(seed: u64) -> RunSpec {
    RunSpec {
        seed,
        workload: Workload {
            name: "determinism".to_owned(),
            mix: MixTable::new(&[
                (OpKind::JournalAppend, 500),
                (OpKind::CapabilityCheck, 250),
                (OpKind::WorldSync, 250),
            ])
            .unwrap(),
            ops_per_actor: 40,
            warm_up_ops: 0,
            payload_bytes: 24,
        },
        profile: Profile::honest("bench"),
        scale: "S0".to_owned(),
        surface: Surface::InProcess,
        actors: 3,
        operator_allows_remote: false,
    }
}

#[test]
fn same_seed_produces_the_same_workload_sequence() {
    let mut a = RecordingTarget::default();
    let mut b = RecordingTarget::default();
    let summary_a = common::loadgen::run(&mut a, &spec(1234)).unwrap();
    let summary_b = common::loadgen::run(&mut b, &spec(1234)).unwrap();
    assert_eq!(a.stream, b.stream);
    assert_eq!(summary_a, summary_b);
    assert_eq!(summary_a.ops, 3 * 40);
}

const fn garbage_stream(seed: u64) -> GarbageStream {
    GarbageStream {
        seed,
        invalid_every: 10,
        cap: 1024,
        boundary_period: 128,
    }
}

#[test]
fn the_garbage_stream_is_a_pure_function_of_seed_and_index() {
    let a: Vec<OfferedInput> = (0..3_840)
        .map(|i| garbage_stream(0x5892).input_at(i))
        .collect();
    let b: Vec<OfferedInput> = (0..3_840)
        .map(|i| garbage_stream(0x5892).input_at(i))
        .collect();
    assert_eq!(a, b);
    let other: Vec<OfferedInput> = (0..3_840)
        .map(|i| garbage_stream(0x5893).input_at(i))
        .collect();
    assert_ne!(a, other, "the invalid cases are drawn from the seed");
}

#[test]
fn one_offer_in_ten_is_invalid_and_every_case_appears() {
    let stream = garbage_stream(0x5892);
    let inputs: Vec<OfferedInput> = (0..3_840).map(|i| stream.input_at(i)).collect();
    for (index, input) in inputs.iter().enumerate() {
        assert_eq!(
            input.is_valid(),
            index % 10 != 9,
            "offer {index}: {input:?}"
        );
    }
    for case in GarbageCase::ALL {
        assert!(
            inputs.contains(&OfferedInput::Invalid(case)),
            "{} never offered in a 30-second phase",
            case.name()
        );
    }
    // The in-cap boundary sizes sit at fixed slots of each cycle.
    assert_eq!(stream.input_at(0), OfferedInput::ValidAtSize(1_023));
    assert_eq!(stream.input_at(64), OfferedInput::ValidAtSize(1_024));
    assert_eq!(stream.input_at(128), OfferedInput::ValidAtSize(1_023));
    assert_eq!(stream.input_at(1), OfferedInput::Valid);
}

#[test]
fn padding_keeps_the_frame_and_hits_the_exact_size() {
    let frame = r#"{"type":"info"}"#;
    let padded = pad_json_to(frame, 64).unwrap();
    assert_eq!(padded.len(), 64);
    assert!(padded.starts_with(frame));
    assert_eq!(padded.trim_end(), frame);
    assert_eq!(pad_json_to(frame, frame.len()).unwrap(), frame);
    assert!(pad_json_to(frame, frame.len() - 1).is_none());
}

#[test]
fn the_open_loop_schedule_offers_at_the_rate_regardless_of_outcomes() {
    let schedule = OpenLoopSchedule {
        rate_per_sec: 128.0,
        duration: Duration::from_secs(30),
    };
    assert_eq!(schedule.offers(), 3_840);
    assert_eq!(schedule.due_at(0), Duration::ZERO);
    assert_eq!(schedule.due_at(128), Duration::from_secs(1));
    assert!(schedule.due_at(schedule.offers() - 1) < schedule.duration);
    let idle = OpenLoopSchedule {
        rate_per_sec: 0.0,
        duration: Duration::from_secs(30),
    };
    assert_eq!(idle.offers(), 0);
}

#[test]
fn the_ramp_schedule_climbs_from_half_to_full_rate_over_the_phase() {
    // Row 7's profile: C_rate/2 to C_rate (32 to 64 offers/s) over 30 s.
    let ramp = RampSchedule {
        from_per_sec: 32.0,
        to_per_sec: 64.0,
        duration: Duration::from_secs(30),
    };
    // The ramp's area: (32 + 64) / 2 * 30.
    assert_eq!(ramp.offers(), 1_440);
    assert_eq!(ramp.due_at(0), Duration::ZERO);
    // The offer one past the last is due exactly at the end.
    assert_eq!(ramp.due_at(ramp.offers()), ramp.duration);
    assert!(ramp.due_at(ramp.offers() - 1) < ramp.duration);
    // Offers come strictly in order, closer together as the rate climbs.
    let dues: Vec<Duration> = (0..ramp.offers()).map(|n| ramp.due_at(n)).collect();
    assert!(dues.windows(2).all(|pair| pair[0] < pair[1]));
    let first_gap = dues[1].checked_sub(dues[0]).unwrap();
    let last_gap = dues[dues.len() - 1]
        .checked_sub(dues[dues.len() - 2])
        .unwrap();
    assert!(last_gap < first_gap, "{first_gap:?} then {last_gap:?}");
    // About half the rate in the first second, the full rate in the last.
    let in_first = dues
        .iter()
        .filter(|due| **due < Duration::from_secs(1))
        .count();
    let in_last = dues
        .iter()
        .filter(|due| **due >= Duration::from_secs(29))
        .count();
    assert_eq!(in_first, 33);
    assert_eq!(in_last, 63);
    assert!((ramp.rate_at(Duration::ZERO) - 32.0).abs() < 1e-9);
    assert!((ramp.rate_at(ramp.duration) - 64.0).abs() < 1e-9);
    assert!((ramp.rate_at(Duration::from_secs(60)) - 64.0).abs() < 1e-9);
}

#[test]
fn a_flat_ramp_is_the_open_loop_schedule() {
    let flat = RampSchedule {
        from_per_sec: 128.0,
        to_per_sec: 128.0,
        duration: Duration::from_secs(30),
    };
    let open = OpenLoopSchedule {
        rate_per_sec: 128.0,
        duration: Duration::from_secs(30),
    };
    assert_eq!(flat.offers(), open.offers());
    for index in [0, 1, 127, 128, 3_839] {
        assert_eq!(flat.due_at(index), open.due_at(index), "offer {index}");
    }
    let from_zero = RampSchedule {
        from_per_sec: 0.0,
        to_per_sec: 2.0,
        duration: Duration::from_secs(10),
    };
    assert_eq!(from_zero.offers(), 10);
    // Cumulative offers t^2 / 10 reach 10 at t = 10.
    let tenth = from_zero.due_at(10);
    assert!(
        tenth.abs_diff(Duration::from_secs(10)) < Duration::from_micros(1),
        "{tenth:?}"
    );
    let idle = RampSchedule {
        from_per_sec: 0.0,
        to_per_sec: 0.0,
        duration: Duration::from_secs(30),
    };
    assert_eq!(idle.offers(), 0);
}

#[test]
fn healthy_within_retries_until_the_probe_succeeds_or_the_window_closes() {
    let mut calls = 0;
    let took = healthy_within(Duration::from_secs(5), Duration::from_millis(1), || {
        calls += 1;
        if calls < 3 {
            Err(OpError::Failed(format!("attempt {calls}")))
        } else {
            Ok(())
        }
    })
    .unwrap();
    assert_eq!(calls, 3);
    assert!(took < Duration::from_secs(5));

    let refused = || {
        Err(OpError::Rejected {
            class: ErrorClass::Refused,
            message: "still down".to_owned(),
        })
    };
    let error =
        healthy_within(Duration::from_millis(20), Duration::from_millis(5), refused).unwrap_err();
    assert_eq!(
        error,
        OpError::Rejected {
            class: ErrorClass::Refused,
            message: "still down".to_owned(),
        }
    );
}

#[test]
fn the_churn_stream_is_seeded_and_offers_every_lifecycle() {
    let cases: Vec<ChurnCase> = (0..3_840)
        .map(|i| ChurnStream { seed: 0x5893 }.case_at(i))
        .collect();
    let again: Vec<ChurnCase> = (0..3_840)
        .map(|i| ChurnStream { seed: 0x5893 }.case_at(i))
        .collect();
    assert_eq!(cases, again);
    let other: Vec<ChurnCase> = (0..3_840)
        .map(|i| ChurnStream { seed: 0x5894 }.case_at(i))
        .collect();
    assert_ne!(cases, other);
    for case in ChurnCase::ALL {
        assert!(cases.contains(&case), "{} never offered", case.name());
    }
}

#[test]
fn no_wedge_wants_the_queues_drained_and_then_held_empty() {
    let gap = Duration::from_millis(1);
    let mut depths = vec![3_u64, 1, 0].into_iter();
    let drained = no_wedge(
        Duration::from_secs(5),
        Duration::from_millis(10),
        gap,
        || Ok(depths.next().unwrap_or(0)),
    );
    assert!(drained.is_ok(), "{drained:?}");

    let stuck = no_wedge(
        Duration::from_millis(20),
        Duration::from_millis(10),
        gap,
        || Ok(7),
    );
    assert!(stuck.unwrap_err().contains("still held 7"));

    let mut refill = vec![0_u64, 0, 5].into_iter();
    let refilled = no_wedge(Duration::from_secs(5), Duration::from_secs(5), gap, || {
        Ok(refill.next().unwrap_or(5))
    });
    assert!(refilled.unwrap_err().contains("refilled to 5"));

    // An empty answer that only arrives after the window is a late
    // drain, not a pass.
    let late = no_wedge(
        Duration::from_millis(10),
        Duration::from_millis(10),
        gap,
        || {
            std::thread::sleep(Duration::from_millis(30));
            Ok(0)
        },
    );
    assert!(late.unwrap_err().contains("drained only after"));
}

#[test]
fn state_bounded_counts_growth_only_and_names_it_over_the_bound() {
    assert_eq!(state_bounded(1_000, 1_000, 0), Ok(0));
    assert_eq!(state_bounded(1_000, 1_512, 512), Ok(512));
    // State that shrank, as when sessions closed, is no growth.
    assert_eq!(state_bounded(1_000, 400, 0), Ok(0));
    let over = state_bounded(1_000, 1_513, 512).unwrap_err();
    assert!(over.contains("grew 513 bytes"), "{over}");
    assert!(over.contains("1000 -> 1513"), "{over}");
}

#[test]
fn honest_throughput_compares_rates_not_counts() {
    let secs = Duration::from_secs;
    let solo = Throughput {
        ops: 1_000,
        window: secs(5),
    };
    // Same rate over a longer window keeps everything.
    let kept = honest_throughput_at_least(
        solo,
        Throughput {
            ops: 6_000,
            window: secs(30),
        },
        0.5,
    );
    assert!((kept.unwrap() - 1.0).abs() < 1e-9);
    // Half the rate passes at one half and fails above it.
    let half = Throughput {
        ops: 3_000,
        window: secs(30),
    };
    assert!(honest_throughput_at_least(solo, half, 0.5).is_ok());
    let low = honest_throughput_at_least(solo, half, 0.6).unwrap_err();
    assert!(low.contains("fell to 0.500"), "{low}");
    // A solo run that did nothing gives no baseline to compare with.
    let none = Throughput {
        ops: 0,
        window: secs(5),
    };
    assert!(
        honest_throughput_at_least(none, half, 0.5)
            .unwrap_err()
            .contains("solo run completed nothing")
    );
    let empty = Throughput {
        ops: 10,
        window: Duration::ZERO,
    };
    assert!(empty.per_sec() <= 0.0);
}

#[test]
fn a_target_is_loopback_only_when_every_address_is() {
    let local: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let local6: std::net::IpAddr = "::1".parse().unwrap();
    let lan: std::net::IpAddr = "192.168.1.20".parse().unwrap();
    assert_eq!(
        TargetLocation::of_addresses([local, local6]),
        TargetLocation::Loopback
    );
    assert_eq!(
        TargetLocation::of_addresses([local, lan]),
        TargetLocation::Remote
    );
    // No address is no proof of loopback.
    assert_eq!(TargetLocation::of_addresses([]), TargetLocation::Remote);
}

#[test]
fn an_adversarial_profile_refuses_a_remote_target_without_the_operator_flag() {
    let attack = Profile::adversarial("garbage", Modifier::Garbage, 128.0);
    let honest = Profile::honest("honest-s0");
    assert_eq!(
        guard_target(&attack, TargetLocation::Remote, false),
        Err(OpError::RemoteTargetRefused)
    );
    assert_eq!(guard_target(&attack, TargetLocation::Remote, true), Ok(()));
    assert_eq!(
        guard_target(&attack, TargetLocation::Loopback, false),
        Ok(())
    );
    // Honest measurement of a remote server needs no flag.
    assert_eq!(guard_target(&honest, TargetLocation::Remote, false), Ok(()));
}

/// A target that reports a remote location and must never be dialed.
struct RemoteTarget;

impl Target<()> for RemoteTarget {
    fn connect(&mut self, _seed: u64, _actor: &Actor) -> Result<(), OpError> {
        Err(OpError::Failed(
            "the guard must refuse before any connection".to_owned(),
        ))
    }

    fn location(&self) -> TargetLocation {
        TargetLocation::Remote
    }

    fn execute(&mut self, _session: &mut (), _: OpKind, _: &[u8]) -> Result<Duration, OpError> {
        unreachable!()
    }

    fn disconnect(&mut self, (): ()) -> Result<(), OpError> {
        unreachable!()
    }
}

#[test]
fn the_scheduler_applies_the_guard_before_connecting() {
    let mut attack = spec(11);
    attack.profile.modifier = Modifier::Churn;
    assert_eq!(
        common::loadgen::run(&mut RemoteTarget, &attack),
        Err(OpError::RemoteTargetRefused)
    );
}
