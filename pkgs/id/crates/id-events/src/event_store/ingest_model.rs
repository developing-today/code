//! The reference model of the ingest decision (#26884).
//!
//! The crash sweeps and the differential tests compare the store with itself: batch ingest
//! against per-event ingest, and the native backend against the tenant one. A bug that every
//! ingest path shares is invisible to them. [`Model`] is a second, independent statement of what
//! ingest decides, written over plain maps with no rows, no transactions and no resolution, so a
//! proptest can hold [`EventStore`] to it (checks M-1 and S-1 of the crash-consistency
//! reference-model template, #26411).
//!
//! The model covers the plain-content subset that the `scenario(seed)` generator produces: no
//! group operations, bodies, checkpoints, compaction or expiry, and a waiting pool that never
//! reaches its caps.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashMap, VecDeque};

use super::ingest::tests::{author, ingest, key, open, scenario};
use super::*;

/// The specification of the ingest decision for plain content events.
///
/// Each rule below is the contract; where the store disagrees, the store is wrong or this model
/// and the rule it states change together.
///
/// - **Duplicates.** An event that is stored, or that is one of its author's fork proof headers
///   (now or once), is a duplicate, and nothing changes.
/// - **Forks.** The author's other events at the event's sequence number, stored or held, are its
///   conflicts. A proof at that sequence number keeps the two lowest IDs among its headers, the
///   conflicts and the event: an event that displaces neither header is refused as frozen, and
///   one that does writes the new proof. Without a proof, any conflict writes one from the two
///   lowest IDs. Both headers become present, and a held header is held for good.
/// - **Freeze.** The lowest fork point freezes the chain: a stored event at or above it never
///   applies, and is reported as voided.
/// - **Waiting.** An `after` hash that is not present (stored, or a proof header) is a missing
///   dependency. Above sequence zero the backlink must be the stored event one position below.
///   A backlink that is absent everywhere is one more dependency; one that is present elsewhere,
///   or missing, can never link, so the event is parked: held, waiting for nothing.
/// - **Release.** Storing an event or presenting a proof header releases, in hold order, the
///   held events that waited only for it. Each released event is decided again in turn, first in
///   first out, and the IDs of those it stores and applies are the `released` list of the event
///   that started the run.
/// - **Prefix.** An author's applied prefix is the run of applied events from sequence zero. The
///   chain names its length, its last event, and whether the author has forked.
#[derive(Default)]
pub(super) struct Model {
    /// Stored events, by ID.
    stored: HashMap<Hash, Event>,
    /// The stored event at each position.
    at: HashMap<(AuthorKey, SeqNum), Hash>,
    /// Each fork proof, by its point: the two lowest IDs there.
    proofs: BTreeMap<(AuthorKey, SeqNum), (Event, Event)>,
    /// Every ID that has been a fork proof header, with its author. A header stays present after
    /// a later proof at its point drops it.
    headers: HashMap<Hash, AuthorKey>,
    /// The waiting pool, in hold order: each held event with the dependencies it still misses.
    /// A parked event misses nothing and is never released.
    pool: BTreeMap<u64, (Event, Vec<Hash>)>,
    /// The hold order the next held event takes.
    next_hold: u64,
    /// Released events not yet decided. They keep their place in the waiting rows until their
    /// decision, so a proof header among them is held for good when its fork is decided.
    in_flight: HashMap<Hash, Event>,
}

/// What the model decides for one event.
enum Decision {
    Accept,
    Duplicate,
    Fork(SeqNum, [Event; 2]),
    Frozen,
    Wait(Vec<Hash>),
    Park,
}

fn author_of(event: &Event) -> AuthorKey {
    *event.header.verifying_key.as_bytes()
}

/// The two lowest distinct IDs among `candidates`.
fn two_lowest(mut candidates: Vec<Event>) -> [Event; 2] {
    candidates.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
    candidates.dedup_by(|a, b| a.id == b.id);
    let mut lowest = candidates.into_iter();
    [lowest.next().unwrap(), lowest.next().unwrap()]
}

impl Model {
    fn present(&self, id: &Hash) -> bool {
        self.stored.contains_key(id) || self.headers.contains_key(id)
    }

    fn held(&self, id: &Hash) -> Option<u64> {
        self.pool
            .iter()
            .find(|(_, (event, _))| event.id == *id)
            .map(|(hold, _)| *hold)
    }

    /// The lowest fork point of `who`, which freezes its chain.
    fn fork_point(&self, who: &AuthorKey) -> Option<SeqNum> {
        self.proofs
            .range((*who, 0)..=(*who, SeqNum::MAX))
            .next()
            .map(|((_, seq), _)| *seq)
    }

    fn applied(&self, id: &Hash) -> bool {
        self.stored.get(id).is_some_and(|event| {
            self.fork_point(&author_of(event))
                .is_none_or(|point| event.header.seq_num < point)
        })
    }

    fn write_proof(&mut self, who: AuthorKey, seq: SeqNum, pair: [Event; 2]) -> Decision {
        for header in &pair {
            self.headers.insert(header.id, who);
        }
        self.proofs
            .insert((who, seq), (pair[0].clone(), pair[1].clone()));
        Decision::Fork(seq, pair)
    }

    fn decide(&mut self, event: &Event) -> Decision {
        let who = author_of(event);
        let seq = event.header.seq_num;
        if self.stored.contains_key(&event.id) || self.headers.get(&event.id) == Some(&who) {
            return Decision::Duplicate;
        }
        let mut conflicts: Vec<Event> = self
            .pool
            .values()
            .map(|(held, _)| held)
            .filter(|held| {
                author_of(held) == who && held.header.seq_num == seq && held.id != event.id
            })
            .cloned()
            .collect();
        if let Some(id) = self.at.get(&(who, seq)) {
            conflicts.push(self.stored[id].clone());
        }
        if let Some((first, second)) = self.proofs.get(&(who, seq)).cloned() {
            conflicts.extend([first.clone(), second.clone(), event.clone()]);
            let pair = two_lowest(conflicts);
            if pair[0].id == first.id && pair[1].id == second.id {
                return Decision::Frozen;
            }
            return self.write_proof(who, seq, pair);
        }
        if !conflicts.is_empty() {
            conflicts.push(event.clone());
            return self.write_proof(who, seq, two_lowest(conflicts));
        }
        let mut waits: Vec<Hash> = event
            .header
            .extensions
            .after
            .iter()
            .filter(|dep| !self.present(dep))
            .copied()
            .collect();
        if seq > 0 {
            let below = self.at.get(&(who, seq - 1));
            let linked = event.header.backlink.is_some() && below == event.header.backlink.as_ref();
            if !linked {
                match event.header.backlink {
                    Some(backlink) if !self.present(&backlink) => waits.push(backlink),
                    _ => return Decision::Park,
                }
            }
        }
        if waits.is_empty() {
            self.stored.insert(event.id, event.clone());
            self.at.insert((who, seq), event.id);
            Decision::Accept
        } else {
            Decision::Wait(waits)
        }
    }

    /// Holds `event`, waiting for `deps`, or parked when `deps` is empty. An event already held
    /// stays as it is.
    fn hold(&mut self, event: &Event, mut deps: Vec<Hash>) {
        self.in_flight.remove(&event.id);
        if self.held(&event.id).is_some() {
            return;
        }
        deps.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        deps.dedup();
        self.pool.insert(self.next_hold, (event.clone(), deps));
        self.next_hold += 1;
    }

    /// Ends the held copy of `id`, and releases the held events that waited only for it, in hold
    /// order. They are in flight until decided.
    fn release_pool(&mut self, id: &Hash) -> Vec<Event> {
        if let Some(hold) = self.held(id) {
            self.pool.remove(&hold);
        }
        let mut released = Vec::new();
        let holds: Vec<u64> = self.pool.keys().copied().collect();
        for hold in holds {
            let (_, missing) = self.pool.get_mut(&hold).unwrap();
            let Some(place) = missing.iter().position(|dep| dep == id) else {
                continue;
            };
            missing.remove(place);
            if missing.is_empty() {
                let (event, _) = self.pool.remove(&hold).unwrap();
                self.in_flight.insert(event.id, event.clone());
                released.push(event);
            }
        }
        released
    }

    /// `id` is stored: its own waiting row ends, and its waiters are released.
    fn release(&mut self, id: &Hash) -> Vec<Event> {
        self.in_flight.remove(id);
        self.release_pool(id)
    }

    /// `id`, a fork proof header, is present: its waiters are released, and a held or in-flight
    /// copy of it is held for good.
    fn present_proof(&mut self, id: &Hash) -> Vec<Event> {
        let copy = self
            .held(id)
            .map(|hold| self.pool[&hold].0.clone())
            .or_else(|| self.in_flight.get(id).cloned());
        let released = self.release_pool(id);
        if let Some(event) = copy {
            self.park(&event);
        }
        released
    }

    /// Holds `event` for good, waiting for nothing.
    fn park(&mut self, event: &Event) {
        if self.held(&event.id).is_none() {
            self.pool
                .insert(self.next_hold, (event.clone(), Vec::new()));
            self.next_hold += 1;
        }
    }

    /// A released event decided without being stored or held again: a proof header is held for
    /// good, and any other event is dropped.
    fn settle_released(&mut self, event: &Event) {
        if self.headers.get(&event.id) == Some(&author_of(event)) {
            self.park(event);
        }
        self.in_flight.remove(&event.id);
    }

    /// Decides each released event, and the events each one releases, first in first out.
    /// Returns the IDs of those stored and applied, in that order.
    fn drain(&mut self, mut queue: VecDeque<Event>) -> Vec<Hash> {
        let mut applied = Vec::new();
        while let Some(event) = queue.pop_front() {
            match self.decide(&event) {
                Decision::Accept => {
                    if self.applied(&event.id) {
                        applied.push(event.id);
                    }
                    queue.extend(self.release(&event.id));
                }
                Decision::Duplicate | Decision::Frozen => self.settle_released(&event),
                Decision::Fork(_, pair) => {
                    self.settle_released(&event);
                    for header in &pair {
                        queue.extend(self.present_proof(&header.id));
                    }
                }
                Decision::Wait(deps) => self.hold(&event, deps),
                Decision::Park => self.hold(&event, Vec::new()),
            }
        }
        applied
    }

    /// What ingesting `event` reports.
    pub(super) fn ingest(&mut self, event: &Event) -> Ingest {
        let id = event.id;
        match self.decide(event) {
            Decision::Accept => {
                let applied = self.applied(&id);
                let queue = self.release(&id).into();
                let released = self.drain(queue);
                if applied {
                    Ingest::Accepted { id, released }
                } else {
                    Ingest::Voided { id, released }
                }
            }
            Decision::Duplicate => Ingest::Duplicate { id },
            Decision::Fork(seq, pair) => {
                let mut queue = VecDeque::new();
                for header in &pair {
                    queue.extend(self.present_proof(&header.id));
                }
                self.drain(queue);
                Ingest::Fork {
                    author: author_of(event),
                    seq,
                }
            }
            Decision::Frozen => Ingest::Refused(Refusal::Frozen),
            Decision::Wait(deps) => {
                self.hold(event, deps);
                Ingest::Waiting { id }
            }
            Decision::Park => {
                self.hold(event, Vec::new());
                Ingest::Waiting { id }
            }
        }
    }

    /// The chain of `who`: the applied prefix, its last event, and whether `who` has forked.
    fn chain(&self, who: &AuthorKey) -> Option<Chain> {
        let mut next_seq = 0;
        while let Some(id) = self.at.get(&(*who, next_seq)) {
            if !self.applied(id) {
                break;
            }
            next_seq += 1;
        }
        let frozen = self.fork_point(who).is_some();
        if next_seq == 0 && !frozen {
            return None;
        }
        let head = next_seq.checked_sub(1).map(|last| self.at[&(*who, last)]);
        Some(Chain {
            next_seq,
            head,
            frozen,
        })
    }

    /// The proof at the lowest fork point of `who`, as `(point, first, second)` IDs.
    fn fork_proof(&self, who: &AuthorKey) -> Option<(SeqNum, Hash, Hash)> {
        self.proofs
            .range((*who, 0)..=(*who, SeqNum::MAX))
            .next()
            .map(|((_, seq), (first, second))| (*seq, first.id, second.id))
    }

    /// The IDs of the held events, sorted.
    fn waiting(&self) -> Vec<Hash> {
        assert!(self.in_flight.is_empty(), "a call left an event undecided");
        let mut ids: Vec<Hash> = self.pool.values().map(|(event, _)| event.id).collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        ids
    }
}

/// The store's chain, fork proof and stored state for `who`, shaped as the model gives them.
fn store_view(
    store: &EventStore,
    who: &AuthorKey,
) -> (Option<Chain>, Option<(SeqNum, Hash, Hash)>) {
    let proof = store
        .fork_proof(who)
        .unwrap()
        .map(|proof| (proof.seq, proof.first.id, proof.second.id));
    (store.chain(who).unwrap(), proof)
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(64))]

    /// The store decides every event as the model does, and leaves the state the model leaves:
    /// the same chains, fork proofs, held events and stored events, with its invariants holding
    /// after each step.
    #[test]
    fn test_the_store_decides_ingest_as_the_reference_model_does(
        seed in proptest::prelude::any::<u64>(),
    ) {
        let arrivals = scenario(seed);
        let authors = [key(20), key(21), key(22), key(23), key(24)].map(|k| author(&k));
        let (_dir, mut store) = open();
        let mut model = Model::default();
        for (step, event) in arrivals.iter().enumerate() {
            let got = ingest(&mut store, event);
            let want = model.ingest(event);
            proptest::prop_assert_eq!(&got, &want, "step {} of seed {}", step, seed);
            proptest::prop_assert!(store.check_invariants().is_ok(), "step {}", step);
        }
        for who in &authors {
            proptest::prop_assert_eq!(
                store_view(&store, who),
                (model.chain(who), model.fork_proof(who))
            );
        }
        let mut held = store.waiting_ids().unwrap();
        held.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        proptest::prop_assert_eq!(held, model.waiting());
        for event in &arrivals {
            proptest::prop_assert_eq!(
                store.event_by_id(&event.id).unwrap().is_some(),
                model.stored.contains_key(&event.id)
            );
        }
    }
}
