//! Fenced reference-aware graph garbage collection (slice
//! A-GRAPH-9130-02, issue #10253; design part A §9, statements S5.48
//! and S5.53).
//!
//! Oracle: **model** — interleaved reference creation, a stale GC
//! worker, a restart, and policy retention never remove
//! referenced/retained bytes; an old fence cannot delete after a
//! generation advance. The scripted tests state each interleaving
//! directly; the final test drives the index and an independent state
//! model through one deterministic pseudo-random interleaving and
//! requires the plan's collectable set to equal the model's after
//! every step.
//!
//! Physical deletion is disabled in this slice, so "removal" is
//! judged at the plan/execute boundary: an object is wrongly removed
//! iff a plan lists it collectable while the model says keep, or an
//! execution with a stale fence returns anything but
//! [`GcError::StaleFence`].
//!
//! The graph modules are not exported yet (slice 9110-09), so this
//! test includes `src/graph_gc.rs` by path, as with `graph_index`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/graph_gc.rs"]
#[allow(dead_code, unreachable_pub)]
mod graph_gc;

use std::collections::{BTreeMap, BTreeSet};

use graph_gc::{GcError, KeepReason, PlanAction, ReferenceIndex, RetentionPolicy};

fn obj(n: u8) -> [u8; 32] {
    [n; 32]
}

fn reff(n: u8) -> [u8; 32] {
    [n.wrapping_add(100); 32]
}

fn action_of(
    index: &ReferenceIndex,
    policy: &RetentionPolicy,
    tick: u64,
    object: [u8; 32],
) -> PlanAction {
    index
        .plan(policy, tick)
        .entries
        .iter()
        .find(|entry| entry.object == object)
        .map(|entry| entry.action)
        .expect("planned object")
}

#[test]
fn referenced_object_is_never_collectable() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    // Even with a zero-distance policy and a far-future tick, a live
    // reference keeps the object.
    assert_eq!(
        action_of(&index, &policy, 1_000_000, obj(1)),
        PlanAction::Keep(KeepReason::Referenced)
    );
    // And it cannot even enter the deletion phase.
    assert_eq!(
        index.tombstone(&obj(1), 0),
        Err(GcError::StillReferenced(obj(1)))
    );
}

#[test]
fn unreferenced_object_needs_the_full_tombstone_phase() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(2, 10);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    // No tombstone yet: pending, however old the plan's tick.
    assert_eq!(
        action_of(&index, &policy, 1_000, obj(1)),
        PlanAction::Keep(KeepReason::TombstonePending)
    );
    index.tombstone(&obj(1), 100).expect("tombstone");
    // Tombstone too young and too few generations past: pending.
    assert_eq!(
        action_of(&index, &policy, 105, obj(1)),
        PlanAction::Keep(KeepReason::TombstonePending)
    );
    // Age met, generation distance not: still pending. Two unrelated
    // mutations advance the index generation past the tombstone.
    index.add_reference(obj(2), reff(2), 10, 106);
    assert_eq!(
        action_of(&index, &policy, 200, obj(1)),
        PlanAction::Keep(KeepReason::TombstonePending)
    );
    index.add_reference(obj(3), reff(3), 10, 107);
    assert_eq!(action_of(&index, &policy, 200, obj(1)), PlanAction::Collect);
}

#[test]
fn fresh_reference_after_plan_stales_the_fence() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    index.tombstone(&obj(1), 0).expect("tombstone");
    let plan = index.plan(&policy, 0);
    assert_eq!(plan.collectable(), vec![obj(1)]);
    // The race the fence exists for: a fresh reference lands after
    // the plan. The plan's execution must refuse, and the object must
    // be planned as referenced from now on.
    index.add_reference(obj(1), reff(9), 10, 1);
    assert!(matches!(
        index.execute(&plan),
        Err(GcError::StaleFence { .. })
    ));
    assert_eq!(
        action_of(&index, &policy, 2, obj(1)),
        PlanAction::Keep(KeepReason::Referenced)
    );
}

#[test]
fn fresh_reference_clears_the_tombstone() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    index.tombstone(&obj(1), 0).expect("tombstone");
    index.add_reference(obj(1), reff(2), 10, 1);
    index.remove_reference(&obj(1), &reff(2));
    // The tombstone is gone: the object is back to pending, not
    // collectable, until a new tombstone starts a new phase.
    assert_eq!(
        action_of(&index, &policy, 100, obj(1)),
        PlanAction::Keep(KeepReason::TombstonePending)
    );
}

#[test]
fn stale_worker_cannot_execute_after_generation_advance() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    index.tombstone(&obj(1), 0).expect("tombstone");
    // Worker A plans. Worker B plans and its (attempted) execution
    // proves B's fence current — it reaches the physical-deletion
    // gate. Any later mutation voids A's identical-looking plan once
    // the fences differ; a new tombstone on another object is enough.
    let plan_a = index.plan(&policy, 0);
    let plan_b = index.plan(&policy, 0);
    assert_eq!(plan_a.fence, plan_b.fence);
    assert_eq!(
        index.execute(&plan_b),
        Err(GcError::PhysicalDeletionDisabled)
    );
    index.add_reference(obj(2), reff(2), 10, 1);
    index.remove_reference(&obj(2), &reff(2));
    index.tombstone(&obj(2), 1).expect("tombstone");
    assert!(matches!(
        index.execute(&plan_a),
        Err(GcError::StaleFence { .. })
    ));
}

#[test]
fn restart_preserves_fences_and_tombstones() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    index.tombstone(&obj(1), 0).expect("tombstone");
    let plan = index.plan(&policy, 0);
    // A restart reloads the persisted index: same generations, same
    // tombstone, so the pre-restart plan's fence is still current —
    // it reaches the physical-deletion gate, not the stale gate.
    let mut restarted = index.clone();
    assert_eq!(restarted.fence(), index.fence());
    assert_eq!(restarted.plan(&policy, 0).collectable(), vec![obj(1)]);
    assert_eq!(
        restarted.execute(&plan),
        Err(GcError::PhysicalDeletionDisabled)
    );
    // And a mutation after the restart voids the old plan as usual.
    restarted.add_reference(obj(1), reff(7), 10, 1);
    assert!(matches!(
        restarted.execute(&plan),
        Err(GcError::StaleFence { .. })
    ));
}

#[test]
fn retention_pin_keeps_object_until_it_expires() {
    let mut index = ReferenceIndex::new();
    let policy = RetentionPolicy::new(0, 0);
    index.add_reference(obj(1), reff(1), 10, 0);
    index.remove_reference(&obj(1), &reff(1));
    index.tombstone(&obj(1), 0).expect("tombstone");
    assert!(index.retain_until(&obj(1), 51));
    assert_eq!(
        action_of(&index, &policy, 50, obj(1)),
        PlanAction::Keep(KeepReason::RetainedByPolicy)
    );
    // At the pin's expiry tick, the completed tombstone phase
    // governs again.
    assert_eq!(action_of(&index, &policy, 51, obj(1)), PlanAction::Collect);
}

/// The independent state model: the same rules stated from the issue
/// text, sharing no code with the index.
#[derive(Default)]
struct Model {
    refs: BTreeMap<u8, BTreeSet<u8>>,
    retained_until: BTreeMap<u8, u64>,
    tombstone: BTreeMap<u8, (u64, u64)>, // (index generation, tick)
    index_generation: u64,
    deletion_generation: u64,
}

impl Model {
    fn add_reference(&mut self, object: u8, reference: u8) {
        self.refs.entry(object).or_default().insert(reference);
        self.tombstone.remove(&object);
        self.index_generation += 1;
    }

    fn remove_reference(&mut self, object: u8, reference: u8) {
        if self
            .refs
            .get_mut(&object)
            .is_some_and(|set| set.remove(&reference))
        {
            self.index_generation += 1;
        }
    }

    fn retain_until(&mut self, object: u8, tick: u64) {
        if !self.refs.contains_key(&object) {
            return;
        }
        let entry = self.retained_until.entry(object).or_insert(0);
        if tick > *entry {
            *entry = tick;
            self.index_generation += 1;
        }
    }

    fn tombstone(&mut self, object: u8, tick: u64) {
        if !self.refs.contains_key(&object) {
            return;
        }
        if self.refs.get(&object).is_some_and(|set| !set.is_empty()) {
            return;
        }
        if !self.tombstone.contains_key(&object) {
            self.deletion_generation += 1;
            self.index_generation += 1;
            self.tombstone.insert(object, (self.index_generation, tick));
        }
    }

    fn collectable(&self, policy: &RetentionPolicy, tick: u64) -> BTreeSet<u8> {
        let mut out = BTreeSet::new();
        for (object, refs) in &self.refs {
            if !refs.is_empty() {
                continue;
            }
            if self
                .retained_until
                .get(object)
                .is_some_and(|until| *until > tick)
            {
                continue;
            }
            if let Some((generation, marked_at)) = self.tombstone.get(object) {
                let generations_past = self.index_generation.saturating_sub(*generation);
                let age = tick.saturating_sub(*marked_at);
                if generations_past >= policy.min_generations_past_tombstone
                    && age >= policy.min_tombstone_age_ticks
                {
                    out.insert(*object);
                }
            }
        }
        out
    }
}

#[test]
fn model_interleaving_matches_oracle() {
    let policy = RetentionPolicy::new(1, 5);
    let mut index = ReferenceIndex::new();
    let mut model = Model::default();
    // Deterministic LCG; no external randomness.
    let mut state: u64 = 0x0322_0A9D_1025_3;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as u32
    };
    let mut tick: u64 = 0;
    for step in 0..400 {
        let object = (next() % 6) as u8;
        let reference = (next() % 4) as u8;
        match next() % 5 {
            0 => {
                index.add_reference(obj(object), reff(reference), 10, tick);
                model.add_reference(object, reference);
            }
            1 => {
                index.remove_reference(&obj(object), &reff(reference));
                model.remove_reference(object, reference);
            }
            2 => {
                let until = tick + u64::from(next() % 20);
                index.retain_until(&obj(object), until);
                model.retain_until(object, until);
            }
            3 => {
                let _ = index.tombstone(&obj(object), tick);
                model.tombstone(object, tick);
            }
            _ => {
                tick += u64::from(next() % 7);
            }
        }
        let planned: BTreeSet<u8> = index
            .plan(&policy, tick)
            .collectable()
            .iter()
            .map(|object| object[0])
            .collect();
        assert_eq!(
            planned,
            model.collectable(&policy, tick),
            "step {step}: plan disagrees with the model"
        );
        assert_eq!(
            index.fence().index_generation,
            model.index_generation,
            "step {step}: generation counters diverged"
        );
        assert_eq!(
            index.fence().deletion_generation,
            model.deletion_generation,
            "step {step}: deletion generations diverged"
        );
    }
}
