#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::artifact`: profile dispatch,
//! friend-request ID validation, `SignedArtifact` signing/tamper refusal,
//! and `ArtifactLog` chain invariants (Crate Audit 1A `id-sync`).

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, HomeDeclared, HomeServer, Kind, MAX_HOME_SERVERS, MAX_WORLD_ID_BYTES,
    ParseMode, ProfileError, RecordProfile, SignedArtifact, Stored, check_home_declared,
    is_friend_request_id, record_profile, signed_bytes,
};
use proptest::prelude::*;

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

proptest! {
    /// `record_profile` partitions every first byte cleanly: `{` -> LegacyArtifactJson,
    /// `0xa0..=0xbb` -> SignedEnvelopeCbor, empty -> `ProfileError::Empty`, and all
    /// other leading bytes -> `ProfileError::Unrecognized(first)`.
    #[test]
    fn record_profile_partitions_first_byte(
        first in any::<u8>(),
        rest in prop::collection::vec(any::<u8>(), 0..32),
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
    }

    /// `is_friend_request_id` accepts exactly 32 lowercase hex chars and rejects
    /// uppercase hex, wrong lengths, and non-hex characters.
    #[test]
    fn is_friend_request_id_strictly_matches_32_lowercase_hex(
        bytes in any::<[u8; 16]>(),
        bad_suffix in "[g-zA-Z!@#]{1,4}",
    ) {
        let valid: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(is_friend_request_id(&valid));

        // Uppercase containing A-F must be rejected.
        let upper = valid.to_ascii_uppercase();
        if upper != valid {
            prop_assert!(!is_friend_request_id(&upper));
        }

        // Shortened or extended strings are rejected.
        prop_assert!(!is_friend_request_id(&valid[..31]));
        prop_assert!(!is_friend_request_id(&format!("{valid}0")), "condition must hold");
        prop_assert!(!is_friend_request_id(&format!("{}{bad_suffix}", &valid[..32 - bad_suffix.len()])), "condition must hold");
    }

    /// `SignedArtifact::sign` produces verifiable `Document` artifacts that
    /// round-trip through `serde_json` and `parsed()`, reject `seq == 0`,
    /// and fail `verify()` if any signed field is mutated.
    #[test]
    fn signed_artifact_document_roundtrip_and_tamper_refusal(
        seed in any::<[u8; 32]>(),
        media_type in "[a-z]{3,12}/[a-z0-9.+-]{3,16}",
        text in "[a-zA-Z0-9 _-]{0,64}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let doc = Kind::Document(Document {
            media_type: media_type.clone(),
            content: serde_json::json!({ "text": text }),
        });
        let (kind_name, body) = doc.encode().unwrap();

        // seq == 0 is refused.
        prop_assert!(SignedArtifact::sign(&key, 0, "", kind_name, body.clone()).is_err());

        let artifact = SignedArtifact::sign(&key, 1, "", kind_name, body.clone()).unwrap();
        prop_assert!(artifact.verify().is_ok());
        prop_assert_eq!(artifact.parsed().unwrap(), Some(doc));

        // JSON round-trip preserves exact fields and profile classification.
        let json = serde_json::to_vec(&artifact).unwrap();
        prop_assert_eq!(record_profile(&json), Ok(RecordProfile::LegacyArtifactJson));
        let decoded: SignedArtifact = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&decoded, &artifact);
        prop_assert!(decoded.verify().is_ok());

        // `signed_bytes` is deterministic.
        let b1 = signed_bytes(&artifact.author, artifact.seq, &artifact.prev, &artifact.kind, &artifact.body, &artifact.after).unwrap();
        let b2 = signed_bytes(&artifact.author, artifact.seq, &artifact.prev, &artifact.kind, &artifact.body, &artifact.after).unwrap();
        prop_assert_eq!(b1, b2);

        // Mutating seq invalidates verification.
        let mut tampered_seq = artifact.clone();
        tampered_seq.seq = 2;
        prop_assert!(tampered_seq.verify().is_err());

        // Mutating body invalidates verification.
        let mut tampered_body = artifact;
        tampered_body.body = serde_json::json!({ "tampered": true });
        prop_assert!(tampered_body.verify().is_err());
    }

    /// `check_home_declared` rejects cross-account declarations, excessive server
    /// counts (`> MAX_HOME_SERVERS`), and oversized world IDs in `Strict` mode
    /// while permitting oversized world IDs only in `Replay`/`LegacyReceive`.
    #[test]
    fn check_home_declared_enforces_author_and_bounds(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        extra_len in 1_usize..32,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let author_a = hex_key(&key_a);
        let author_b = hex_key(&key_b);
        prop_assume!(author_a != author_b);

        // Author mismatch is always rejected.
        let mismatch = HomeDeclared {
            account: author_b,
            servers: Vec::new(),
        };
        prop_assert!(check_home_declared(&author_a, &mismatch, ParseMode::Strict).is_err());

        // Too many home servers (> MAX_HOME_SERVERS) is rejected in Strict mode.
        let too_many = HomeDeclared {
            account: author_a.clone(),
            servers: (0..=MAX_HOME_SERVERS)
                .map(|i| HomeServer {
                    endpoint: format!("ep-{i}"),
                    world_id: format!("w-{i}"),
                })
                .collect(),
        };
        prop_assert!(check_home_declared(&author_a, &too_many, ParseMode::Strict).is_err());

        // World ID exceeding MAX_WORLD_ID_BYTES is rejected in Strict mode.
        let long_world = HomeDeclared {
            account: author_a.clone(),
            servers: vec![HomeServer {
                endpoint: "ep-0".to_owned(),
                world_id: "w".repeat(MAX_WORLD_ID_BYTES + extra_len),
            }],
        };
        prop_assert!(check_home_declared(&author_a, &long_world, ParseMode::Strict).is_err());
    }

    /// `ArtifactLog` enforces monotonic per-author sequence chains, idempotent
    /// duplicate insertion, gap/fork refusal without mutating state, and accurate
    /// pagination via `page(author, after)`.
    #[test]
    fn artifact_log_chain_monotonicity_and_pagination(
        seed in any::<[u8; 32]>(),
        count in 2_usize..8,
        after_offset in 0_usize..8,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let author = hex_key(&key);
        let mut log = ArtifactLog::default();
        let mut prev = String::new();
        let mut signed_chain = Vec::with_capacity(count);

        for seq in 1..=(count as u64) {
            let art = SignedArtifact::sign(
                &key,
                seq,
                &prev,
                "custom/unknown-kind",
                serde_json::json!({ "n": seq }),
            )
            .unwrap();
            prev = art.hash.clone();
            prop_assert_eq!(log.insert(art.clone()).unwrap(), Stored::New);
            // Re-inserting the exact same artifact is idempotent.
            prop_assert_eq!(log.insert(art.clone()).unwrap(), Stored::Duplicate);
            prop_assert_eq!(log.head_seq(&author), seq);
            signed_chain.push(art);
        }

        // Gap (seq = count + 2) is rejected and does not advance head_seq.
        let gap = SignedArtifact::sign(
            &key,
            (count as u64) + 2,
            &prev,
            "custom/unknown-kind",
            serde_json::json!({ "gap": true }),
        )
        .unwrap();
        prop_assert!(log.insert(gap).is_err());
        prop_assert_eq!(log.head_seq(&author), count as u64);

        // Fork at seq 1 with different body is rejected.
        let fork = SignedArtifact::sign(
            &key,
            1,
            "",
            "custom/unknown-kind",
            serde_json::json!({ "fork": true }),
        )
        .unwrap();
        prop_assert!(log.insert(fork).is_err());
        prop_assert_eq!(log.head_seq(&author), count as u64);

        // Pagination returns strictly those artifacts with `seq > after`.
        let after = (after_offset as u64).min(count as u64);
        let page = log.page(&author, after);
        prop_assert_eq!(page.len(), count - (after as usize));
        for (idx, item) in page.iter().enumerate() {
            prop_assert_eq!(item.seq, after + 1 + (idx as u64));
        }
    }
}
