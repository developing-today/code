//! Offline-replay adversarial tests for `id_groups::encryption::welcome` (#4407, #3447).
//!
//! Covers duplicate/post-completion chunk replay rejection, altered-chunk
//! fail-closed handling without state corruption, whole-digest mismatch
//! rejection when per-chunk hashes match, cross-welcome interleaving and total
//! tampering, oversized chunk / zero-total / declared-total DoS bounds,
//! deterministic split replay, non-envelope CBOR decode refusal, and
//! `deny_unknown_fields` wire deserialization.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_groups::encryption::welcome::{
    CHUNK_HEADER_BYTES, CHUNK_PAYLOAD_BYTES, Chunk, Reassembly, WelcomeError, split,
};
use id_groups::encryption::{
    DATASCHEME, DeviceSets, Envelope, SCHEME_V1, Session, key_bundle, key_of, new_keys, registry,
};
use id_groups::groups::{GroupView, Key, Policy, Role, Scheme};
use p2panda_core::cbor::{decode_cbor, encode_cbor};
use p2panda_core::{Hash, SigningKey, VerifyingKey};
use p2panda_encryption::crypto::Rng;
use p2panda_encryption::crypto::x25519::SecretKey as IdentitySecret;
use p2panda_encryption::key_bundle::Lifetime;
use serde::{Serialize, Serializer};

mod cbor_bytes {
    use super::Serializer;

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }
}

#[derive(Serialize)]
struct RawChunk {
    index: u32,
    total: u32,
    digest: Hash,
    check: Hash,
    #[serde(with = "cbor_bytes")]
    bytes: Vec<u8>,
}

#[derive(Serialize)]
struct RawChunkWithExtra {
    index: u32,
    total: u32,
    digest: Hash,
    check: Hash,
    #[serde(with = "cbor_bytes")]
    bytes: Vec<u8>,
    smuggled_flag: bool,
}

fn make_chunk(index: u32, total: u32, digest: Hash, check: Hash, bytes: Vec<u8>) -> Chunk {
    let raw = RawChunk {
        index,
        total,
        digest,
        check,
        bytes,
    };
    let encoded = encode_cbor(&raw).unwrap();
    decode_cbor(encoded.as_slice()).unwrap()
}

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

fn sample_envelopes() -> (Envelope, Envelope) {
    let rng = Rng::default();
    let mut bundles = Vec::new();
    let mut keys = BTreeMap::new();
    for seed in [1u8, 2u8] {
        let (key, verifying) = person(seed);
        let identity = IdentitySecret::from_rng(&rng).unwrap();
        let state = new_keys(&identity, Lifetime::default(), &rng).unwrap();
        bundles.push((verifying, key_bundle(&state).unwrap()));
        keys.insert(key, (verifying, state));
    }
    let reg = registry(&bundles).unwrap();
    let mut sessions: BTreeMap<Key, Session> = keys
        .into_iter()
        .map(|(key, (verifying, state))| {
            let session =
                Session::init(verifying, state, reg.clone(), &scheme_policy(SCHEME_V1)).unwrap();
            (key, session)
        })
        .collect();
    let (a, _) = person(1);
    let (b, _) = person(2);
    let env1 = sessions
        .get_mut(&a)
        .unwrap()
        .create(&view_of(&[a, b]), &DeviceSets::new(), &rng)
        .unwrap();
    let env2 = sessions
        .get_mut(&a)
        .unwrap()
        .update(&rng)
        .unwrap()
        .pop()
        .unwrap();
    (env1, env2)
}

#[test]
fn duplicate_chunk_replay_and_post_completion_replay_fail_closed() {
    let (env1, _) = sample_envelopes();
    let chunks = split(&env1, CHUNK_HEADER_BYTES + 32).unwrap();
    assert!(chunks.len() >= 2);

    let mut reassembly = Reassembly::default();
    assert!(reassembly.push(&chunks[0]).unwrap().is_none());

    // Replaying chunk 0 again must fail closed without advancing or corrupting state.
    assert_eq!(
        reassembly.push(&chunks[0]).unwrap_err(),
        WelcomeError::OutOfSequence {
            expected: 1,
            got: 0,
        }
    );

    let mut out = None;
    for chunk in &chunks[1..] {
        out = reassembly.push(chunk).unwrap();
    }
    // Runtime adjudication (lane C r2): Envelope no longer implements
    // PartialEq on current main; equality is checked on the canonical
    // CBOR encoding, which is the wire identity the split/reassembly
    // round-trip must preserve.
    let out = out.expect("reassembly completes on the final chunk");
    assert_eq!(encode_cbor(&out).unwrap(), encode_cbor(&env1).unwrap());

    // Replaying the final chunk after completion must fail closed.
    let total = u32::try_from(chunks.len()).unwrap();
    assert_eq!(
        reassembly.push(chunks.last().unwrap()).unwrap_err(),
        WelcomeError::OutOfSequence {
            expected: total,
            got: total - 1,
        }
    );
    assert!(reassembly.finish().is_ok());
}

#[test]
fn altered_chunk_bytes_rejected_before_buffering_and_does_not_corrupt_state() {
    let (env1, _) = sample_envelopes();
    let chunks = split(&env1, CHUNK_HEADER_BYTES + 32).unwrap();
    assert!(chunks.len() >= 2);

    let payload = b"authentic-bytes".to_vec();
    let altered_chunk = make_chunk(
        0,
        1,
        Hash::digest(&payload),
        Hash::digest(&payload),
        b"tampered--bytes".to_vec(),
    );

    let mut reassembly = Reassembly::default();
    assert_eq!(
        reassembly.push(&altered_chunk).unwrap_err(),
        WelcomeError::AlteredChunk { index: 0 }
    );

    // State must remain clean so the legitimate chunk stream still succeeds.
    let mut out = None;
    for chunk in &chunks {
        out = reassembly.push(chunk).unwrap();
    }
    // Envelope has no PartialEq on current main (see the sibling test
    // above): compare canonical CBOR encodings.
    let out = out.expect("reassembly completes on the final chunk");
    assert_eq!(encode_cbor(&out).unwrap(), encode_cbor(&env1).unwrap());
}

#[test]
fn whole_digest_mismatch_with_valid_chunk_checks_fails_with_altered_welcome() {
    let part0 = b"first-half-payload".to_vec();
    let part1 = b"second-half-payload".to_vec();
    let forged_whole_digest = Hash::digest(b"completely-different-welcome-bytes");

    let c0 = make_chunk(0, 2, forged_whole_digest, Hash::digest(&part0), part0);
    let c1 = make_chunk(1, 2, forged_whole_digest, Hash::digest(&part1), part1);

    let mut reassembly = Reassembly::default();
    assert!(reassembly.push(&c0).unwrap().is_none());
    assert_eq!(
        reassembly.push(&c1).unwrap_err(),
        WelcomeError::AlteredWelcome
    );
}

#[test]
fn cross_welcome_interleaving_and_total_tampering_fail_with_other_welcome() {
    let (env1, env2) = sample_envelopes();
    let chunks1 = split(&env1, CHUNK_HEADER_BYTES + 32).unwrap();
    let chunks2 = split(&env2, CHUNK_HEADER_BYTES + 32).unwrap();
    assert!(chunks1.len() >= 2);
    assert!(chunks2.len() >= 2);

    let mut reassembly = Reassembly::default();
    assert!(reassembly.push(&chunks1[0]).unwrap().is_none());
    assert_eq!(
        reassembly.push(&chunks2[1]).unwrap_err(),
        WelcomeError::OtherWelcome
    );

    // Same digest but altered declared total must also fail with OtherWelcome.
    let encoded_c0 = encode_cbor(&chunks1[0]).unwrap();
    assert!(!encoded_c0.is_empty());
    let part = b"tampered-total-part".to_vec();
    let mut mismatched_total = Reassembly::default();
    let whole_digest = Hash::digest(b"synthetic-whole");
    let first = make_chunk(0, 2, whole_digest, Hash::digest(&part), part.clone());
    let second_wrong_total = make_chunk(1, 3, whole_digest, Hash::digest(&part), part);
    assert!(mismatched_total.push(&first).unwrap().is_none());
    assert_eq!(
        mismatched_total.push(&second_wrong_total).unwrap_err(),
        WelcomeError::OtherWelcome
    );
}

#[test]
fn zero_total_oversized_chunk_and_declared_total_overflow_rejected_before_buffering() {
    let payload = b"abc".to_vec();
    let zero_total = make_chunk(
        0,
        0,
        Hash::digest(&payload),
        Hash::digest(&payload),
        payload.clone(),
    );
    let mut r1 = Reassembly::default();
    assert_eq!(r1.push(&zero_total).unwrap_err(), WelcomeError::NoChunks);

    let oversized_bytes = vec![0x5Au8; CHUNK_PAYLOAD_BYTES + 1];
    let oversized_chunk = make_chunk(
        0,
        1,
        Hash::digest(&oversized_bytes),
        Hash::digest(&oversized_bytes),
        oversized_bytes,
    );
    let mut r2 = Reassembly::default();
    assert_eq!(
        r2.push(&oversized_chunk).unwrap_err(),
        WelcomeError::ChunkTooLarge {
            index: 0,
            size: CHUNK_PAYLOAD_BYTES + 1,
        }
    );

    let absurd_total = make_chunk(
        0,
        u32::MAX,
        Hash::digest(&payload),
        Hash::digest(&payload),
        payload,
    );
    let mut r3 = Reassembly::default();
    assert_eq!(
        r3.push(&absurd_total).unwrap_err(),
        WelcomeError::WelcomeTooLarge { total: u32::MAX }
    );
}

#[test]
fn frame_cap_bounds_and_deterministic_split_replay_stability() {
    let (env1, _) = sample_envelopes();

    for too_small in [0usize, 1, CHUNK_HEADER_BYTES - 1, CHUNK_HEADER_BYTES] {
        assert_eq!(
            split(&env1, too_small).unwrap_err(),
            WelcomeError::FrameTooSmall(too_small)
        );
    }

    let first = split(&env1, CHUNK_HEADER_BYTES + 16).unwrap();
    let second = split(&env1, CHUNK_HEADER_BYTES + 16).unwrap();
    assert_eq!(first, second);
    assert!(first.len() >= 2);
}

#[test]
fn valid_digest_over_non_envelope_cbor_fails_with_decode_error() {
    let non_envelope_bytes = encode_cbor(&42u64).unwrap();
    let digest = Hash::digest(&non_envelope_bytes);
    let chunk = make_chunk(0, 1, digest, digest, non_envelope_bytes);

    let mut reassembly = Reassembly::default();
    assert!(matches!(
        reassembly.push(&chunk),
        Err(WelcomeError::Decode(_))
    ));
}

#[test]
fn cbor_wire_deserialization_rejects_unknown_fields() {
    let payload = b"welcome-wire-payload".to_vec();
    let digest = Hash::digest(&payload);
    let forged = RawChunkWithExtra {
        index: 0,
        total: 1,
        digest,
        check: digest,
        bytes: payload,
        smuggled_flag: true,
    };
    let encoded = encode_cbor(&forged).unwrap();
    assert!(decode_cbor::<Chunk, &[u8]>(encoded.as_slice()).is_err());
}
