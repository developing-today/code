//! First independent physics slice for #22773.
//!
//! This standalone package consumes the shared FLOCK1 policy trace and maps
//! its wind fields to a bounded impulse tape. It pins a Rapier 2D stack,
//! simultaneous wall contacts, a CCD projectile, and a sleeping body. A
//! checkpoint is a same-build Rapier serialization plus the policy cursor and
//! application event state; it is not a durable or cross-version file format.
//!
//! Pure native Rust Rapier 2D replay library consuming `FLOCK1` policy traces;
//! invokes no Wasm guest ABI exports directly (see `../../roc-web-wasm/ABI.md`).

use std::collections::BTreeSet;

use rapier2d::prelude::{ColliderBuilder, PhysicsWorld, RigidBodyBuilder, Vector};
use serde::{Deserialize, Serialize};

pub const POLICY_TRACE: &str = include_str!("../../flock-roc/migration.flock");
pub const FIXED_DT: f32 = 1.0 / 60.0;
pub const CHECKPOINT_TICK: u32 = 160;
pub const REPLAY_TICKS: u32 = 100;
pub const TOTAL_TICKS: u32 = CHECKPOINT_TICK + REPLAY_TICKS;
pub const MAX_POLICY_WIND: i32 = 8;
pub const MAX_IMPULSE_COMPONENT: i32 = MAX_POLICY_WIND * 20;

/// Byte budget for the pinned, same-build replay fixture, not a general format guarantee.
const MAX_CHECKPOINT_BYTES: usize = 1024 * 1024;

const POLICY_IMPULSE_SCALE: i32 = 16;
const RESTING_BODY_WAKE_TICK: u32 = 220;
const FLOOR_ID: u32 = 1;
const WALL_LOWER_ID: u32 = 2;
const WALL_UPPER_ID: u32 = 3;
const STACK_BOTTOM_ID: u32 = 20;
const RESTING_BODY_ID: u32 = 30;
const PROJECTILE_ID: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PolicyRow {
    tick: u32,
    cohesion: i32,
    alignment: i32,
    separation: i32,
    wind_x: i32,
    wind_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ImpulseAction {
    tick: u32,
    body_id: u32,
    impulse_x: i32,
    impulse_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct ContactId(u32, u32);

impl ContactId {
    fn new(first: u32, second: u32) -> Self {
        if first <= second {
            Self(first, second)
        } else {
            Self(second, first)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    ContactStarted,
    ContactStopped,
    BodySlept,
    BodyWoke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationEvent {
    pub tick: u32,
    pub kind: EventKind,
    pub first: u32,
    pub second: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyState {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub angular_velocity: f32,
    pub sleeping: bool,
}

/// Named physical measurements for the fixed FLOCK1 fixture. This report is
/// deliberately not a solver-state interchange format.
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

/// Run the checked-in FLOCK1 trace with the pinned seed and measure physical
/// invariants independently of any other solver.
pub fn comparison_metrics() -> Result<ComparisonMetrics, String> {
    let mut replay = Replay::from_shared_policy(7)?;
    let mut finite_state = true;
    let mut max_normalized_resting_penetration = 0.0_f32;
    let mut dual_wall_contact_ticks = 0;
    let lower = ContactId::new(WALL_LOWER_ID, PROJECTILE_ID);
    let upper = ContactId::new(WALL_UPPER_ID, PROJECTILE_ID);
    for _ in 0..TOTAL_TICKS {
        replay.step()?;
        let states = replay.body_states();
        let contacts = active_contacts(&replay.world);
        if contacts.contains(&lower) && contacts.contains(&upper) {
            dual_wall_contact_ticks += 1;
        }
        finite_state &= states.iter().all(|body| {
            [
                body.x,
                body.y,
                body.rotation,
                body.velocity_x,
                body.velocity_y,
                body.angular_velocity,
            ]
            .iter()
            .all(|value| value.is_finite())
        });
        if replay.tick() < RESTING_BODY_WAKE_TICK {
            if let Some(resting) = states.iter().find(|body| body.id == RESTING_BODY_ID) {
                // A unit-height resting body sits on a floor whose top is y=-3.5.
                max_normalized_resting_penetration =
                    max_normalized_resting_penetration.max((-3.0 - resting.y).max(0.0));
            }
        }
    }
    let events = replay.application_events();
    let count = |kind| events.iter().filter(|event| event.kind == kind).count();
    Ok(ComparisonMetrics {
        finite_state,
        max_normalized_resting_penetration,
        contact_start_count: count(EventKind::ContactStarted),
        contact_stop_count: count(EventKind::ContactStopped),
        sleep_event_count: count(EventKind::BodySlept),
        wake_event_count: count(EventKind::BodyWoke),
        peak_projectile_speed: replay.peak_projectile_speed,
        dual_wall_contact_ticks,
    })
}

pub struct Replay {
    format_version: u16,
    world: PhysicsWorld,
    tick: u32,
    actions: Vec<ImpulseAction>,
    next_action: usize,
    application_events: Vec<ApplicationEvent>,
    previous_contacts: BTreeSet<ContactId>,
    previous_sleeping_bodies: BTreeSet<u32>,
    peak_projectile_speed: f32,
}

#[derive(Serialize)]
struct ReplayCheckpointRef<'a> {
    format_version: u16,
    world: &'a PhysicsWorld,
    tick: u32,
    actions: &'a [ImpulseAction],
    next_action: usize,
    application_events: &'a [ApplicationEvent],
    previous_contacts: &'a BTreeSet<ContactId>,
    previous_sleeping_bodies: &'a BTreeSet<u32>,
    peak_projectile_speed: f32,
}

#[derive(Deserialize)]
struct StoredReplayCheckpoint {
    format_version: u16,
    world: PhysicsWorld,
    tick: u32,
    actions: Vec<ImpulseAction>,
    next_action: usize,
    application_events: Vec<ApplicationEvent>,
    previous_contacts: BTreeSet<ContactId>,
    previous_sleeping_bodies: BTreeSet<u32>,
    peak_projectile_speed: f32,
}

impl Replay {
    pub fn from_shared_policy(seed: u64) -> Result<Self, String> {
        let rows = parse_flock1(POLICY_TRACE)?;
        let actions = impulse_tape(&rows, seed);
        validate_tape(&actions, rows.len() as u32)?;
        let world = scene();
        let previous_sleeping_bodies = sleeping_bodies(&world);
        Ok(Self {
            format_version: 1,
            world,
            tick: 0,
            actions,
            next_action: 0,
            application_events: Vec::new(),
            previous_contacts: BTreeSet::new(),
            previous_sleeping_bodies,
            peak_projectile_speed: 0.0,
        })
    }

    pub fn step(&mut self) -> Result<(), String> {
        if self.tick >= TOTAL_TICKS {
            return Err("replay exceeded its pinned tick count".into());
        }
        while self.next_action < self.actions.len()
            && self.actions[self.next_action].tick == self.tick
        {
            self.apply(self.actions[self.next_action])?;
            self.next_action += 1;
        }

        self.world.step();
        let projectile = body_by_id(&self.world, PROJECTILE_ID)
            .ok_or_else(|| "projectile disappeared from the world".to_string())?;
        let velocity = projectile.linvel();
        let speed = (velocity.x * velocity.x + velocity.y * velocity.y).sqrt();
        self.peak_projectile_speed = self.peak_projectile_speed.max(speed);
        self.record_application_events();
        self.tick += 1;
        Ok(())
    }

    pub fn run_to(&mut self, end_tick: u32) -> Result<(), String> {
        if end_tick < self.tick || end_tick > TOTAL_TICKS {
            return Err("requested replay tick is outside the pinned run".into());
        }
        while self.tick < end_tick {
            self.step()?;
        }
        Ok(())
    }

    pub fn checkpoint(&self) -> Result<Vec<u8>, String> {
        let bytes = bincode::serde::encode_to_vec(
            ReplayCheckpointRef {
                format_version: self.format_version,
                world: &self.world,
                tick: self.tick,
                actions: &self.actions,
                next_action: self.next_action,
                application_events: &self.application_events,
                previous_contacts: &self.previous_contacts,
                previous_sleeping_bodies: &self.previous_sleeping_bodies,
                peak_projectile_speed: self.peak_projectile_speed,
            },
            bincode::config::standard(),
        )
        .map_err(|error| format!("could not encode Rapier replay checkpoint: {error}"))?;
        check_checkpoint_size(&bytes)?;
        Ok(bytes)
    }

    pub fn resume(bytes: &[u8]) -> Result<Self, String> {
        check_checkpoint_size(bytes)?;
        let (checkpoint, consumed): (StoredReplayCheckpoint, usize) =
            bincode::serde::decode_from_slice(bytes, bincode::config::standard())
                .map_err(|error| format!("could not decode Rapier replay checkpoint: {error}"))?;
        if consumed != bytes.len() {
            return Err("Rapier replay checkpoint has trailing bytes".into());
        }
        if checkpoint.format_version != 1 || checkpoint.tick > TOTAL_TICKS {
            return Err("unsupported Rapier replay checkpoint version or tick".into());
        }
        validate_tape(&checkpoint.actions, TOTAL_TICKS)?;
        if checkpoint.next_action > checkpoint.actions.len() {
            return Err("Rapier replay checkpoint action cursor is out of bounds".into());
        }
        let (applied, pending) = checkpoint.actions.split_at(checkpoint.next_action);
        if applied.iter().any(|action| action.tick >= checkpoint.tick)
            || pending.iter().any(|action| action.tick < checkpoint.tick)
        {
            return Err("Rapier replay checkpoint action cursor disagrees with its tick".into());
        }
        Ok(Self {
            format_version: checkpoint.format_version,
            world: checkpoint.world,
            tick: checkpoint.tick,
            actions: checkpoint.actions,
            next_action: checkpoint.next_action,
            application_events: checkpoint.application_events,
            previous_contacts: checkpoint.previous_contacts,
            previous_sleeping_bodies: checkpoint.previous_sleeping_bodies,
            peak_projectile_speed: checkpoint.peak_projectile_speed,
        })
    }

    pub fn body_states(&self) -> Vec<BodyState> {
        let mut states: Vec<_> = self
            .world
            .bodies
            .iter()
            .map(|(_, body)| BodyState {
                id: body.user_data as u32,
                x: body.translation().x,
                y: body.translation().y,
                rotation: body.rotation().angle(),
                velocity_x: body.linvel().x,
                velocity_y: body.linvel().y,
                angular_velocity: body.angvel(),
                sleeping: body.is_sleeping(),
            })
            .collect();
        states.sort_by_key(|state| state.id);
        states
    }

    pub fn application_events(&self) -> &[ApplicationEvent] {
        &self.application_events
    }

    pub fn tick(&self) -> u32 {
        self.tick
    }

    fn apply(&mut self, action: ImpulseAction) -> Result<(), String> {
        let handle = self
            .world
            .bodies
            .iter()
            .find_map(|(handle, body)| (body.user_data as u32 == action.body_id).then_some(handle))
            .ok_or_else(|| format!("policy action names missing body {}", action.body_id))?;
        self.world.bodies.get_mut(handle).unwrap().apply_impulse(
            Vector::new(action.impulse_x as f32, action.impulse_y as f32),
            true,
        );
        Ok(())
    }

    fn record_application_events(&mut self) {
        let contacts = active_contacts(&self.world);
        for contact in contacts.difference(&self.previous_contacts) {
            self.application_events.push(ApplicationEvent {
                tick: self.tick,
                kind: EventKind::ContactStarted,
                first: contact.0,
                second: contact.1,
            });
        }
        for contact in self.previous_contacts.difference(&contacts) {
            self.application_events.push(ApplicationEvent {
                tick: self.tick,
                kind: EventKind::ContactStopped,
                first: contact.0,
                second: contact.1,
            });
        }
        self.previous_contacts = contacts;

        let sleeping = sleeping_bodies(&self.world);
        for id in sleeping.difference(&self.previous_sleeping_bodies) {
            self.application_events.push(ApplicationEvent {
                tick: self.tick,
                kind: EventKind::BodySlept,
                first: *id,
                second: 0,
            });
        }
        for id in self.previous_sleeping_bodies.difference(&sleeping) {
            self.application_events.push(ApplicationEvent {
                tick: self.tick,
                kind: EventKind::BodyWoke,
                first: *id,
                second: 0,
            });
        }
        self.previous_sleeping_bodies = sleeping;
    }
}

fn check_checkpoint_size(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_CHECKPOINT_BYTES {
        return Err("Rapier replay checkpoint exceeds 1 MiB".into());
    }
    Ok(())
}

fn parse_flock1(text: &str) -> Result<Vec<PolicyRow>, String> {
    let mut rows = Vec::new();
    for (line_index, line) in text.lines().enumerate() {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        if fields.len() != 7 || fields[0] != "FLOCK1" {
            return Err(format!("invalid FLOCK1 row {}", line_index + 1));
        }
        let parse = |index: usize| {
            fields[index]
                .parse::<i32>()
                .map_err(|_| format!("invalid FLOCK1 number at row {}", line_index + 1))
        };
        let tick = parse(1)?;
        let row = PolicyRow {
            tick: tick as u32,
            cohesion: parse(2)?,
            alignment: parse(3)?,
            separation: parse(4)?,
            wind_x: parse(5)?,
            wind_y: parse(6)?,
        };
        if tick < 0
            || tick as usize != line_index
            || !(0..=16).contains(&row.cohesion)
            || !(0..=16).contains(&row.alignment)
            || !(0..=16).contains(&row.separation)
            || !(-MAX_POLICY_WIND..=MAX_POLICY_WIND).contains(&row.wind_x)
            || !(-MAX_POLICY_WIND..=MAX_POLICY_WIND).contains(&row.wind_y)
        {
            return Err(format!("out-of-range FLOCK1 row {}", line_index + 1));
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return Err("FLOCK1 policy trace is empty".into());
    }
    Ok(rows)
}

fn impulse_tape(rows: &[PolicyRow], seed: u64) -> Vec<ImpulseAction> {
    let scale = POLICY_IMPULSE_SCALE + (seed % 5) as i32;
    let mut actions = Vec::new();
    for row in rows {
        if row.wind_x != 0 || row.wind_y != 0 {
            actions.push(ImpulseAction {
                tick: row.tick,
                body_id: PROJECTILE_ID,
                impulse_x: row.wind_x * scale,
                impulse_y: row.wind_y * scale,
            });
        }
        if row.tick == RESTING_BODY_WAKE_TICK {
            actions.push(ImpulseAction {
                tick: row.tick,
                body_id: RESTING_BODY_ID,
                impulse_x: row.wind_x * 2,
                impulse_y: row.wind_y * 2,
            });
        }
    }
    actions.sort_by_key(|action| (action.tick, action.body_id));
    actions
}

fn validate_tape(actions: &[ImpulseAction], tick_limit: u32) -> Result<(), String> {
    if actions.iter().any(|action| {
        action.tick >= tick_limit
            || action.impulse_x.unsigned_abs() > MAX_IMPULSE_COMPONENT as u32
            || action.impulse_y.unsigned_abs() > MAX_IMPULSE_COMPONENT as u32
    }) {
        return Err("policy impulse tape exceeds its tick or component bound".into());
    }
    if actions
        .windows(2)
        .any(|pair| (pair[0].tick, pair[0].body_id) > (pair[1].tick, pair[1].body_id))
    {
        return Err("policy impulse tape is not in canonical order".into());
    }
    Ok(())
}

fn scene() -> PhysicsWorld {
    let mut world = PhysicsWorld::new();
    world.gravity = Vector::new(0.0, -9.81);
    world.integration_parameters.dt = FIXED_DT;
    world.integration_parameters.length_unit = 1.0;
    world.integration_parameters.num_solver_iterations = 8;
    world.integration_parameters.num_internal_pgs_iterations = 1;
    world
        .integration_parameters
        .num_internal_stabilization_iterations = 1;
    world.integration_parameters.max_ccd_substeps = 1;

    world.insert_collider(
        ColliderBuilder::cuboid(20.0, 0.5)
            .translation(Vector::new(0.0, -4.0))
            .user_data(FLOOR_ID as u128),
        None,
    );
    world.insert_collider(
        ColliderBuilder::cuboid(0.1, 0.5)
            .translation(Vector::new(0.0, -0.5))
            .friction(0.8)
            .user_data(WALL_LOWER_ID as u128),
        None,
    );
    world.insert_collider(
        ColliderBuilder::cuboid(0.1, 0.5)
            .translation(Vector::new(0.0, 0.5))
            .friction(0.8)
            .user_data(WALL_UPPER_ID as u128),
        None,
    );

    for index in 0..3 {
        let id = STACK_BOTTOM_ID + index;
        let y = -3.0 + index as f32;
        world.insert(
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(-6.0, y))
                .can_sleep(true)
                .user_data(id as u128),
            ColliderBuilder::cuboid(0.5, 0.5)
                .friction(0.8)
                .restitution(0.0)
                .user_data(id as u128),
        );
    }

    world.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(10.0, -2.9))
            .can_sleep(true)
            .user_data(RESTING_BODY_ID as u128),
        ColliderBuilder::cuboid(0.5, 0.5)
            .friction(0.8)
            .restitution(0.0)
            .user_data(RESTING_BODY_ID as u128),
    );
    world.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(4.0, 0.0))
            .can_sleep(false)
            .ccd_enabled(true)
            .user_data(PROJECTILE_ID as u128),
        ColliderBuilder::cuboid(0.35, 1.1)
            .friction(0.7)
            .restitution(0.0)
            .user_data(PROJECTILE_ID as u128),
    );
    world
}

fn active_contacts(world: &PhysicsWorld) -> BTreeSet<ContactId> {
    world
        .narrow_phase
        .contact_pairs()
        .filter(|pair| pair.has_any_active_contact())
        .map(|pair| {
            ContactId::new(
                world.colliders[pair.collider1].user_data as u32,
                world.colliders[pair.collider2].user_data as u32,
            )
        })
        .collect()
}

fn sleeping_bodies(world: &PhysicsWorld) -> BTreeSet<u32> {
    world
        .bodies
        .iter()
        .filter_map(|(_, body)| body.is_sleeping().then_some(body.user_data as u32))
        .collect()
}

fn body_by_id(world: &PhysicsWorld, id: u32) -> Option<&rapier2d::dynamics::RigidBody> {
    world
        .bodies
        .iter()
        .find_map(|(_, body)| (body.user_data as u32 == id).then_some(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::prelude::*;

    #[test]
    fn shared_policy_tape_is_canonical_and_bounded() {
        let rows = parse_flock1(POLICY_TRACE).unwrap();
        assert_eq!(rows.len(), 256);
        let actions = impulse_tape(&rows, 7);
        validate_tape(&actions, TOTAL_TICKS).unwrap();
        assert!(actions.iter().any(|action| {
            action.tick == 0 && action.body_id == PROJECTILE_ID && action.impulse_x.abs() > 100
        }));
        assert!(actions.iter().any(|action| {
            action.tick == RESTING_BODY_WAKE_TICK && action.body_id == RESTING_BODY_ID
        }));
    }

    proptest! {
        #[test]
        fn policy_tapes_stay_sorted_and_bounded_for_every_seed(seed in any::<u64>()) {
            let rows = parse_flock1(POLICY_TRACE).unwrap();
            let actions = impulse_tape(&rows, seed);
            prop_assert!(validate_tape(&actions, TOTAL_TICKS).is_ok());
            let all_components_bounded = actions.iter().all(|action| {
                action.impulse_x.unsigned_abs() <= MAX_IMPULSE_COMPONENT as u32
                    && action.impulse_y.unsigned_abs() <= MAX_IMPULSE_COMPONENT as u32
            });
            prop_assert!(all_components_bounded, "generated impulse component exceeded its bound");
        }
    }

    #[test]
    fn malformed_or_unsafe_shared_policy_is_refused() {
        for invalid in [
            "",
            "FLOCK2 0 0 0 0 0 0",
            "FLOCK1 1 0 0 0 0 0",
            "FLOCK1 0 17 0 0 0 0",
            "FLOCK1 0 0 0 0 9 0",
            "FLOCK1 0 0 0 0 0 0 extra",
        ] {
            assert!(parse_flock1(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn checkpoint_budget_accepts_pinned_replay_and_refuses_oversized_input() -> Result<(), String> {
        let mut replay = Replay::from_shared_policy(13)?;
        for tick in [0, CHECKPOINT_TICK, RESTING_BODY_WAKE_TICK, TOTAL_TICKS] {
            replay.run_to(tick)?;
            let bytes = replay.checkpoint()?;
            assert!(bytes.len() <= MAX_CHECKPOINT_BYTES);
            assert_eq!(Replay::resume(&bytes)?.tick(), tick);
            println!("checkpoint tick {tick}: {} bytes", bytes.len());
        }
        let oversized = vec![0; MAX_CHECKPOINT_BYTES + 1];
        assert_eq!(
            Replay::resume(&oversized).err().as_deref(),
            Some("Rapier replay checkpoint exceeds 1 MiB"),
        );
        Ok(())
    }

    #[test]
    fn resume_around_wake_impulse_matches_every_suffix_tick() {
        // Test the action cursor on both sides of the same scheduled impulse.
        // A final-only check can miss a transient duplicate contact or sleep event.
        let cuts = [
            RESTING_BODY_WAKE_TICK - 1,
            RESTING_BODY_WAKE_TICK,
            RESTING_BODY_WAKE_TICK + 1,
        ];
        let mut uninterrupted = Replay::from_shared_policy(7).unwrap();
        let mut timeline = vec![(uninterrupted.body_states(), Vec::new())];
        for _ in 0..TOTAL_TICKS {
            uninterrupted.step().unwrap();
            timeline.push((
                uninterrupted.body_states(),
                uninterrupted.application_events().to_vec(),
            ));
        }
        assert!(uninterrupted.application_events().iter().any(|event| {
            event.kind == EventKind::BodyWoke
                && event.first == RESTING_BODY_ID
                && event.tick == RESTING_BODY_WAKE_TICK
        }));

        for cut in cuts {
            let mut source = Replay::from_shared_policy(7).unwrap();
            source.run_to(cut).unwrap();
            let checkpoint = source.checkpoint().unwrap();
            drop(source);
            let mut resumed = Replay::resume(&checkpoint).unwrap();
            for tick in cut..=TOTAL_TICKS {
                let (bodies, events) = &timeline[tick as usize];
                assert_eq!(
                    &resumed.body_states(),
                    bodies,
                    "body drift after cut {cut}, tick {tick}"
                );
                assert_eq!(
                    resumed.application_events(),
                    events.as_slice(),
                    "contact or sleep drift after cut {cut}, tick {tick}"
                );
                assert_eq!(resumed.tick(), tick);
                if tick < TOTAL_TICKS {
                    resumed.step().unwrap();
                }
            }
            assert_eq!(
                resumed.checkpoint().unwrap(),
                uninterrupted.checkpoint().unwrap()
            );
            eprintln!(
                "RAPIER_SUFFIX_CUT_OK cut={cut} compared_ticks={}",
                TOTAL_TICKS - cut + 1
            );
        }
    }

    #[test]
    fn checkpoint_resume_matches_uninterrupted_state_contacts_and_events() {
        // Oracle: an uninterrupted execution of the same Rapier build and
        // policy tape is the reference for body state, active contacts,
        // sleep/wake transitions, and derived application events.
        let mut uninterrupted = Replay::from_shared_policy(7).unwrap();
        let mut paused = Replay::from_shared_policy(7).unwrap();
        paused.run_to(CHECKPOINT_TICK).unwrap();
        assert!(paused.peak_projectile_speed > 20.0);

        let checkpoint = paused.checkpoint().unwrap();
        let mut resumed = Replay::resume(&checkpoint).unwrap();
        resumed.run_to(TOTAL_TICKS).unwrap();
        uninterrupted.run_to(TOTAL_TICKS).unwrap();

        assert_eq!(resumed.body_states(), uninterrupted.body_states());
        assert_eq!(resumed.application_events, uninterrupted.application_events);
        assert_eq!(resumed.tick, uninterrupted.tick);
        let resumed_world =
            bincode::serde::encode_to_vec(&resumed.world, bincode::config::standard()).unwrap();
        let uninterrupted_world =
            bincode::serde::encode_to_vec(&uninterrupted.world, bincode::config::standard())
                .unwrap();
        assert_eq!(resumed_world, uninterrupted_world);

        let simultaneous_wall_contact_tick = |events: &[ApplicationEvent]| {
            let lower = ContactId::new(WALL_LOWER_ID, PROJECTILE_ID);
            let upper = ContactId::new(WALL_UPPER_ID, PROJECTILE_ID);
            events.iter().any(|lower_event| {
                lower_event.kind == EventKind::ContactStarted
                    && lower_event.first == lower.0
                    && lower_event.second == lower.1
                    && events.iter().any(|upper_event| {
                        upper_event.tick == lower_event.tick
                            && upper_event.kind == EventKind::ContactStarted
                            && upper_event.first == upper.0
                            && upper_event.second == upper.1
                    })
            })
        };
        assert!(simultaneous_wall_contact_tick(
            &uninterrupted.application_events
        ));
        assert!(
            uninterrupted.application_events.iter().any(|event| {
                event.kind == EventKind::BodySlept && event.first == RESTING_BODY_ID
            })
        );
        assert!(uninterrupted.application_events.iter().any(|event| {
            event.kind == EventKind::BodyWoke
                && event.first == RESTING_BODY_ID
                && event.tick == RESTING_BODY_WAKE_TICK
        }));
    }
}
