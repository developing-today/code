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
use std::time::Duration;

#[tokio::test]
async fn lazy_history_fetch_unlocks_withheld_messages_and_refuses_non_members() {
    let mut cast = MiniCast::new(&[1, 2, 3]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let (c, _) = person(3);
    let devices = DeviceSets::new();

    let create_env = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a]), &devices, &cast.rng)
        .expect("create");
    let old1 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"old-1", &cast.rng)
        .expect("old1");
    let old2 = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .send(b"old-2", &cast.rng)
        .expect("old2");

    let join_msgs = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .add_from_join(&view_of(&[a, b]), &devices, b, &cast.rng)
        .expect("add_from_join");

    {
        let bob = cast.sessions.get_mut(&b).expect("b");
        bob.process(&create_env).expect("create");
        for m in &join_msgs {
            bob.process(m).expect("join");
        }
        assert!(matches!(
            bob.process(&old1[0]).expect("w1").as_slice(),
            [Received::Withheld(_)]
        ));
        assert!(matches!(
            bob.process(&old2[0]).expect("w2").as_slice(),
            [Received::Withheld(_)]
        ));
    }

    let req = cast.sessions[&b]
        .request_history()
        .expect("request_history");
    assert!(
        cast.sessions[&c]
            .answer_history(&req)
            .expect("c answer")
            .is_none()
    );

    let answer = cast.sessions[&a]
        .answer_history(&req)
        .expect("a answer")
        .expect("some answer");
    let bob_identity = cast.identities[&b].clone();
    let unlocked = cast
        .sessions
        .get_mut(&b)
        .expect("b")
        .fetch_history(
            &bob_identity,
            |_| async move { Some(answer) },
            Duration::from_secs(1),
        )
        .await
        .expect("fetch_history");
    assert_eq!(
        unlocked,
        vec![
            Received::Plaintext(b"old-1".to_vec()),
            Received::Plaintext(b"old-2".to_vec()),
        ]
    );
    assert!(cast.sessions[&b].request_history().is_none());
}
