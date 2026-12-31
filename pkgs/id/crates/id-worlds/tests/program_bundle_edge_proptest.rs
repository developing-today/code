//! Edge-case property-based tests for `id_worlds::program_bundle`.
//!
//! Exercises export/encode/decode/record roundtrips, framing corruption and
//! truncation refusal, single-bit payload tampering detection, strict tagged
//! `Viewer` serde rejection of unknown/duplicate fields, `ProgramIdentity`
//! channel equivalence, and empty-payload / oversized-name rejection.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, BundleError, MAX_NAME_BYTES, ProgramBundle, ProgramIdentity, ProgramSpec, Viewer,
    export,
};
use proptest::prelude::*;

fn basic_spec<'a>(
    name: &'a str,
    version: u64,
    licence: Option<&'a str>,
    description: Option<&'a str>,
) -> ProgramSpec<'a> {
    ProgramSpec {
        name,
        version,
        licence,
        description,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_export_encode_decode_and_record_roundtrip(
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,24}",
        version in 1u64..=10_000u64,
        payload in proptest::collection::vec(any::<u8>(), 1..=2048),
        licence in proptest::option::of("[A-Za-z0-9 .-]{1,32}"),
        description in proptest::option::of("[A-Za-z0-9 .,_-]{1,64}"),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let spec = basic_spec(&name, version, licence.as_deref(), description.as_deref());
        let Ok(bundle) = export(payload.clone(), spec, &key) else {
            prop_assert!(false, "valid export should succeed");
            unreachable!();
        };

        let wire = bundle.to_bytes();
        prop_assert!(wire.starts_with(BUNDLE_MAGIC));

        let Ok(decoded) = ProgramBundle::decode(&wire) else {
            prop_assert!(false, "encoded bundle should decode cleanly");
            unreachable!();
        };
        prop_assert_eq!(decoded.identity(), bundle.identity());
        prop_assert_eq!(decoded.payload(), payload.as_slice());
        prop_assert_eq!(decoded.bundle_signature(), bundle.bundle_signature());

        let record = bundle.record();
        prop_assert!(record.describes(&decoded));
        let Ok(rec_manifest) = record.verify() else {
            prop_assert!(false, "bundle record should verify offline");
            unreachable!();
        };
        prop_assert_eq!(&rec_manifest, decoded.manifest());
    }

    #[test]
    fn prop_decode_rejects_corrupted_magic_or_truncated_wire(
        key_seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=256),
        magic_pos in 0usize..BUNDLE_MAGIC.len(),
        trunc_ratio in 0usize..100usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let Ok(bundle) = export(payload, basic_spec("demo", 1, None, None), &key) else {
            prop_assert!(false, "export failed");
            unreachable!();
        };
        let wire = bundle.to_bytes();

        let mut bad_magic = wire.clone();
        bad_magic[magic_pos] ^= 0xFF;
        let err = ProgramBundle::decode(&bad_magic);
        prop_assert!(matches!(err, Err(BundleError::Framing(_))));

        let cut = wire.len().saturating_mul(trunc_ratio) / 100;
        if cut < wire.len() {
            prop_assert!(ProgramBundle::decode(&wire[..cut]).is_err());
        }
    }

    #[test]
    fn prop_decode_rejects_single_bit_flip_in_payload(
        key_seed in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=512),
        flip_idx_raw in 0usize..512usize,
        bit in 0u8..8u8,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload_len = payload.len();
        let Ok(bundle) = export(payload, basic_spec("tamper", 1, None, None), &key) else {
            prop_assert!(false, "export failed");
            unreachable!();
        };
        let mut wire = bundle.to_bytes();
        let payload_start = wire.len().saturating_sub(payload_len);
        let target_idx = payload_start.saturating_add(flip_idx_raw % payload_len);
        wire[target_idx] ^= 1u8 << bit;

        match ProgramBundle::decode(&wire) {
            Err(err @ BundleError::ContentHash { .. }) => {
                prop_assert_eq!(err.check(), "content_hash");
            }
            other => prop_assert!(false, "expected ContentHash, got {other:?}"),
        }
    }

    #[test]
    fn prop_viewer_serde_roundtrip_and_strict_unknown_field_rejection(
        pid in any::<u64>(),
        role in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let variants = [
            Viewer::Seat { pid },
            Viewer::Role {
                pid,
                role: role.clone(),
            },
            Viewer::Spectator,
            Viewer::PublicArchive,
        ];
        for v in &variants {
            let Ok(encoded) = serde_json::to_string(v) else {
                prop_assert!(false, "Viewer serialize failed");
                unreachable!();
            };
            let Ok(decoded) = serde_json::from_str::<Viewer>(&encoded) else {
                prop_assert!(false, "Viewer deserialize failed");
                unreachable!();
            };
            prop_assert_eq!(&decoded, v);
        }

        let bad_spectator = format!(r#"{{"kind":"spectator","pid":{pid}}}"#);
        prop_assert!(serde_json::from_str::<Viewer>(&bad_spectator).is_err());

        let bad_archive = format!(r#"{{"kind":"public_archive","role":"{role}"}}"#);
        prop_assert!(serde_json::from_str::<Viewer>(&bad_archive).is_err());

        let bad_seat = format!(r#"{{"kind":"seat","pid":{pid},"role":"{role}"}}"#);
        prop_assert!(serde_json::from_str::<Viewer>(&bad_seat).is_err());

        let dup_kind = r#"{"kind":"spectator","kind":"spectator"}"#;
        prop_assert!(serde_json::from_str::<Viewer>(dup_kind).is_err());
    }

    #[test]
    fn prop_program_identity_same_channel_equivalence(
        author_a in "[0-9a-f]{64}",
        author_b in "[0-9a-f]{64}",
        name_a in "[a-z0-9-]{1,16}",
        name_b in "[a-z0-9-]{1,16}",
        v1 in any::<u64>(),
        v2 in any::<u64>(),
    ) {
        let id1 = ProgramIdentity {
            author: author_a.clone(),
            name: name_a.clone(),
            version: v1,
            content_hash: "00".repeat(32),
        };
        let id2 = ProgramIdentity {
            author: author_a,
            name: name_a,
            version: v2,
            content_hash: "ff".repeat(32),
        };
        let id3 = ProgramIdentity {
            author: author_b,
            name: name_b,
            version: v1,
            content_hash: "00".repeat(32),
        };
        prop_assert!(id1.same_channel(&id1));
        prop_assert!(id1.same_channel(&id2));
        prop_assert!(id2.same_channel(&id1));
        prop_assert_eq!(id1.same_channel(&id3), id3.same_channel(&id1));
    }

    #[test]
    fn prop_export_rejects_empty_payload_and_oversized_name(
        key_seed in any::<[u8; 32]>(),
        extra in 1usize..=32usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        match export(Vec::new(), basic_spec("empty", 1, None, None), &key) {
            Err(err @ BundleError::Payload(_)) => prop_assert_eq!(err.check(), "payload"),
            other => prop_assert!(false, "expected Payload error, got {other:?}"),
        }

        let long_name = "a".repeat(MAX_NAME_BYTES.saturating_add(extra));
        match export(vec![1, 2, 3], basic_spec(&long_name, 1, None, None), &key) {
            Err(err @ BundleError::Manifest(_)) => prop_assert_eq!(err.check(), "manifest"),
            other => prop_assert!(false, "expected Manifest error, got {other:?}"),
        }
    }
}
