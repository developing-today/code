//! Defensive offline-replay verification guards for `id_caps::session_synth::synth`.
//!
//! Covers strict non-widening capability intersection (`intersect_offer_sets`),
//! unknown-capability fail-closed rejection, commutative set intersection, and
//! numeric ceiling narrowing across offer sets.
//!
//! Refs #4403

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapOfferSet, ParamVal};
use id_caps::session_synth::intersect_offer_sets;
use id_caps::world_caps::PROVIDER_REGISTRY;

fn empty_offers() -> CapOfferSet {
    CapOfferSet {
        caps: BTreeMap::new(),
    }
}

#[test]
fn intersecting_empty_or_disjoint_known_offers_never_widens() {
    let empty = empty_offers();
    let res = intersect_offer_sets(&empty, &empty, None, &PROVIDER_REGISTRY).unwrap();
    assert!(res.caps.is_empty());

    let known_names = PROVIDER_REGISTRY.ordered_names();
    assert!(
        known_names.len() >= 2,
        "builtin provider registry must contain at least two capabilities"
    );
    let cap_a = known_names[0].to_owned();
    let cap_b = known_names[1].to_owned();

    let mut only_a = BTreeMap::new();
    only_a.insert(cap_a.clone(), BTreeMap::new());
    let set_a = CapOfferSet { caps: only_a };

    let mut only_b = BTreeMap::new();
    only_b.insert(cap_b, BTreeMap::new());
    let set_b = CapOfferSet { caps: only_b };

    let disjoint = intersect_offer_sets(&set_a, &set_b, None, &PROVIDER_REGISTRY).unwrap();
    assert!(disjoint.caps.is_empty());

    let self_int = intersect_offer_sets(&set_a, &set_a, None, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(self_int.caps.len(), 1);
    assert!(self_int.caps.contains_key(&cap_a));
}

#[test]
fn unknown_capability_in_either_offer_set_fails_closed() {
    let empty = empty_offers();
    let mut bad = BTreeMap::new();
    bad.insert(
        "cap.unknown.unregistered.offline_replay".to_owned(),
        BTreeMap::new(),
    );
    let bad_set = CapOfferSet { caps: bad };

    assert!(intersect_offer_sets(&bad_set, &empty, None, &PROVIDER_REGISTRY).is_err());
    assert!(intersect_offer_sets(&empty, &bad_set, None, &PROVIDER_REGISTRY).is_err());
}

#[test]
fn numeric_parameter_ceilings_take_strict_minimum() {
    // Current contract (session_synth/synth.rs `intersect_cap_params`):
    // parameter lattices are a closed schema per capability — `max_timers`
    // belongs to `time.tick` only; any parameter on a cap without a schema
    // (e.g. `time.now`, the registry's first name) fails closed with
    // `ParameterIntersection`. Production's own proptest
    // `prop_time_tick_intersection_is_commutative_and_never_widens` pins
    // `max_timers` on `time.tick`.
    let known = "time.tick".to_owned();

    let mut params_a = BTreeMap::new();
    params_a.insert("max_timers".to_owned(), ParamVal::Int(100));
    let mut caps_a = BTreeMap::new();
    caps_a.insert(known.clone(), params_a);

    let mut params_b = BTreeMap::new();
    params_b.insert("max_timers".to_owned(), ParamVal::Int(25));
    let mut caps_b = BTreeMap::new();
    caps_b.insert(known.clone(), params_b);

    let set_a = CapOfferSet { caps: caps_a };
    let set_b = CapOfferSet { caps: caps_b };

    let ab = intersect_offer_sets(&set_a, &set_b, None, &PROVIDER_REGISTRY).unwrap();
    let ba = intersect_offer_sets(&set_b, &set_a, None, &PROVIDER_REGISTRY).unwrap();
    assert_eq!(ab, ba);
    assert_eq!(
        ab.caps
            .get(&known)
            .and_then(|m| m.get("max_timers")),
        Some(&ParamVal::Int(25))
    );
}
