//! Cross-module property-based boundary tests for `chat`, `chat_anchor`,
//! `talk_page`, `thread_resolution`, and `thread_text` in `id-store` (Refs #4405).

use ed25519_dalek::SigningKey;
use id_store::chat::{
    CHAT_MESSAGE_KIND, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SendRate, is_chat_message_kind, project,
};
use id_store::chat_anchor::{
    AnchorError, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, ObjectRef, PartAnchor, PartSelector,
    check_chat_anchor, is_chat_anchor_kind,
};
use id_store::talk_page::{
    BodyMaterial, ChangeKind, EntryDraft, MAX_BODY_BYTES, OpLogRange, PostDraft, RedactionReason,
    SignedEntry, TALK_POST_KIND, TalkPageError, TalkPost, verify_chain,
};
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, ChatResolution, ThreadEvent, check_thread_event, is_thread_event_kind,
};
use id_store::thread_text::{ThreadCommand, format_command, parse_command};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    /// Property 1: `ChatMessage`, `ChatLink`, `SendRate`, and deterministic
    /// permutation-invariant `chat::project` causal projection.
    #[test]
    fn prop_chat_message_links_rate_and_causal_projection(
        text in "[a-zA-Z0-9 .,!?-]{1,64}".prop_filter(
            "sanitized text stays non-empty",
            |t| t.chars().any(|c| c.is_ascii_alphanumeric()),
        ),
        blob_bytes in proptest::collection::vec(any::<u8>(), 1..=128),
        author in any::<[u8; 32]>(),
        hint in "[a-z0-9./_-]{1,32}",
        max_sends in 1usize..=8usize,
        window_ms in 10u64..=10_000u64,
        base_ms in 0u64..=1_000_000u64,
    ) {
        prop_assert!(is_chat_message_kind(CHAT_MESSAGE_KIND));
        prop_assert!(!is_chat_message_kind(CHAT_ANCHOR_KIND));
        prop_assert!(text.len() <= MAX_TEXT_BYTES);
        prop_assert!(hint.len() <= MAX_HINT_BYTES);

        let blob_hash = Hash::digest(&blob_bytes);
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some(hint),
        };
        prop_assert!(link.check().is_ok());
        prop_assert_eq!(link.holders(), vec![author]);
        prop_assert!(link.verify_blob(&blob_bytes).is_ok());

        let mut flipped = blob_bytes;
        flipped[0] ^= 0x01;
        prop_assert!(matches!(link.verify_blob(&flipped), Err(ChatError::Hash)));

        // Non-blob link rejects verify_blob with ChatError::NotBlob.
        let event_link = ChatLink {
            kind: ChatLinkKind::Event,
            hash: blob_hash,
            author,
            hint: None,
        };
        prop_assert!(matches!(event_link.verify_blob(&flipped), Err(ChatError::NotBlob)));

        // Oversize hint and non-NFC hint are rejected.
        let bad_hint_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some("x".repeat(MAX_HINT_BYTES + 1)),
        };
        prop_assert!(matches!(bad_hint_link.check(), Err(ChatError::Hint(_))));
        let nfd_hint_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author,
            hint: Some(String::from("cafe\u{0301}")),
        };
        prop_assert!(matches!(nfd_hint_link.check(), Err(ChatError::Hint(_))));

        // ChatMessage creation, check, and JSON round-trip with deny_unknown_fields.
        let msg = match ChatMessage::new(&text, vec![link]) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("ChatMessage::new failed: {err}"))),
        };
        prop_assert!(msg.check().is_ok());
        prop_assert!(msg.links.len() <= MAX_LINKS);

        let encoded = match serde_json::to_string(&msg) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("json encode failed: {err}"))),
        };
        let decoded: ChatMessage = match serde_json::from_str(&encoded) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("json decode failed: {err}"))),
        };
        prop_assert_eq!(decoded, msg.clone());

        // Sliding-window SendRate: admits exactly `max_sends` in window, refuses next,
        // then admits again once `window_ms` has elapsed.
        let mut rate = SendRate::new(ChatRateConfig {
            max: max_sends,
            window_ms,
        });
        for _ in 0..max_sends {
            prop_assert!(rate.admit(base_ms));
        }
        prop_assert!(!rate.admit(base_ms));
        prop_assert!(rate.admit(base_ms.saturating_add(window_ms)));

        // Causal projection is permutation-invariant and idempotent on duplicate delivery.
        let id_a = Hash::digest(b"msg-a");
        let id_b = Hash::digest(b"msg-b");
        let rec_a = ChatRecord {
            id: id_a,
            author,
            after: Vec::new(),
            backlink: None,
            message: msg.clone(),
        };
        let rec_b = ChatRecord {
            id: id_b,
            author,
            after: vec![id_a],
            backlink: None,
            message: msg,
        };
        let proj_ab = project([rec_a.clone(), rec_b.clone()]);
        let proj_ba_dup = project([rec_b, rec_a.clone(), rec_a]);
        prop_assert_eq!(proj_ab.len(), 2);
        prop_assert_eq!(proj_ab[0].id, id_a);
        prop_assert_eq!(proj_ab[1].id, id_b);
        prop_assert_eq!(proj_ab, proj_ba_dup);
    }

    /// Property 2: `PartSelector` / `PartAnchor` v1 fragment encode/parse round-trips,
    /// invalid range/identifier rejection, and `ChatAnchor::bind` relation rules.
    #[test]
    fn prop_chat_anchor_part_selector_and_bind_invariants(
        part_id in "[a-z][a-z0-9_-]{0,24}",
        block_id in "[a-z][a-z0-9_-]{0,24}",
        start in 0u64..=100_000u64,
        span in 1u64..=10_000u64,
        rev_bytes in any::<[u8; 32]>(),
        obj_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
    ) {
        prop_assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
        prop_assert!(!is_chat_anchor_kind(CHAT_MESSAGE_KIND));

        let rev = Hash::from_bytes(rev_bytes);
        let obj = ObjectRef::new(Hash::from_bytes(obj_bytes), author);
        prop_assert_eq!(obj.object_hash(), Hash::from_bytes(obj_bytes));

        let end = start.saturating_add(span);
        let text_sel = PartSelector::TextRange {
            part_id: part_id.clone(),
            start,
            end,
        };
        prop_assert!(text_sel.check().is_ok());
        let text_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: text_sel,
        };
        let frag = text_anchor.encode_v1();
        let parsed = match PartAnchor::parse_v1(&frag) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("PartAnchor::parse_v1 failed: {err}"))),
        };
        prop_assert_eq!(parsed, text_anchor.clone());

        // Block selector round-trip.
        let block_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::Block {
                part_id: part_id.clone(),
                block_id,
            },
        };
        let block_frag = block_anchor.encode_v1();
        let parsed_block = match PartAnchor::parse_v1(&block_frag) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Block PartAnchor::parse_v1 failed: {err}"))),
        };
        prop_assert_eq!(parsed_block, block_anchor);

        // Inverted or empty text range (end <= start) is rejected.
        let bad_range = PartSelector::TextRange {
            part_id,
            start: end,
            end: start,
        };
        prop_assert!(matches!(bad_range.check(), Err(AnchorError::Field(_))));

        // AnchoredToPart requires a PartAnchor; About forbids or allows without part.
        prop_assert!(AnchorRelation::AnchoredToPart.needs_part());
        prop_assert!(!AnchorRelation::About.needs_part());
        prop_assert!(ChatAnchor::bind(obj, AnchorRelation::AnchoredToPart, None).is_err());

        let bound = match ChatAnchor::bind(obj, AnchorRelation::AnchoredToPart, Some(text_anchor)) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ChatAnchor::bind failed: {err}"))),
        };
        prop_assert!(bound.check().is_ok());
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &bound).is_ok());
        prop_assert!(check_chat_anchor(CHAT_MESSAGE_KIND, &bound).is_err());
    }

    /// Property 3: `talk_page` `BodyMaterial` canonical bytes + commitment,
    /// `TalkPost` sign/verify/canonical round-trip, and `ChangelogEntry` chain verification.
    #[test]
    fn prop_talk_page_post_and_changelog_chain_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        salt in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(any::<u8>(), 1..=32),
        body in "[a-zA-Z0-9 .,!?-]{1,128}",
        authored_at in 1u64..=1_000_000u64,
        received_delta in 0u64..=10_000u64,
        op_id in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(TALK_POST_KIND, "talk.post.v1");
        prop_assert!(body.len() <= MAX_BODY_BYTES);

        // BodyMaterial canonical CBOR round-trip and deterministic commitment.
        let material = match BodyMaterial::from_parts(body.clone(), salt) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("BodyMaterial failed: {err}"))),
        };
        let mat_bytes = match material.canonical_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("BodyMaterial::canonical_bytes failed: {err}"))),
        };
        let decoded_mat = match BodyMaterial::from_canonical_bytes(&mat_bytes) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("BodyMaterial::from_canonical_bytes failed: {err}"))),
        };
        prop_assert_eq!(decoded_mat.body(), body.as_str());
        prop_assert_eq!(decoded_mat.salt(), &salt);
        prop_assert_eq!(decoded_mat.commitment().ok(), material.commitment().ok());

        // Sign, verify, and round-trip TalkPost.
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let draft = PostDraft {
            object_id: object_id.clone(),
            parent_post_id: None,
            supersedes: None,
            authored_at,
            body: body.clone(),
        };
        let post = match TalkPost::sign(draft, &signing_key) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("TalkPost::sign failed: {err}"))),
        };
        prop_assert!(post.verify().is_ok());
        prop_assert_eq!(post.object_id(), object_id.as_slice());
        prop_assert_eq!(post.body(), Some(body.as_str()));

        let post_bytes = match post.canonical_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("TalkPost::canonical_bytes failed: {err}"))),
        };
        let decoded_post = match TalkPost::from_canonical_bytes(&post_bytes) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("TalkPost::from_canonical_bytes failed: {err}"))),
        };
        prop_assert!(decoded_post.verify().is_ok());
        prop_assert_eq!(decoded_post.post_id().ok(), post.post_id().ok());

        // Empty object_id is rejected on TalkPost::sign.
        let bad_draft = PostDraft {
            object_id: Vec::new(),
            parent_post_id: None,
            supersedes: None,
            authored_at,
            body,
        };
        prop_assert!(matches!(
            TalkPost::sign(bad_draft, &signing_key),
            Err(TalkPageError::Invalid("object id must be non-empty and within the size limit"))
        ));

        // ChangeKind and RedactionReason token round-trips.
        for kind in ChangeKind::ALL {
            prop_assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
        }
        for reason in RedactionReason::ALL {
            prop_assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
        }

        // Genesis + follow-up ChangelogEntry chain verification.
        let received_1 = authored_at.saturating_add(received_delta);
        // Only a session entry may name an op-log range in the current
        // contract, so the genesis entry carries none and the follow-up
        // session entry carries the range instead.
        let genesis_draft = EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, authored_at);
        let entry_1 = match SignedEntry::sign(genesis_draft, &signing_key) {
            Ok(s) => s.receive(received_1),
            Err(err) => return Err(TestCaseError::fail(format!("genesis SignedEntry failed: {err}"))),
        };
        let entry_2_draft = match EntryDraft::after(&entry_1, ChangeKind::Session, authored_at.saturating_add(1)) {
            Ok(d) => d.with_op_log(OpLogRange::single(op_id)),
            Err(err) => return Err(TestCaseError::fail(format!("EntryDraft::after failed: {err}"))),
        };
        let entry_2 = match SignedEntry::sign(entry_2_draft, &signing_key) {
            Ok(s) => s.receive(received_1.saturating_add(1)),
            Err(err) => return Err(TestCaseError::fail(format!("entry_2 SignedEntry failed: {err}"))),
        };
        prop_assert!(verify_chain(&object_id, None, &[entry_1, entry_2]).is_ok());
    }

    /// Property 4: `thread_resolution` event kind classification and `thread_text`
    /// `format_command` / `parse_command` round-trip invariants.
    #[test]
    fn prop_thread_resolution_and_text_command_roundtrip(
        thread_bytes in any::<[u8; 32]>(),
        obj_bytes in any::<[u8; 32]>(),
        edit_bytes in any::<[u8; 32]>(),
        proposal_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
    ) {
        for kind in [
            CHAT_RESOLUTION_KIND,
            CHAT_PROPOSAL_KIND,
            CHAT_PROPOSAL_REJECTION_KIND,
            CHAT_PROPOSAL_WITHDRAWAL_KIND,
        ] {
            prop_assert!(is_thread_event_kind(kind));
        }
        prop_assert!(!is_thread_event_kind(CHAT_MESSAGE_KIND));

        let thread = Hash::from_bytes(thread_bytes);
        let obj = ObjectRef::new(Hash::from_bytes(obj_bytes), author);
        let edit = Hash::from_bytes(edit_bytes);
        let proposal = Hash::from_bytes(proposal_bytes);

        let edit_event = ThreadEvent::Resolution(ChatResolution::edit(thread, obj, edit));
        prop_assert_eq!(edit_event.kind(), CHAT_RESOLUTION_KIND);
        prop_assert!(check_thread_event(CHAT_RESOLUTION_KIND, &edit_event).is_ok());
        prop_assert!(check_thread_event(CHAT_PROPOSAL_KIND, &edit_event).is_err());

        let no_action_event = ThreadEvent::Resolution(ChatResolution::no_action(thread));
        prop_assert!(no_action_event.check().is_ok());

        for cmd in [
            ThreadCommand::event(edit_event),
            ThreadCommand::event(no_action_event),
            ThreadCommand::Accept { proposal },
        ] {
            let line = match format_command(&cmd) {
                Ok(l) => l,
                Err(err) => return Err(TestCaseError::fail(format!("format_command failed: {err}"))),
            };
            let parsed = match parse_command(&line) {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("parse_command failed for '{line}': {err}"))),
            };
            prop_assert_eq!(parsed, cmd);
        }

        // Empty or unknown command lines fail parsing cleanly.
        prop_assert!(parse_command("").is_err());
        prop_assert!(parse_command("unknown-verb foo bar").is_err());
    }

    /// Property 5: End-to-end cross-module bridge linking a signed `TalkPost`,
    /// a `ChatAnchor` (`TalkFor`), a `ChatMessage` referencing the post bytes as a
    /// blob link, and a `ThreadCommand` resolving the discussion thread.
    #[test]
    fn prop_cross_module_talk_anchor_chat_and_thread_bridge(
        key_bytes in any::<[u8; 32]>(),
        obj_bytes in any::<[u8; 32]>(),
        thread_bytes in any::<[u8; 32]>(),
        body in "[a-zA-Z0-9 .,!?-]{1,64}",
        authored_at in 1u64..=100_000u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let author = signing_key.verifying_key().to_bytes();
        let obj_ref = ObjectRef::new(Hash::from_bytes(obj_bytes), author);

        // 1. Author signs a TalkPost for the object.
        let post = match TalkPost::sign(
            PostDraft {
                object_id: obj_bytes.to_vec(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body.clone(),
            },
            &signing_key,
        ) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("TalkPost::sign failed: {err}"))),
        };
        let post_bytes = match post.canonical_bytes() {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("post canonical_bytes failed: {err}"))),
        };

        // 2. Bind a TalkFor ChatAnchor to the same ObjectRef.
        let anchor = match ChatAnchor::bind(obj_ref, AnchorRelation::TalkFor, None) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("ChatAnchor::bind failed: {err}"))),
        };
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok());

        // 3. Emit a ChatMessage linking the serialized TalkPost as a verified blob.
        let link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(&post_bytes),
            author,
            hint: None,
        };
        prop_assert!(link.verify_blob(&post_bytes).is_ok());
        let msg = match ChatMessage::new(&body, vec![link]) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("ChatMessage::new failed: {err}"))),
        };
        prop_assert!(msg.check().is_ok());

        // 4. Resolve the thread via ThreadCommand text round-trip.
        let thread = Hash::from_bytes(thread_bytes);
        let edit_hash = Hash::digest(&post_bytes);
        let cmd = ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
            thread, obj_ref, edit_hash,
        )));
        let formatted = match format_command(&cmd) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("format_command failed: {err}"))),
        };
        prop_assert_eq!(parse_command(&formatted).ok(), Some(cmd));
    }
}
