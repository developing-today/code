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
use id_groups::encryption::RECOVERY_STEPS;

#[test]
fn recover_rotates_epoch_and_produces_removal_and_readd_envelopes() {
    assert_eq!(RECOVERY_STEPS.len(), 2);

    let mut cast = MiniCast::new(&[1, 2, 3]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let (c, _) = person(3);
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

    let recovery = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .recover(
            &view_of(&[a]),
            &devices,
            &view_of(&[a, c]),
            &devices,
            b,
            c,
            &cast.rng,
        )
        .expect("recover");

    assert!(!recovery.removal.is_empty());
    assert!(recovery.readd.len() >= 2);
    assert_ne!(recovery.epoch_before, recovery.epoch_after);
    assert_eq!(
        cast.sessions[&a].members().expect("m"),
        BTreeSet::from([a, c])
    );

    let post = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"post-recovery", &cast.rng)
        .expect("send post");

    let carol = cast.sessions.get_mut(&c).expect("c");
    carol.process(&create_env).expect("c create");
    for m in &recovery.removal {
        carol.process(m).expect("c removal");
    }
    for m in &recovery.readd {
        carol.process(m).expect("c readd");
    }
    let read = carol.process(&post[0]).expect("c read post");
    assert_eq!(read, vec![Received::Plaintext(b"post-recovery".to_vec())]);
}
