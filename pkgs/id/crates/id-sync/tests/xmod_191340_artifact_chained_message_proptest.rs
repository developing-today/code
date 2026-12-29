//! Cross-module property-based tests for `artifact` and `chained_message`
//! (`id-sync` audit batch `20261223-191340`).

use ed25519_dalek::SigningKey;
use id_sync::artifact::{
    ArtifactLog, Document, Kind, RecordProfile, SignedArtifact, Stored, Tag, record_profile,
};
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet,
    MAX_INLINE_CONTENT_BYTES, RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain,
    relay_refusal,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A `SignedArtifact` serialized to JSON classifies as `RecordProfile::LegacyArtifactJson`,
    /// wraps cleanly inside `ChainedContent::Inline`, verifies end-to-end, and deduplicates
    /// idempotently in `DedupeSet`.
    #[test]
    fn signed_artifact_json_wrapped_in_chained_envelope_roundtrips_and_dedupes(
        author_seed in any::<[u8; 32]>(),
        group_name in "[a-z0-9_-]{1,24}",
        tag_name in "[a-z0-9_-]{1,24}",
        tag_val in "[a-zA-Z0-9 _-]{1,48}",
        at in 1u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&author_seed);
        let log = ArtifactLog::default();
        let kind = Kind::Tag(Tag {
            // Production requires a tag's subject to be a 64-char lowercase
            // hex hash (artifact.rs is_hash, "a tag names its subject by
            // hash"); use the author key's hex as the subject hash.
            subject: key
                .verifying_key()
                .to_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            name: tag_name,
            value: Some(tag_val),
        });
        let artifact = log
            .sign(&key, &kind)
            .map_err(|e| TestCaseError::fail(format!("ArtifactLog::sign failed: {e}")))?;
        prop_assert!(artifact.verify().is_ok());

        let json_bytes = serde_json::to_vec(&artifact)
            .map_err(|e| TestCaseError::fail(format!("json encode failed: {e}")))?;
        prop_assert!(json_bytes.len() <= MAX_INLINE_CONTENT_BYTES);
        prop_assert_eq!(record_profile(&json_bytes), Ok(RecordProfile::LegacyArtifactJson));

        let envelope = ChainedEnvelope::signed(
            &key,
            &group_name,
            1,
            Vec::new(),
            CHAINED_MESSAGE_KIND,
            ChainedContent::Inline {
                bytes: json_bytes.clone(),
            },
            at,
        )
        .map_err(|e| TestCaseError::fail(format!("ChainedEnvelope::signed failed: {e}")))?;
        prop_assert!(envelope.verify().is_ok());

        let msg_id = envelope
            .message_id()
            .map_err(|e| TestCaseError::fail(format!("message_id failed: {e}")))?;

        let mut dedupe = DedupeSet::new();
        let first = dedupe
            .observe(&envelope)
            .map_err(|e| TestCaseError::fail(format!("first observe failed: {e}")))?;
        let second = dedupe
            .observe(&envelope)
            .map_err(|e| TestCaseError::fail(format!("second observe failed: {e}")))?;
        prop_assert!(first);
        prop_assert!(!second);
        prop_assert!(dedupe.contains(&msg_id));
        prop_assert_eq!(dedupe.len(), 1);

        if let ChainedContent::Inline { bytes } = &envelope.content {
            let decoded: SignedArtifact = serde_json::from_slice(bytes)
                .map_err(|e| TestCaseError::fail(format!("json decode failed: {e}")))?;
            prop_assert_eq!(decoded.hash.clone(), artifact.hash);
            prop_assert!(decoded.verify().is_ok());
        } else {
            return Err(TestCaseError::fail("expected Inline content"));
        }
    }

    /// Appending distinct relay hops to a `RelayedMessage` preserves `check_hops` and
    /// `check_hop_chain`, detects `AlreadyInChain` for prior relays, and enforces `CapReached`.
    #[test]
    fn relayed_message_hop_chain_and_refusal_bounds(
        origin_seed in any::<[u8; 32]>(),
        relay_seeds in proptest::collection::vec(any::<[u8; 32]>(), 4..=4),
        group_name in "[a-z0-9]{2,16}",
        base_at in 100u64..100_000u64,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay_keys: Vec<SigningKey> = relay_seeds
            .iter()
            .map(SigningKey::from_bytes)
            .collect();
        // Ensure all 4 relay public keys are distinct.
        let unique_pks: std::collections::BTreeSet<[u8; 32]> = relay_keys
            .iter()
            .map(|k| k.verifying_key().to_bytes())
            .collect();
        prop_assume!(unique_pks.len() == 4);

        let log = ArtifactLog::default();
        let art = log
            .sign(
                &origin_sk,
                &Kind::Document(Document {
                    media_type: "text/plain".to_owned(),
                    content: serde_json::json!({"msg": group_name}),
                }),
            )
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
        let payload = serde_json::to_vec(&art)
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;

        let env = ChainedEnvelope::signed(
            &origin_sk,
            &group_name,
            1,
            Vec::new(),
            CHAINED_MESSAGE_KIND,
            ChainedContent::Inline { bytes: payload },
            base_at,
        )
        .map_err(|e| TestCaseError::fail(format!("envelope sign failed: {e}")))?;

        let mut relayed = RelayedMessage::new(env);
        let msg_id = relayed
            .message_id()
            .map_err(|e| TestCaseError::fail(format!("message_id failed: {e}")))?;

        for (idx, rk) in relay_keys.iter().enumerate() {
            let hop = relayed
                .append_hop(rk, base_at + 1 + idx as u64)
                .map_err(|e| TestCaseError::fail(format!("append_hop {idx} failed: {e}")))?;
            prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
            prop_assert_eq!(
                relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
        }

        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, DEFAULT_MAX_HOPS - 1).is_err());

        // At cap (4 == DEFAULT_MAX_HOPS), an unseen relay hits CapReached.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "unseen-relay-id", DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
    }

    /// `ArtifactLog` insert/duplicate idempotence, `page(author, after)` tail slicing,
    /// and `DedupeSet::with_capacity` FIFO eviction accounting stay consistent.
    #[test]
    fn artifact_log_page_idempotence_and_dedupe_eviction_bound(
        author_seed in any::<[u8; 32]>(),
        count in 3usize..10usize,
        cap in 1usize..4usize,
        after in 0u64..5u64,
    ) {
        let key = SigningKey::from_bytes(&author_seed);
        let mut log = ArtifactLog::default();
        let mut dedupe = DedupeSet::with_capacity(cap);
        let mut author_hex = String::new();

        for i in 1..=count {
            let art = log
                .sign(
                    &key,
                    &Kind::Tag(Tag {
                        // Tag subjects must be a 64-char lowercase hex hash
                        // (artifact.rs is_hash); use the author key's hex.
                        subject: key
                            .verifying_key()
                            .to_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect(),
                        name: "k".to_owned(),
                        value: Some(format!("v-{i}")),
                    }),
                )
                .map_err(|e| TestCaseError::fail(format!("sign {i} failed: {e}")))?;
            author_hex = art.author.clone();

            let first = log
                .insert(art.clone())
                .map_err(|e| TestCaseError::fail(format!("insert {i} failed: {e}")))?;
            let dup = log
                .insert(art.clone())
                .map_err(|e| TestCaseError::fail(format!("dup insert {i} failed: {e}")))?;
            prop_assert_eq!(first, Stored::New);
            prop_assert_eq!(dup, Stored::Duplicate);

            let bytes = serde_json::to_vec(&art)
                .map_err(|e| TestCaseError::fail(format!("json {i} failed: {e}")))?;
            let env = ChainedEnvelope::signed(
                &key,
                "grp",
                i as u64,
                Vec::new(),
                CHAINED_MESSAGE_KIND,
                ChainedContent::Inline { bytes },
                1_000 + i as u64,
            )
            .map_err(|e| TestCaseError::fail(format!("env {i} failed: {e}")))?;
            let observed = dedupe
                .observe(&env)
                .map_err(|e| TestCaseError::fail(format!("observe {i} failed: {e}")))?;
            prop_assert!(observed);
        }

        prop_assert_eq!(log.head_seq(&author_hex), count as u64);
        let page = log.page(&author_hex, after);
        let expected_len = count.saturating_sub(after as usize);
        prop_assert_eq!(page.len(), expected_len);
        for (idx, item) in page.iter().enumerate() {
            prop_assert_eq!(item.seq, after + 1 + idx as u64);
        }

        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.len() <= cap);
        let expected_evicted = count.saturating_sub(cap) as u64;
        prop_assert_eq!(dedupe.evicted(), expected_evicted);
    }
}
