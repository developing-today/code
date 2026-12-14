//! Authoritative reference-generation fence (slice C9137-01, issue
//! #10156; design part C §"#9137 GC (S2.14–S2.15, S2.19)").
//!
//! Oracle: **model** — a reference commit or the tombstone fence
//! wins atomically; an ordinary put after tombstone is rejected
//! absent explicit resurrection; `g+1` uses a new never-reused
//! physical key; a delayed plain delete of `g` leaves `g+1`
//! retrievable; absent fence/non-reuse proof, deletion is disabled.
//! The scripted tests state each clause directly; the final test
//! drives the authority and an independent finite reference-store /
//! physical-generation-key model (with an injected delayed deleter)
//! through one deterministic pseudo-random interleaving and requires
//! agreement after every step. No R2 conditional delete is assumed:
//! deletes are ordinary, addressed by the captured key alone.
//!
//! The module is declared at the id-store crate root (#18209); the
//! facade re-exports are slice 9110-09's. This test includes
//! `src/reference_generation.rs` by path, as with `graph_gc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

#[path = "../src/reference_generation.rs"]
#[allow(dead_code, unreachable_pub)]
mod reference_generation;

use reference_generation::{
    CanonicalId, Generation, GenerationAuthority, GenerationError, GenerationPhase, PhysicalKey,
};
use std::collections::{BTreeMap, BTreeSet};

fn content(n: u8) -> CanonicalId {
    let mut content_id = [0u8; 32];
    content_id[0] = n;
    let mut payload_id = [0u8; 32];
    payload_id[0] = 128 + n;
    CanonicalId {
        content_id,
        payload_id,
    }
}

fn id(n: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = n;
    out
}

fn proven_authority() -> GenerationAuthority {
    let mut authority = GenerationAuthority::new();
    authority.attest_fence_proven();
    authority.attest_non_reuse_proven();
    authority
}

#[test]
fn reference_commit_and_fence_win_atomically() {
    let c = content(1);
    let mut authority = proven_authority();
    authority.register(c).unwrap();

    // An open intent blocks the fence: the writer is mid-commit and
    // the fence must not race it.
    authority.open_intent(&c, id(1)).unwrap();
    assert_eq!(
        authority.fence_tombstone(&c, 10),
        Err(GenerationError::IntentsPending(c.content_id))
    );

    // The intent commits first; now the reference blocks the fence.
    authority.commit_intent(&c, &id(1), id(2)).unwrap();
    assert_eq!(
        authority.fence_tombstone(&c, 10),
        Err(GenerationError::StillReferenced(c.content_id))
    );

    // The reference goes away; the fence wins. After the fence, the
    // losing side — a late reference commit — rejects.
    assert!(authority.remove_reference(&c, &id(2)).unwrap());
    let fence = authority.fence_tombstone(&c, 10).unwrap();
    assert_eq!(fence.generation, 0);
    assert_eq!(
        authority.commit_reference(&c, id(3)),
        Err(GenerationError::Tombstoned { generation: 0 })
    );
    assert_eq!(
        authority.open_intent(&c, id(4)),
        Err(GenerationError::Tombstoned { generation: 0 })
    );
}

#[test]
fn valid_lease_blocks_the_fence_until_it_expires() {
    let c = content(2);
    let mut authority = proven_authority();
    authority.register(c).unwrap();
    authority.acquire_lease(&c, id(1), 50).unwrap();
    assert_eq!(
        authority.fence_tombstone(&c, 49),
        Err(GenerationError::LeasesActive(c.content_id))
    );
    // The lease is valid strictly before its expiry tick.
    assert!(authority.fence_tombstone(&c, 50).is_ok());
}

#[test]
fn ordinary_put_after_tombstone_rejects_absent_resurrection() {
    let c = content(3);
    let mut authority = proven_authority();
    let key = authority.register(c).unwrap();
    assert_eq!(authority.ordinary_put(&c).unwrap(), key);
    authority.fence_tombstone(&c, 5).unwrap();
    assert_eq!(
        authority.ordinary_put(&c),
        Err(GenerationError::Tombstoned { generation: 0 })
    );
}

#[test]
fn resurrection_allocates_a_new_never_reused_key() {
    let c = content(4);
    let mut authority = proven_authority();
    let key_g = authority.register(c).unwrap();
    authority.fence_tombstone(&c, 5).unwrap();

    // A failed pre-commit upload burns its generation: the orphan
    // key stays issued forever and the next resurrection allocates
    // the generation after it.
    let orphan_key = authority.begin_resurrection(&c).unwrap();
    assert_eq!(orphan_key.generation, 1);
    authority.abort_resurrection(&c).unwrap();
    assert!(!authority.key_retrievable(&orphan_key));

    let key_g2 = authority.begin_resurrection(&c).unwrap();
    assert_eq!(key_g2.generation, 2);
    assert_ne!(key_g2, key_g);
    assert_ne!(key_g2, orphan_key);
    assert_eq!(authority.commit_resurrection(&c).unwrap(), key_g2);

    // Canonical identity never changes across generations.
    assert_eq!(authority.canonical(&c.content_id), Some(c));
    assert_eq!(authority.current_generation(&c).unwrap(), 2);
    let issued = authority.issued_keys(&c).unwrap();
    assert_eq!(issued, vec![key_g, orphan_key, key_g2]);
    let unique: BTreeSet<_> = issued.iter().collect();
    assert_eq!(unique.len(), issued.len(), "no key is ever reused");
}

#[test]
fn delayed_plain_delete_of_g_leaves_g_plus_1_retrievable() {
    let c = content(5);
    let mut authority = proven_authority();
    let key_g = authority.register(c).unwrap();
    let fence_g = authority.fence_tombstone(&c, 5).unwrap();

    // Resurrection to g+1 under a distinct new key.
    let key_g1 = authority.begin_resurrection(&c).unwrap();
    authority.commit_resurrection(&c).unwrap();
    assert!(authority.is_retrievable(&c));
    assert_eq!(authority.current_key(&c).unwrap(), key_g1);

    // The delayed deleter arrives with g's captured fence and key.
    // It deletes exactly g's bytes; g+1 is not addressable by it.
    authority.delete_object(&key_g, &fence_g, 100, 10).unwrap();
    assert!(!authority.key_retrievable(&key_g));
    assert!(authority.key_retrievable(&key_g1));
    assert!(authority.is_retrievable(&c));
    assert_eq!(
        authority.phase(&c, 0).unwrap(),
        Some(GenerationPhase::Deleted)
    );
    assert_eq!(authority.phase(&c, 1).unwrap(), Some(GenerationPhase::Live));
}

#[test]
fn deletion_is_disabled_absent_fence_or_non_reuse_proof() {
    let c = content(6);
    // Neither proof attested.
    let mut authority = GenerationAuthority::new();
    let key = authority.register(c).unwrap();
    let fence = authority.fence_tombstone(&c, 5).unwrap();
    assert_eq!(
        authority.delete_object(&key, &fence, 100, 0),
        Err(GenerationError::DeletionDisabled)
    );
    // Only one proof attested: still disabled.
    authority.attest_fence_proven();
    assert_eq!(
        authority.delete_object(&key, &fence, 100, 0),
        Err(GenerationError::DeletionDisabled)
    );
    authority.attest_non_reuse_proven();
    assert!(authority.delete_object(&key, &fence, 100, 0).is_ok());
}

#[test]
fn delete_requires_the_captured_fence_key_and_grace() {
    let c = content(7);
    let mut authority = proven_authority();
    let key = authority.register(c).unwrap();
    let fence = authority.fence_tombstone(&c, 10).unwrap();

    // Grace not yet elapsed (fenced at 10, grace 10 → eligible 20).
    assert_eq!(
        authority.delete_object(&key, &fence, 19, 10),
        Err(GenerationError::GraceNotElapsed {
            generation: 0,
            eligible_at_tick: 20,
        })
    );
    // A fence for the wrong key is stale.
    let mut wrong_fence = fence;
    wrong_fence.key = PhysicalKey {
        content_id: c.content_id,
        generation: 9,
    };
    assert!(matches!(
        authority.delete_object(&key, &wrong_fence, 20, 10),
        Err(GenerationError::StaleFence { .. })
    ));
    // A live generation cannot be deleted at all.
    let c2 = content(8);
    let key2 = authority.register(c2).unwrap();
    let fake_fence = reference_generation::GenerationFence {
        content: c2,
        generation: 0,
        key: key2,
        fenced_at_tick: 0,
    };
    assert!(matches!(
        authority.delete_object(&key2, &fake_fence, 100, 0),
        Err(GenerationError::WrongPhase { .. })
    ));
    // The real delete still lands afterwards.
    assert!(authority.delete_object(&key, &fence, 20, 10).is_ok());
}

#[test]
fn restart_preserves_generations_keys_and_fences() {
    let c = content(9);
    let mut authority = proven_authority();
    let key_g = authority.register(c).unwrap();
    let fence = authority.fence_tombstone(&c, 7).unwrap();

    // A restart reloads the persisted state: the clone judges the
    // fence, the issued keys and the phases identically.
    let mut restarted = authority.clone();
    assert_eq!(restarted, authority);
    assert_eq!(restarted.issued_keys(&c).unwrap(), vec![key_g]);
    assert!(restarted.delete_object(&key_g, &fence, 50, 0).is_ok());
    assert_eq!(
        restarted.phase(&c, 0).unwrap(),
        Some(GenerationPhase::Deleted)
    );
}

/// The independent model: a small reference store + physical
/// generation-key state machine, written from the design text, not
/// from the module. It tracks phases per generation, the reference /
/// intent / lease blockers, the fences it issued, and which keys the
/// delayed deleter has removed.
#[derive(Debug, Default)]
struct Model {
    current: Generation,
    next: Generation,
    phases: BTreeMap<Generation, GenerationPhase>,
    keys: BTreeMap<Generation, PhysicalKey>,
    issued: Vec<PhysicalKey>,
    references: BTreeSet<u8>,
    intents: BTreeSet<u8>,
    lease_until: u64,
    fences: BTreeMap<Generation, reference_generation::GenerationFence>,
    pending: Option<Generation>,
}

impl Model {
    fn new(c: CanonicalId) -> Self {
        let key = PhysicalKey {
            content_id: c.content_id,
            generation: 0,
        };
        let mut phases = BTreeMap::new();
        phases.insert(0, GenerationPhase::Live);
        let mut keys = BTreeMap::new();
        keys.insert(0, key);
        Self {
            current: 0,
            next: 1,
            phases,
            keys,
            issued: vec![key],
            ..Self::default()
        }
    }

    fn live(&self) -> bool {
        self.phases[&self.current] == GenerationPhase::Live
    }

    fn retrievable(&self, key: &PhysicalKey) -> bool {
        self.keys.get(&key.generation).is_some_and(|recorded| {
            recorded == key
                && self.phases[&key.generation] != GenerationPhase::Deleted
                && self.phases[&key.generation] != GenerationPhase::Allocated
        })
    }
}

/// A deterministic xorshift64 PRNG: the interleaving is fixed by the
/// seed, so a failure reproduces exactly.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn model_interleaving_matches_oracle() {
    let c = content(10);
    let mut authority = proven_authority();
    authority.register(c).unwrap();
    let mut model = Model::new(c);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut tick: u64 = 0;

    for step in 0..600 {
        let op = rng.next() % 12;
        let n = (rng.next() % 4) as u8;
        match op {
            0 => {
                // Commit a reference directly.
                let result = authority.commit_reference(&c, id(n));
                if model.live() {
                    assert!(result.is_ok(), "step {step}: live commit must succeed");
                    model.references.insert(n);
                } else {
                    assert!(result.is_err(), "step {step}: fenced commit must reject");
                }
            }
            1 => {
                if model.references.remove(&n) {
                    assert!(authority.remove_reference(&c, &id(n)).unwrap());
                }
            }
            2 => {
                let result = authority.open_intent(&c, id(n));
                if model.live() {
                    assert!(result.is_ok(), "step {step}");
                    model.intents.insert(n);
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            3 => {
                let result = authority.commit_intent(&c, &id(n), id(16 + n));
                if model.live() && model.intents.remove(&n) {
                    assert!(result.is_ok(), "step {step}");
                    model.references.insert(16 + n);
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            4 => {
                if model.intents.remove(&n) {
                    assert!(authority.abort_intent(&c, &id(n)).is_ok());
                }
            }
            5 => {
                // Acquire the single model lease.
                let until = tick + 5;
                let result = authority.acquire_lease(&c, id(40), until);
                if model.live() {
                    assert!(result.is_ok(), "step {step}");
                    model.lease_until = until;
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            6 => {
                // The fence: model decides from its own blockers.
                let result = authority.fence_tombstone(&c, tick);
                let blocked = !model.live()
                    || !model.references.is_empty()
                    || !model.intents.is_empty()
                    || model.lease_until > tick;
                if blocked {
                    assert!(result.is_err(), "step {step}: fence must refuse");
                } else {
                    let fence = result.unwrap();
                    let generation = model.current;
                    assert_eq!(fence.generation, generation, "step {step}");
                    assert_eq!(fence.key, model.keys[&generation], "step {step}");
                    model.phases.insert(generation, GenerationPhase::Tombstoned);
                    model.fences.insert(generation, fence);
                }
            }
            7 => {
                let result = authority.ordinary_put(&c);
                if model.live() {
                    assert_eq!(result.unwrap(), model.keys[&model.current], "step {step}");
                } else {
                    assert!(
                        result.is_err(),
                        "step {step}: put after tombstone must reject"
                    );
                }
            }
            8 => {
                let result = authority.begin_resurrection(&c);
                if model.pending.is_none() && !model.live() {
                    let key = result.unwrap();
                    assert_eq!(key.generation, model.next, "step {step}");
                    assert!(!model.issued.contains(&key), "step {step}: key reused");
                    model.keys.insert(model.next, key);
                    model.phases.insert(model.next, GenerationPhase::Allocated);
                    model.issued.push(key);
                    model.pending = Some(model.next);
                    model.next += 1;
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            9 => {
                let result = authority.commit_resurrection(&c);
                if let Some(generation) = model.pending.take() {
                    assert!(result.is_ok(), "step {step}");
                    model.phases.insert(generation, GenerationPhase::Live);
                    model.current = generation;
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            10 => {
                let result = authority.abort_resurrection(&c);
                if model.pending.take().is_some() {
                    assert!(result.is_ok(), "step {step}");
                } else {
                    assert!(result.is_err(), "step {step}");
                }
            }
            _ => {
                // The delayed deleter: pick the oldest tombstoned
                // generation and delete it under its captured fence.
                let target = model
                    .fences
                    .keys()
                    .copied()
                    .find(|g| model.phases[g] == GenerationPhase::Tombstoned);
                if let Some(generation) = target {
                    let fence = model.fences[&generation];
                    let key = model.keys[&generation];
                    authority.delete_object(&key, &fence, tick, 0).unwrap();
                    model.phases.insert(generation, GenerationPhase::Deleted);
                }
                tick += 1;
            }
        }

        // Agreement after every step.
        assert_eq!(
            authority.current_generation(&c).unwrap(),
            model.current,
            "step {step}"
        );
        assert_eq!(
            authority.current_key(&c).unwrap(),
            model.keys[&model.current],
            "step {step}"
        );
        assert_eq!(authority.is_retrievable(&c), model.live(), "step {step}");
        assert_eq!(
            authority.canonical(&c.content_id),
            Some(c),
            "step {step}: canonical identity must never change"
        );
        let issued = authority.issued_keys(&c).unwrap();
        assert_eq!(issued, model.issued, "step {step}");
        let unique: BTreeSet<_> = issued.iter().collect();
        assert_eq!(unique.len(), issued.len(), "step {step}: a key was reused");
        for key in &issued {
            assert_eq!(
                authority.key_retrievable(key),
                model.retrievable(key),
                "step {step}: retrievability of {}",
                key.render()
            );
        }
    }
}
