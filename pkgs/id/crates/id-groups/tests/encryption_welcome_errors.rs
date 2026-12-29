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
use id_groups::encryption::welcome::{CHUNK_HEADER_BYTES, Reassembly, WelcomeError, split};

#[test]
fn reassembly_rejects_out_of_sequence_other_welcome_and_incomplete() {
    let mut cast = MiniCast::new(&[1, 2]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let env1 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a, b]), &DeviceSets::new(), &cast.rng)
        .expect("create");
    let env2 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .update(&cast.rng)
        .expect("update")
        .pop()
        .expect("update env");

    let chunks1 = split(&env1, CHUNK_HEADER_BYTES + 32).expect("chunks1");
    let chunks2 = split(&env2, CHUNK_HEADER_BYTES + 32).expect("chunks2");
    assert!(chunks1.len() >= 2);
    assert!(chunks2.len() >= 2);

    assert_eq!(
        Reassembly::default().finish(),
        Err(WelcomeError::Incomplete {
            received: 0,
            total: 0,
        })
    );

    let mut oos = Reassembly::default();
    assert_eq!(
        oos.push(&chunks1[1]).err(),
        Some(WelcomeError::OutOfSequence {
            expected: 0,
            got: 1,
        })
    );

    let mut mixed = Reassembly::default();
    assert!(mixed.push(&chunks1[0]).expect("chunk 0").is_none());
    assert_eq!(
        mixed.push(&chunks2[1]).err(),
        Some(WelcomeError::OtherWelcome)
    );

    assert_eq!(
        mixed.finish(),
        Err(WelcomeError::Incomplete {
            received: 1,
            total: chunks1.len() as u32,
        })
    );
}
