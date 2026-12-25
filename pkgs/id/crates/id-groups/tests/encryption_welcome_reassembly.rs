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
use id_core::frames::MAX_FRAME_BYTES;
use id_groups::encryption::welcome::{
    CHUNK_HEADER_BYTES, CHUNK_PAYLOAD_BYTES, MAX_WELCOME_BYTES, Reassembly, WelcomeError, split,
};
use p2panda_encryption::traits::GroupMessage;

#[test]
fn welcome_constants_and_frame_too_small_rejection() {
    assert_eq!(CHUNK_HEADER_BYTES, 256);
    assert_eq!(CHUNK_PAYLOAD_BYTES, MAX_FRAME_BYTES - CHUNK_HEADER_BYTES);
    assert_eq!(MAX_WELCOME_BYTES, 64 * MAX_FRAME_BYTES);

    let mut cast = MiniCast::new(&[1]);
    let (a, _) = person(1);
    let env = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a]), &DeviceSets::new(), &cast.rng)
        .expect("create");

    assert_eq!(
        split(&env, CHUNK_HEADER_BYTES),
        Err(WelcomeError::FrameTooSmall(CHUNK_HEADER_BYTES))
    );
    assert_eq!(split(&env, 0), Err(WelcomeError::FrameTooSmall(0)));
}

#[test]
fn split_and_reassemble_both_single_and_multi_chunk_envelopes() {
    let mut cast = MiniCast::new(&[1, 2]);
    let (a, _) = person(1);
    let (b, _) = person(2);
    let env = cast
        .sessions
        .get_mut(&a)
        .expect("a")
        .create(&view_of(&[a, b]), &DeviceSets::new(), &cast.rng)
        .expect("create");

    let one = split(&env, MAX_FRAME_BYTES).expect("single chunk");
    assert_eq!(one.len(), 1);
    let mut re1 = Reassembly::default();
    let decoded1 = re1.push(&one[0]).expect("push").expect("complete");
    assert_eq!(decoded1.id(), env.id());
    re1.finish().expect("finish single");

    let many = split(&env, CHUNK_HEADER_BYTES + 32).expect("multi chunk");
    assert!(many.len() > 1);
    let mut re_many = Reassembly::default();
    let mut final_env = None;
    for chunk in &many {
        final_env = re_many.push(chunk).expect("push chunk");
    }
    assert_eq!(final_env.expect("reassembled").id(), env.id());
    re_many.finish().expect("finish multi");
}
