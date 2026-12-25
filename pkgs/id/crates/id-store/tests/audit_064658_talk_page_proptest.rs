//! Property-based tests for `id_store::talk_page` (audit run 2026-12-25T06:46:58Z).
//!
//! Covers `TalkPost` signing/verification/canonical-CBOR round-trips, `BodyMaterial`
//! salted commitment determinism, `ChangeKind` / `RedactionReason` token bijections,
//! `ChangelogEntry` hash-chain verification & tamper rejection, and post redaction
//! preserving `post_id`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_store::talk_page::{
    BodyMaterial, ChangeKind, ChangelogEntry, EntryDraft, MAX_OBJECT_ID_BYTES, PostDraft,
    Redaction, RedactionReason, RedactionTarget, Rendered, SignedEntry, TalkPost, render_post,
    verify_chain,
};
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

#[test]
fn change_kind_and_redaction_reason_token_bijections() {
    for kind in ChangeKind::ALL {
        assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
    }
    assert_eq!(ChangeKind::from_token("nonexistent_kind"), None);

    for reason in RedactionReason::ALL {
        assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
    }
    assert_eq!(RedactionReason::from_token("nonexistent_reason"), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_body_material_canonical_roundtrip_and_commitment(
        body in "[a-zA-Z0-9 _.-]{1,128}",
        salt in any::<[u8; 32]>(),
    ) {
        let mat = BodyMaterial::from_parts(body.clone(), salt).expect("valid body material");
        prop_assert_eq!(mat.body(), body.as_str());
        prop_assert_eq!(mat.salt(), &salt);

        let bytes = mat.canonical_bytes().expect("canonical_bytes");
        let decoded = BodyMaterial::from_canonical_bytes(&bytes).expect("from_canonical_bytes");
        prop_assert_eq!(&decoded, &mat);
        prop_assert_eq!(
            decoded.commitment().expect("decoded commitment"),
            mat.commitment().expect("original commitment"),
        );
    }

    #[test]
    fn prop_talk_post_sign_verify_and_canonical_roundtrip(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(any::<u8>(), 1..=32),
        authored_at in any::<u64>(),
        received_at in any::<u64>(),
        body in "[a-zA-Z0-9 ,.!?]{1,128}",
    ) {
        let key = signing_key_from_seed(seed);
        let post = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body.clone(),
            },
            &key,
        )
        .expect("sign TalkPost");

        prop_assert!(post.verify().is_ok());
        prop_assert_eq!(post.object_id(), object_id.as_slice());
        prop_assert_eq!(post.authored_at(), authored_at);
        prop_assert_eq!(post.body(), Some(body.as_str()));

        let id_before = post.post_id().expect("post_id");
        let bytes = post.canonical_bytes().expect("canonical_bytes");
        let mut decoded = TalkPost::from_canonical_bytes(&bytes).expect("decode TalkPost");
        prop_assert!(decoded.verify().is_ok());
        prop_assert_eq!(decoded.post_id().expect("decoded post_id"), id_before);

        if let Some(mat) = post.body_material().expect("body_material") {
            decoded
                .attach_body_material(mat)
                .expect("attach matching body material");
            prop_assert_eq!(decoded.body(), Some(body.as_str()));
        }

        let received = post.receive(received_at);
        prop_assert_eq!(received.received_at(), received_at);
        prop_assert_eq!(received.post().post_id().expect("received post_id"), id_before);
    }

    #[test]
    fn prop_talk_post_rejects_oversized_object_id(
        seed in any::<[u8; 32]>(),
        extra in 1usize..=32,
    ) {
        let key = signing_key_from_seed(seed);
        let res = TalkPost::sign(
            PostDraft {
                object_id: vec![0xAA; MAX_OBJECT_ID_BYTES + extra],
                parent_post_id: None,
                supersedes: None,
                authored_at: 1,
                body: "hello".to_owned(),
            },
            &key,
        );
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_changelog_chain_verifies_and_detects_foreign_or_gap(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=24),
        chain_len in 1usize..=6,
    ) {
        let key = signing_key_from_seed(seed);
        let mut entries: Vec<ChangelogEntry> = Vec::with_capacity(chain_len);

        for i in 0..chain_len {
            let ts = u64::try_from(1_000 + i).expect("ts fits u64");
            let draft = if let Some(prev) = entries.last() {
                EntryDraft::after(prev, ChangeKind::Edit, ts)
                    .expect("after draft")
                    .with_summary(format!("edit-{i}"))
            } else {
                EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, ts)
                    .with_summary("genesis")
            };
            let signed = SignedEntry::sign(draft, &key).expect("sign entry");
            prop_assert!(signed.verify().is_ok());
            let entry = signed.receive(ts + 10);
            prop_assert!(entry.verify().is_ok());
            entries.push(entry);
        }

        let head = verify_chain(&object_id, None, &entries)
            .expect("valid chain")
            .expect("non-empty chain produces checkpoint");
        let last_seq = u64::try_from(chain_len - 1).expect("seq fits u64");
        prop_assert_eq!(head.seq, last_seq);
        prop_assert_eq!(head.hash, entries.last().expect("last").entry_hash().expect("hash"));

        // Foreign object_id must be rejected.
        let mut other_obj = object_id.clone();
        other_obj[0] ^= 0xFF;
        prop_assert!(verify_chain(&other_obj, None, &entries).is_err());

        // Dropping the first entry from a 2+ chain creates a sequence gap.
        if entries.len() >= 2 {
            prop_assert!(verify_chain(&object_id, None, &entries[1..]).is_err());
        }
    }

    #[test]
    fn prop_post_redaction_preserves_post_id_and_renders_tombstone(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=16),
        body in "[a-zA-Z0-9 ]{1,64}",
        reason_idx in 0usize..6usize,
    ) {
        let key = signing_key_from_seed(seed);
        let reason = RedactionReason::ALL[reason_idx];
        let post = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at: 100,
                body,
            },
            &key,
        )
        .expect("sign post");
        let original_id = post.post_id().expect("post_id");

        let redact_draft = EntryDraft::genesis(object_id, ChangeKind::Redact, 200)
            .with_redaction(Redaction {
                target: RedactionTarget::Post(original_id),
                reason,
            });
        let redact_entry = SignedEntry::sign(redact_draft, &key)
            .expect("sign redact")
            .receive(210);

        let stripped = post.redacted(&redact_entry).expect("redacted post");
        prop_assert!(stripped.body().is_none());
        prop_assert_eq!(stripped.post_id().expect("stripped post_id"), original_id);

        let rendered = render_post(&stripped, Some(&redact_entry)).expect("render_post");
        match rendered {
            Rendered::Removed(tombstone) => {
                prop_assert_eq!(tombstone.target, RedactionTarget::Post(original_id));
                prop_assert_eq!(tombstone.reason, reason);
            }
            Rendered::Text(_) => prop_assert!(false, "redacted post must render as tombstone"),
        }
    }
}
