//! Avian replay from the same bounded steering trace as the Rapier experiment.
//!
//! Pure native Rust physics replay over the checked-in `FLOCK1` trace; invokes
//! no Wasm guest ABI exports (see `../../roc-web-wasm/ABI.md` for ABI v1).
use avian2d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};
use std::{collections::BTreeSet, time::Duration};

const POLICY: &str = include_str!("../../flock-roc/migration.flock");
const DT: Duration = Duration::from_nanos(16_666_667);
const PAUSE: usize = 160;
const END: usize = PAUSE + 100;
const WAKE: usize = 220;
const SLEEPER: u8 = 30;
const SLIDER: u8 = 40;
const RULES: &str = "avian2d-0.7.0/stack-v1/seed-7";

#[derive(Component)]
struct Id(u8);

#[derive(Resource)]
struct Tape {
    wind: Vec<[i32; 2]>,
    next: usize,
}

impl Tape {
    fn parse(text: &str) -> Result<Self, &'static str> {
        let mut wind = Vec::with_capacity(256);
        for (tick, line) in text.lines().enumerate() {
            let mut fields = line.split_ascii_whitespace();
            if tick >= 256 || fields.next() != Some("FLOCK1") {
                return Err("unexpected policy length or version");
            }
            let mut values = [0_i32; 6];
            for value in &mut values {
                *value = fields
                    .next()
                    .ok_or("short row")?
                    .parse()
                    .map_err(|_| "bad integer")?;
            }
            let [index, a, b, c, x, y] = values;
            if index != tick as i32
                || fields.next().is_some()
                || ![a, b, c].iter().all(|v| (0..=16).contains(v))
                || ![x, y].iter().all(|v| (-8..=8).contains(v))
            {
                return Err("invalid policy row");
            }
            wind.push([x, y]);
        }
        if wind.len() != 256 {
            return Err("short policy");
        }
        Ok(Self { wind, next: 0 })
    }
}

// The last four ticks coast. The policy has no implicit repeat.
fn drive(mut tape: ResMut<Tape>, mut bodies: Query<(&Id, Forces)>) {
    if let Some(&[x, y]) = tape.wind.get(tape.next) {
        let wind = Vec2::new(x as f32, y as f32);
        for (id, mut body) in &mut bodies {
            let scale = match id.0 {
                SLEEPER if tape.next == WAKE => 2.0,
                SLIDER => 18.0, // 16 + seed 7 modulo 5
                _ => continue,
            };
            body.apply_linear_impulse(wind * scale);
        }
    }
    tape.next += 1;
}

fn scene() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, PhysicsPlugins::default()))
        .insert_resource(Time::<Fixed>::from_duration(DT))
        .insert_resource(TimeUpdateStrategy::ManualDuration(DT))
        .insert_resource(Gravity(Vec2::new(0.0, -9.81)))
        .insert_resource(Tape::parse(POLICY).expect("checked-in FLOCK1 trace"))
        .add_systems(
            FixedPostUpdate,
            drive
                .after(PhysicsSystems::Prepare)
                .before(PhysicsSystems::StepSimulation),
        );

    // Full widths and heights in metres. Spawn order and IDs are stable.
    for (id, x, y, w, h) in [
        (1, 0.0, -4.0, 40.0, 1.0),
        (2, 0.0, -0.5, 0.2, 1.0),
        (3, 0.0, 0.5, 0.2, 1.0),
        (20, -6.0, -3.0, 1.0, 1.0),
        (21, -6.0, -2.0, 1.0, 1.0),
        (22, -6.0, -1.0, 1.0, 1.0),
        (SLEEPER, 10.0, -2.9, 1.0, 1.0),
        (SLIDER, 4.0, 0.0, 0.7, 2.2),
    ] {
        let mut entity = app.world_mut().spawn((
            Id(id),
            if id < 20 {
                RigidBody::Static
            } else {
                RigidBody::Dynamic
            },
            Collider::rectangle(w, h),
            Friction::new(match id {
                1 => 0.5,
                SLIDER => 0.7,
                _ => 0.8,
            }),
            Transform::from_xyz(x, y, 0.0),
        ));
        if id == SLIDER {
            entity.insert((SleepingDisabled, SweptCcd::default()));
        }
    }
    app.finish();
    // First update initializes Bevy's real-time clock at elapsed zero.
    app.update();
    assert_eq!(app.world().resource::<Tape>().next, 0);
    app
}

// Record bits, not formatted floats. Entity allocation order is not part of the API.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fact {
    Contact(u8, u8),
    Sleeping(u8),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Frame {
    bodies: Vec<(u8, [u32; 6])>,
    facts: BTreeSet<Fact>,
}

fn step(app: &mut App, tick: usize) -> Frame {
    app.update();
    let world = app.world_mut();
    assert_eq!(world.resource::<Tape>().next, tick + 1);
    let mut frame = Frame::default();
    let mut query = world.query::<(
        &Id,
        &Position,
        &Rotation,
        &LinearVelocity,
        &AngularVelocity,
        Has<Sleeping>,
    )>();
    for (id, position, angle, velocity, spin, asleep) in query.iter(world) {
        if id.0 < 20 {
            continue;
        }
        let values = [
            position.0.x,
            position.0.y,
            angle.as_radians(),
            velocity.0.x,
            velocity.0.y,
            spin.0,
        ];
        assert!(
            values.iter().all(|x| x.is_finite()),
            "non-finite body at {tick}"
        );
        frame.bodies.push((id.0, values.map(f32::to_bits)));
        if asleep {
            frame.facts.insert(Fact::Sleeping(id.0));
        }
    }
    frame.bodies.sort_unstable();
    assert_eq!(frame.bodies.len(), 5);
    let graph = world.resource::<ContactGraph>();
    for pair in graph
        .iter_active_touching()
        .chain(graph.iter_sleeping_touching())
    {
        let a = world.get::<Id>(pair.collider1).unwrap().0;
        let b = world.get::<Id>(pair.collider2).unwrap().0;
        frame.facts.insert(Fact::Contact(a.min(b), a.max(b)));
    }
    frame
}

#[derive(Debug, PartialEq, Eq)]
struct Record {
    frame: Frame,
    // True means a contact started or a body went to sleep.
    events: Vec<(bool, Fact)>,
}

fn advance(app: &mut App, start: usize, end: usize, previous: &Frame) -> Vec<Record> {
    let mut facts = previous.facts.clone();
    (start..end)
        .map(|tick| {
            let frame = step(app, tick);
            let events = frame
                .facts
                .symmetric_difference(&facts)
                .map(|fact| (frame.facts.contains(fact), fact.clone()))
                .collect();
            facts.clone_from(&frame.facts);
            Record { frame, events }
        })
        .collect()
}

/// Named physical measurements for the fixed FLOCK1 fixture. These are not a
/// portable solver state or a claim of cross-engine equivalence.
#[derive(Clone, Debug, PartialEq)]
pub struct ComparisonMetrics {
    pub finite_state: bool,
    pub max_normalized_resting_penetration: f32,
    pub contact_start_count: usize,
    pub contact_stop_count: usize,
    pub sleep_event_count: usize,
    pub wake_event_count: usize,
    pub peak_projectile_speed: f32,
    pub dual_wall_contact_ticks: usize,
}

// Reconstruct hidden solver caches from the fixed input prefix. Historical
// transitions are intentionally suppressed while a new replica catches up.
struct Checkpoint {
    rules: &'static str,
    next: usize,
    last: Frame,
}

fn resume(receipt: &Checkpoint) -> Result<App, &'static str> {
    if receipt.rules != RULES || !(1..END).contains(&receipt.next) {
        return Err("incompatible rules or cursor");
    }
    let mut replica = scene();
    let mut last = Frame::default();
    for tick in 0..receipt.next {
        last = step(&mut replica, tick);
    }
    if last != receipt.last {
        return Err("receipt mismatch");
    }
    Ok(replica)
}

/// Run the fixed scene, verify an independent replay, and return physical measurements.
pub fn comparison_metrics() -> ComparisonMetrics {
    let mut primary = scene();
    let reference = advance(&mut primary, 0, END, &Frame::default());
    let mut prior = scene();
    let prefix = advance(&mut prior, 0, PAUSE, &Frame::default());
    let receipt = Checkpoint {
        rules: RULES,
        next: PAUSE,
        last: prefix.last().unwrap().frame.clone(),
    };
    drop(prior);
    let mut successor = resume(&receipt).expect("valid checkpoint");
    let suffix = advance(&mut successor, PAUSE, END, &receipt.last);
    for (offset, observed) in suffix.iter().enumerate() {
        let tick = PAUSE + offset;
        assert_eq!(observed, &reference[tick], "diverged at tick {tick}");
    }

    let mut starts = 0;
    let mut dual_wall = 0;
    let mut peak_speed = 0.0_f32;
    let mut penetration = 0.0_f32;
    for (tick, record) in reference.iter().enumerate() {
        for (began, fact) in &record.events {
            if *began && matches!(fact, Fact::Contact(..)) {
                starts += 1;
            }
        }
        if [2, 3]
            .iter()
            .all(|id| record.frame.facts.contains(&Fact::Contact(*id, SLIDER)))
        {
            dual_wall += 1;
        }
        for (id, bits) in &record.frame.bodies {
            let [_, y, _, vx, vy, _] = bits.map(f32::from_bits);
            if *id == SLIDER {
                peak_speed = peak_speed.max(vx.hypot(vy));
            }
            if *id == SLEEPER && tick < WAKE {
                // Axis-aligned unit block on a floor whose top is y = -3.5.
                penetration = penetration.max(-3.0 - y);
            }
        }
    }
    assert!(peak_speed > 20.0 && starts >= 4 && penetration < 0.1);
    assert!(
        reference[WAKE - 1]
            .frame
            .facts
            .contains(&Fact::Sleeping(SLEEPER))
    );
    assert!(
        reference[WAKE..=WAKE + 1]
            .iter()
            .any(|r| { r.events.contains(&(false, Fact::Sleeping(SLEEPER))) })
    );

    let mut contact_stops = 0;
    let mut sleep_events = 0;
    let mut wake_events = 0;
    for record in &reference {
        for (began, fact) in &record.events {
            match (began, fact) {
                (false, Fact::Contact(..)) => contact_stops += 1,
                (true, Fact::Sleeping(_)) => sleep_events += 1,
                (false, Fact::Sleeping(_)) => wake_events += 1,
                _ => {}
            }
        }
    }
    ComparisonMetrics {
        finite_state: true, // `step` rejects every non-finite body state.
        max_normalized_resting_penetration: penetration,
        contact_start_count: starts,
        contact_stop_count: contact_stops,
        sleep_event_count: sleep_events,
        wake_event_count: wake_events,
        peak_projectile_speed: peak_speed,
        dual_wall_contact_ticks: dual_wall,
    }
}

/// Backwards-compatible assertion-only entry point used by the example binary.
pub fn verify() {
    let _ = comparison_metrics();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_suffix_including_contacts_and_events() {
        verify();
    }

    #[test]
    fn wake_boundary_receipts_replay_each_avian_suffix_tick() {
        let mut live = scene();
        let reference = advance(&mut live, 0, END, &Frame::default());
        let wake = (false, Fact::Sleeping(SLEEPER));
        assert!(
            reference[WAKE - 1]
                .frame
                .facts
                .contains(&Fact::Sleeping(SLEEPER))
        );
        assert!(
            reference[WAKE..=WAKE + 1]
                .iter()
                .any(|r| r.events.contains(&wake))
        );
        drop(live);

        // next is the first unconsumed input, not the previous frame's index.
        for cut in [WAKE - 1, WAKE, WAKE + 1] {
            let mut writer = scene();
            let prefix = advance(&mut writer, 0, cut, &Frame::default());
            let receipt = Checkpoint {
                rules: RULES,
                next: cut,
                last: prefix.last().unwrap().frame.clone(),
            };
            assert_eq!(receipt.last, reference[cut - 1].frame);
            drop(writer);
            let mut reader = resume(&receipt).expect("valid independent receipt");
            assert_eq!(reader.world().resource::<Tape>().next, cut);
            let suffix = advance(&mut reader, cut, END, &receipt.last);
            assert_eq!(suffix.len(), END - cut);
            for (offset, row) in suffix.iter().enumerate() {
                let tick = cut + offset;
                assert_eq!(
                    row, &reference[tick],
                    "Avian replay drift after cut {cut}, tick {tick}"
                );
            }
            assert_eq!(reader.world().resource::<Tape>().next, END);
            eprintln!("AVIAN_WAKE_SUFFIX_OK cut={cut} ticks={}", suffix.len());
        }
    }

    #[test]
    fn refuse_incompatible_receipts_and_divergent_state() {
        let mut receipt = Checkpoint {
            rules: "different",
            next: 1,
            last: Frame::default(),
        };
        assert!(resume(&receipt).is_err());
        receipt.rules = RULES;
        assert!(matches!(resume(&receipt), Err("receipt mismatch")));
        receipt.next = END + 1;
        assert!(resume(&receipt).is_err());
    }

    #[test]
    fn reject_invalid_tape_before_starting() {
        assert!(Tape::parse(&POLICY.replacen("FLOCK1 0", "FLOCK1 1", 1)).is_err());
        assert!(Tape::parse(&POLICY.replacen("-8 0", "-9 0", 1)).is_err());
        assert!(Tape::parse("FLOCK1 0 0 8 16 -8 0").is_err());
        assert!(Tape::parse(&format!("{POLICY}FLOCK1 256 0 0 0 0 0")).is_err());
    }
}
