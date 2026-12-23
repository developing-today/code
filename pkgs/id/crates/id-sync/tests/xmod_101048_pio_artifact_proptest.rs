//! Property-based tests for `id_sync::pio` and `id_sync::artifact`.
//!
//! Run ID: `20261223-101048` (Rank 3 slice `pio_artifact`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, Kind, ProfileError, RecordProfile, SignedArtifact, Stored,
    is_friend_request_id, record_profile,
};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

proptest! {
    #[test]
    fn pio_overlap_is_symmetric_and_epoch_isolated(
        ns in "[a-z0-9_-]{1,16}",
        topic in "[a-z0-9_-]{1,16}",
        cap_a in prop::collection::vec(any::<u8>(), 1..=32),
        cap_b in prop::collection::vec(any::<u8>(), 1..=32),
        epoch in 0u64..=(u64::MAX - 1),
    ) {
        let interest = Interest {
            namespace: ns,
            topic,
        };
        let hash_a = read_cap_hash(&cap_a);
        let hash_b = read_cap_hash(&cap_b);

        let ann_a = PioAnnouncement::new(&interest, &hash_a, epoch);
        let ann_b = PioAnnouncement::new(&interest, &hash_b, epoch);

        let ab = overlap(&[(interest.clone(), hash_a)], &[ann_b], epoch);
        let ba = overlap(&[(interest.clone(), hash_b)], &[ann_a], epoch);
        prop_assert_eq!(ab.clone(), ba);

        if cap_a == cap_b {
            prop_assert_eq!(ab, vec![bind_hash(&interest, &hash_a)]);
        }

        // Different epoch never overlaps even for identical interest + capability.
        let wrong_epoch = overlap(&[(interest, hash_a)], &[ann_a], epoch + 1);
        prop_assert!(wrong_epoch.is_empty());
    }

    #[test]
    fn pio_reconcile_computes_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..=24),
        leaf_size in 1u64..=8u64,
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
    fn artifact_record_profile_and_friend_request_id_contract(
        first in any::<u8>(),
        rest in prop::collection::vec(any::<u8>(), 0..=16),
        req_hex in "[0-9a-f]{32}",
    ) {
        prop_assert_eq!(record_profile(&[]), Err(ProfileError::Empty));

        let mut buf = Vec::with_capacity(1 + rest.len());
        buf.push(first);
        buf.extend_from_slice(&rest);
        match first {
            b'{' => prop_assert_eq!(record_profile(&buf), Ok(RecordProfile::LegacyArtifactJson)),
            0xa0..=0xbb => prop_assert_eq!(record_profile(&buf), Ok(RecordProfile::SignedEnvelopeCbor)),
            other => prop_assert_eq!(record_profile(&buf), Err(ProfileError::Unrecognized(other))),
        }

        prop_assert!(is_friend_request_id(&req_hex));
        let upper = req_hex.to_uppercase();
        if upper != req_hex {
            prop_assert!(!is_friend_request_id(&upper));
        }
        prop_assert!(!is_friend_request_id(&req_hex[..31]));
    }

    #[test]
    fn artifact_log_inserts_valid_chain_and_is_idempotent_on_duplicate(
        seed in any::<[u8; 32]>(),
        media_type in "[a-z]+/[a-z0-9.+-]+",
        payload_text in "[a-zA-Z0-9 _-]{0,64}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut log = ArtifactLog::default();
        let kind = Kind::Document(Document {
            media_type,
            content: serde_json::Value::String(payload_text),
        });
        let (kind_name, body) = kind
            .encode()
            .map_err(|err| TestCaseError::fail(format!("Kind::encode failed: {err}")))?;

        let art1 = SignedArtifact::sign(&key, 1, "", kind_name, body)
            .map_err(|err| TestCaseError::fail(format!("SignedArtifact::sign failed: {err}")))?;
        prop_assert!(art1.verify().is_ok());

        let author = art1.author.clone();
        let first = log
            .insert(art1.clone())
            .map_err(|err| TestCaseError::fail(format!("insert 1 failed: {err}")))?;
        prop_assert_eq!(first, Stored::Added);
        prop_assert_eq!(log.head_seq(&author), 1);

        let dup = log
            .insert(art1)
            .map_err(|err| TestCaseError::fail(format!("insert dup failed: {err}")))?;
        prop_assert_eq!(dup, Stored::Duplicate);
        prop_assert_eq!(log.page(&author, 0).len(), 1);
    }
}
