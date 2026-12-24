#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_groups::encryption::{
    DATASCHEME, DeviceSets, Received, SCHEME_V1, Session, key_bundle, key_of, new_keys, registry,
};
use id_groups::groups::{GroupView, Key, Policy, Role, Scheme};
use p2panda_core::{SigningKey, VerifyingKey};
use p2panda_encryption::crypto::Rng;
use p2panda_encryption::crypto::x25519::SecretKey as IdentitySecret;
use p2panda_encryption::key_bundle::Lifetime;

fn person(seed: u8) -> (Key, VerifyingKey) {
    let verifying = SigningKey::from_bytes(&[seed; 32]).verifying_key();
    (key_of(verifying), verifying)
}

fn scheme_policy(version: u32) -> Policy {
    Policy {
        scheme: Some(Scheme {
            name: DATASCHEME.to_owned(),
            version,
        }),
        ..Policy::default()
    }
}

fn view_of(members: &[Key]) -> GroupView {
    GroupView {
        policy: scheme_policy(SCHEME_V1),
        members: members.iter().map(|k| (*k, Role::Admin)).collect(),
        friendship: None,
        present: BTreeSet::new(),
        dissolved_by: None,
    }
}

struct MiniCast {
    rng: Rng,
    sessions: BTreeMap<Key, Session>,
    identities: BTreeMap<Key, IdentitySecret>,
}

impl MiniCast {
    fn new(seeds: &[u8]) -> Self {
        let rng = Rng::default();
        let mut bundles = Vec::new();
        let mut keys = BTreeMap::new();
        let mut identities = BTreeMap::new();
        for &seed in seeds {
            let (key, verifying) = person(seed);
            let identity = IdentitySecret::from_rng(&rng).expect("identity");
            let state = new_keys(&identity, Lifetime::default(), &rng).expect("keys");
            bundles.push((verifying, key_bundle(&state).expect("bundle")));
            keys.insert(key, (verifying, state));
            identities.insert(key, identity);
        }
        let reg = registry(&bundles).expect("registry");
        let sessions = keys
            .into_iter()
            .map(|(key, (verifying, state))| {
                let session =
                    Session::init(verifying, state, reg.clone(), &scheme_policy(SCHEME_V1))
                        .expect("session init");
                (key, session)
            })
            .collect();
        Self {
            rng,
            sessions,
            identities,
        }
    }
}
use id_groups::encryption::SchemeError;

#[test]
fn remove_rotates_epoch_refuses_still_in_model_and_notifies_removed_peer() {
    let mut cast = MiniCast::new(&[1, 2]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let devices = DeviceSets::new();

    let create_env = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a, b]), &devices, &cast.rng)
        .expect("create");
    cast.sessions
        .get_mut(&b)
        .expect("b")
        .process(&create_env)
        .expect("b create");

    let ep0 = cast.sessions[&a].epoch();
    let upd = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .update(&cast.rng)
        .expect("update");
    assert_ne!(cast.sessions[&a].epoch(), ep0);
    for m in &upd {
        cast.sessions
            .get_mut(&b)
            .expect("b")
            .process(m)
            .expect("b upd");
    }

    let err = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .remove(&view_of(&[a, b]), &devices, b, &cast.rng)
        .expect_err("still in model");
    assert!(matches!(err, SchemeError::StillInModel(_)));

    let ep_before_rm = cast.sessions[&a].epoch();
    let rm_msgs = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .remove(&view_of(&[a]), &devices, b, &cast.rng)
        .expect("remove b");
    assert_ne!(cast.sessions[&a].epoch(), ep_before_rm);

    let mut saw_removed = false;
    for m in &rm_msgs {
        if cast
            .sessions
            .get_mut(&b)
            .expect("b")
            .process(m)
            .expect("b process rm")
            .contains(&Received::Removed)
        {
            saw_removed = true;
        }
    }
    assert!(saw_removed);
}
