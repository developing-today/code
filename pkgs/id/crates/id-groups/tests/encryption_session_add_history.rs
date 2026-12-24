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
use id_groups::encryption::HistoryMode;

#[test]
fn add_with_recent_1_unlocks_latest_epoch_and_withholds_older_epoch() {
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
    let msg_ep1 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"epoch-1", &cast.rng)
        .expect("send ep1");
    let upd = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .update(&cast.rng)
        .expect("update");
    let msg_ep2 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"epoch-2", &cast.rng)
        .expect("send ep2");

    let add_msgs = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .add_with_history(
            &view_of(&[a, b]),
            &devices,
            b,
            HistoryMode::Recent(1),
            &cast.rng,
        )
        .expect("add recent(1)");

    let bob = cast.sessions.get_mut(&b).expect("b");
    bob.process(&create_env).expect("create");
    for m in &upd {
        bob.process(m).expect("upd");
    }
    for m in &add_msgs {
        bob.process(m).expect("welcome");
    }
    assert!(bob.is_welcomed());
    assert_eq!(bob.epoch_count(), 1);

    let r2 = bob.process(&msg_ep2[0]).expect("read ep2");
    assert_eq!(r2, vec![Received::Plaintext(b"epoch-2".to_vec())]);

    let r1 = bob.process(&msg_ep1[0]).expect("withhold ep1");
    assert!(matches!(r1.as_slice(), [Received::Withheld(_)]));
}
