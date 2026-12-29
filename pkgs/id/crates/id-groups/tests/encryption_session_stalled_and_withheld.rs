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
use id_groups::encryption::{MAX_HELD_BYTES, MAX_HELD_MESSAGES, StalledDelivery};
use p2panda_encryption::traits::GroupMessage;

#[test]
fn held_constants_and_duplicate_withheld_idempotency() {
    assert_eq!(MAX_HELD_MESSAGES, 1024);
    assert_eq!(MAX_HELD_BYTES, 16 * 1024 * 1024);

    let mut cast = MiniCast::new(&[1, 2]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let devices = DeviceSets::new();

    let create_env = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a]), &devices, &cast.rng)
        .expect("create");
    let msg = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"held-once", &cast.rng)
        .expect("send");

    let upd = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .update(&cast.rng)
        .expect("update");
    let bob = cast.sessions.get_mut(&b).expect("b");
    bob.process(&upd[0]).expect("out of order update");
    assert_eq!(
        bob.stalled_delivery(),
        vec![StalledDelivery {
            message: upd[0].id(),
            missing: vec![create_env.id()],
        }]
    );

    let w1 = bob.process(&msg[0]).expect("withhold 1");
    let w2 = bob.process(&msg[0]).expect("withhold 2");
    assert_eq!(w1, vec![Received::Withheld(msg[0].id())]);
    assert_eq!(w2, vec![Received::Withheld(msg[0].id())]);

    bob.process(&create_env).expect("create drains stall");
    assert!(bob.stalled_delivery().is_empty());
}
