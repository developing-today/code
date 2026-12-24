//! Cross-module property-based tests for `wire_frame`, `pio`, and `artifact`
//! (Run 33, 20261223-131521).
//!
//! Covers:
//! - `FrameV1` canonical encode/decode round-trip, `FrameKind` wire bijectivity,
//!   reserved extension `0` rejection, and `carrier::{wrap, unwrap}` round-trip
//!   across `Stream`, `Message`, `Text`, and `IdBundle`.
//! - `pio::{bind_hash, PioAnnouncement, overlap}` epoch isolation, symmetry, and
//!   length-prefixed domain separation; `pio::reconcile` exact symmetric difference.
//! - `artifact::{ArtifactLog, Kind::Document, SignedArtifact}` signing, verification,
//!   idempotent replay, and `record_profile` detection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::artifact::{ArtifactLog, Document, Kind, RecordProfile, Stored, record_profile};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_wire_frame_roundtrip_carriers_and_reserved_extension(
        kind_raw in 0u16..7u16,
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in proptest::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_kind in 1u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let kind = FrameKind::from_wire(kind_raw).unwrap();
        prop_assert_eq!(kind.wire(), kind_raw);

        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: kind_raw,
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(ext_kind, ext_val.clone())],
            payload,
        };
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), frame.clone());
        prop_assert_eq!(decoded.endpoint_kind().unwrap(), kind);
        prop_assert_eq!(decoded.extension(ext_kind).unwrap(), Some(ext_val.as_slice()));

        // Every carrier class must round-trip the exact frame bytes.
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &encoded).unwrap();
            let unwrapped = unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(unwrapped, encoded.clone());
        }

        // Extension kind 0 is strictly reserved and rejected on encode.
        let mut bad = frame;
        bad.extensions.push((0, vec![1, 2]));
        prop_assert_eq!(bad.encode(), Err(FrameError::ReservedExtension));

        // Registered carrier table sanity.
        prop_assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(security_tier_of("quic"), Some(3));
        prop_assert_eq!(security_tier_of("unknown-carrier-x"), None);
    }

    #[test]
    fn prop_pio_overlap_symmetry_epoch_isolation_and_domain_separation(
        ns in "[a-z]{1,8}",
        topic in "[a-z]{1,8}",
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 0u64..1_000u64,
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);
        let interest = Interest {
            namespace: ns.clone(),
            topic: topic.clone(),
        };

        // Length-prefixed boundary check: ("ab", "c") != ("a", "bc")
        let split_a = Interest {
            namespace: format!("{ns}a"),
            topic: format!("b{topic}"),
        };
        let split_b = Interest {
            namespace: format!("{ns}ab"),
            topic: topic.clone(),
        };
        prop_assert_ne!(bind_hash(&split_a, &cap_hash_a), bind_hash(&split_b, &cap_hash_a));

        let ann_same = PioAnnouncement::new(&interest, &cap_hash_a, epoch);
        let ann_other_epoch = PioAnnouncement::new(&interest, &cap_hash_a, epoch.wrapping_add(1));

        let mine = vec![(interest.clone(), cap_hash_a)];
        let shared = overlap(&mine, &[ann_same, ann_other_epoch], epoch);
        prop_assert_eq!(shared, vec![bind_hash(&interest, &cap_hash_a)]);

        // Wrong epoch yields zero overlap.
        let wrong_epoch = overlap(&mine, &[ann_other_epoch], epoch);
        prop_assert!(wrong_epoch.is_empty());

        // Different capabilities do not overlap when their hashes differ.
        if cap_hash_a != cap_hash_b {
            let ann_b = PioAnnouncement::new(&interest, &cap_hash_b, epoch);
            prop_assert!(overlap(&mine, &[ann_b], epoch).is_empty());
        }
    }

    #[test]
    fn prop_pio_reconcile_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..32),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..32),
        leaf_size in 1u64..8u64,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_local);
        prop_assert_eq!(rec.only_remote, expected_remote);
        prop_assert!(rec.rounds >= 1);
    }

    #[test]
    fn prop_artifact_log_sign_verify_replay_and_profile_detection(
        seed in any::<[u8; 32]>(),
        payloads in prop::collection::vec("[a-z0-9 ]{1,32}", 1..6),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut log = ArtifactLog::default();
        let mut author = String::new();

        for (idx, text) in payloads.iter().enumerate() {
            let kind = Kind::Document(Document {
                media_type: "text/plain".to_owned(),
                content: serde_json::Value::String(text.clone()),
            });
            let art = log.sign(&key, &kind).unwrap();
            prop_assert!(art.verify().is_ok());
            author = art.author.clone();

            let json_bytes = serde_json::to_vec(&art).unwrap();
            prop_assert_eq!(record_profile(&json_bytes).unwrap(), RecordProfile::LegacyArtifactJson);

            let first = log.insert(art.clone()).unwrap();
            prop_assert_eq!(first, Stored::Added);
            let dup = log.insert(art).unwrap();
            prop_assert_eq!(dup, Stored::AlreadyHave);
            prop_assert_eq!(log.head_seq(&author), (idx as u64) + 1);
        }

        let full_page = log.page(&author, 0);
        prop_assert_eq!(full_page.len(), payloads.len());
    }
}
