//! Additive integration tests for `id_groups::encryption::welcome` multi-chunk
//! reassembly, error surfaces, and `Envelope` scheme/application-bundle checks.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use id_core::frames::MAX_FRAME_BYTES;
use id_groups::encryption::ordering::Envelope;
use id_groups::encryption::welcome::{
    CHUNK_HEADER_BYTES, CHUNK_PAYLOAD_BYTES, MAX_WELCOME_BYTES, Reassembly, WelcomeError, split,
};
use id_groups::encryption::{
    DATASCHEME, DeviceSets, SCHEME_V1, Session, key_bundle, key_of, new_keys, registry,
};
use id_groups::groups::{GroupView, Key, Policy, Role, Scheme};
use p2panda_core::{SigningKey, VerifyingKey};
use p2panda_encryption::crypto::Rng;
use p2panda_encryption::crypto::x25519::SecretKey as IdentitySecret;
use p2panda_encryption::key_bundle::Lifetime;
use p2panda_encryption::traits::GroupMessage;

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

fn build_create_envelope(seeds: &[u8]) -> Result<(Envelope, VerifyingKey)> {
    let rng = Rng::default();
    let mut bundles = Vec::new();
    let mut keys = BTreeMap::new();
    for &seed in seeds {
        let (key, verifying) = person(seed);
        let identity = IdentitySecret::from_rng(&rng)?;
        let state = new_keys(&identity, Lifetime::default(), &rng)?;
        bundles.push((verifying, key_bundle(&state)?));
        keys.insert(key, (verifying, state));
    }
    let reg = registry(&bundles)?;
    let (creator_key, creator_vk) = person(seeds[0]);
    let Some((verifying, state)) = keys.remove(&creator_key) else {
        bail!("creator key missing from key map");
    };
    let mut session = Session::init(verifying, state, reg, &scheme_policy(SCHEME_V1))?;
    let members: Vec<Key> = seeds.iter().map(|&s| person(s).0).collect();
    let env = session.create(&view_of(&members), &DeviceSets::new(), &rng)?;
    Ok((env, creator_vk))
}

#[test]
fn multi_chunk_split_reassembles_and_incomplete_finish_reports_counts() -> Result<()> {
    assert_eq!(CHUNK_PAYLOAD_BYTES, MAX_FRAME_BYTES - CHUNK_HEADER_BYTES);
    assert_eq!(MAX_WELCOME_BYTES, 64 * MAX_FRAME_BYTES);

    let (env, _) = build_create_envelope(&[11, 12])?;
    let tight_cap = CHUNK_HEADER_BYTES + 64;
    let chunks = split(&env, tight_cap)?;
    assert!(chunks.len() > 2, "expected multiple chunks at tight frame cap");

    // Aborting mid-stream must surface WelcomeError::Incomplete with exact counts.
    let mut partial = Reassembly::default();
    assert!(partial.push(&chunks[0])?.is_none());
    let total = u32::try_from(chunks.len())?;
    assert_eq!(
        partial.finish(),
        Err(WelcomeError::Incomplete {
            received: 1,
            total,
        })
    );

    // Full ordered reassembly returns Ok(None) until the final chunk, then matches id and scheme.
    let mut full = Reassembly::default();
    let mut decoded = None;
    for (idx, chunk) in chunks.iter().enumerate() {
        let result = full.push(chunk)?;
        if idx + 1 < chunks.len() {
            assert!(result.is_none());
        } else {
            decoded = result;
        }
    }
    let Some(reassembled) = decoded else {
        bail!("expected completed envelope on final chunk");
    };
    assert_eq!(reassembled.id(), env.id());
    assert_eq!(reassembled.scheme(), SCHEME_V1);
    assert!(full.finish().is_ok());
    Ok(())
}

#[test]
fn out_of_sequence_and_cross_welcome_chunks_are_rejected() -> Result<()> {
    let (env_a, _) = build_create_envelope(&[21, 22])?;
    let (env_b, _) = build_create_envelope(&[31, 32])?;

    let tight_cap = CHUNK_HEADER_BYTES + 64;
    let chunks_a = split(&env_a, tight_cap)?;
    let chunks_b = split(&env_b, tight_cap)?;
    assert!(chunks_a.len() > 1);
    assert!(chunks_b.len() > 1);

    // Delivering chunk 1 before chunk 0 fails with OutOfSequence.
    let mut re_oob = Reassembly::default();
    assert!(matches!(
        re_oob.push(&chunks_a[1]),
        Err(WelcomeError::OutOfSequence {
            expected: 0,
            got: 1,
        })
    ));

    // Mixing chunk 1 from a different welcome fails with OtherWelcome.
    let mut re_mix = Reassembly::default();
    assert!(re_mix.push(&chunks_a[0])?.is_none());
    assert!(matches!(
        re_mix.push(&chunks_b[1]),
        Err(WelcomeError::OtherWelcome)
    ));
    Ok(())
}

#[test]
fn create_envelope_scheme_direct_copies_and_application_bundle_guard() -> Result<()> {
    let (env, creator_vk) = build_create_envelope(&[41, 42])?;

    assert_eq!(env.scheme(), SCHEME_V1);
    assert!(env.parents().is_empty());
    let direct = env.direct_schemes();
    assert!(!direct.is_empty());
    assert!(direct.iter().all(|&v| v == SCHEME_V1));

    // Empty slices and control-only create envelopes are never valid application bundles.
    assert!(!Envelope::application_bundle(&[], creator_vk.as_bytes()));
    assert!(!Envelope::application_bundle(
        std::slice::from_ref(&env),
        creator_vk.as_bytes()
    ));
    Ok(())
}
