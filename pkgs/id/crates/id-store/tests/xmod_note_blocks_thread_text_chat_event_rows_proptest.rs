//! Cross-module property-based integration tests covering `note_blocks`,
//! `thread_text`, `chat`, and `event_rows`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use id_core::waiting::AuthorKey;
use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::chat::{
    self, ChatError, ChatLink, ChatLinkKind, ChatMessage, ChatRateConfig, ChatRecord,
    MAX_HINT_BYTES, MAX_LINKS, MAX_TEXT_BYTES, SendRate,
};
use id_store::chat_anchor::ObjectRef;
use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::event_types::StoreError;
use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockError, BlockId, BlockKind, BlockTree,
    MAX_BLOCK_ID_BYTES, TombstoneSet, resolve_anchor,
};
use id_store::policy::History;
use id_store::thread_resolution::{
    ChatProposal, ChatProposalWithdrawal, ChatResolution, ThreadEvent,
};
use id_store::thread_text::{ThreadCommand, format_command, parse_command};

fn make_hash(tag: u8, seq: u64) -> Hash {
    let mut buf = [0u8; 32];
    buf[0] = tag;
    buf[1..9].copy_from_slice(&seq.to_le_bytes());
    Hash::from_bytes(buf)
}

fn make_author(tag: u8) -> AuthorKey {
    [tag; 32]
}

fn make_block(id: &str, text: &str, kind: BlockKind, children: Vec<Block>) -> Block {
    Block {
        id: BlockId(id.to_owned()),
        kind,
        text: text.to_owned(),
        children,
    }
}

#[derive(Default)]
struct MemBackend {
    kv: BTreeMap<(&'static str, Vec<u8>), Vec<u8>>,
    multi: BTreeMap<(&'static str, Vec<u8>), BTreeSet<Vec<u8>>>,
    committed: bool,
    aborted: bool,
}

struct MemTxn<'a> {
    backend: &'a mut MemBackend,
    staged_kv: BTreeMap<(&'static str, Vec<u8>), Vec<u8>>,
    staged_multi: BTreeMap<(&'static str, Vec<u8>), BTreeSet<Vec<u8>>>,
}

impl<'a> MemTxn<'a> {
    fn new(backend: &'a mut MemBackend) -> Self {
        let staged_kv = backend.kv.clone();
        let staged_multi = backend.multi.clone();
        Self {
            backend,
            staged_kv,
            staged_multi,
        }
    }
}

impl RowRead for &mut MemTxn<'_> {
    fn get(&mut self, table: &'static str, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.staged_kv.get(&(table, key.to_vec())).cloned())
    }

    fn multi_values(
        &mut self,
        table: &'static str,
        key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(self
            .staged_multi
            .get(&(table, key.to_vec()))
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default())
    }

    fn scan_page(
        &mut self,
        table: &'static str,
        after_key: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let rows = self
            .staged_kv
            .iter()
            .filter(|((t, k), _)| *t == table && after_key.is_none_or(|a| k.as_slice() > a))
            .take(limit)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect();
        Ok(rows)
    }
}

impl RowWrite for &mut MemTxn<'_> {
    fn put(&mut self, table: &'static str, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.staged_kv.insert((table, key.to_vec()), value.to_vec());
        Ok(())
    }

    fn multi_put(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        self.staged_multi
            .entry((table, key.to_vec()))
            .or_default()
            .insert(value.to_vec());
        Ok(())
    }

    fn remove(&mut self, table: &'static str, key: &[u8]) -> Result<(), StoreError> {
        self.staged_kv.remove(&(table, key.to_vec()));
        Ok(())
    }

    fn multi_remove(
        &mut self,
        table: &'static str,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if let Some(set) = self.staged_multi.get_mut(&(table, key.to_vec())) {
            set.remove(value);
        }
        Ok(())
    }
}

impl EventWriteTransaction for MemTxn<'_> {
    fn commit(self) -> Result<(), StoreError> {
        self.backend.kv = self.staged_kv;
        self.backend.multi = self.staged_multi;
        self.backend.committed = true;
        Ok(())
    }

    fn abort(self) -> Result<(), StoreError> {
        self.backend.aborted = true;
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn note_blocks_tree_postcard_roundtrip_tombstones_and_anchor_resolution(
        root_text in "[a-zA-Z0-9 _.-]{1,64}",
        child_text in "[a-zA-Z0-9 _.-]{1,64}",
        heading_level in 1u8..=6u8,
        checked in any::<bool>(),
        note_seq in 1u64..10_000,
    ) {
        let child = make_block("b-child", &child_text, BlockKind::ToDo { checked }, Vec::new());
        let root = make_block(
            "b-root",
            &root_text,
            BlockKind::Heading { level: heading_level },
            vec![child],
        );
        let kept = make_block("b-kept", "kept paragraph", BlockKind::Paragraph, Vec::new());

        let v1 = BlockTree {
            blocks: vec![root.clone(), kept.clone()],
        };
        prop_assert!(v1.check().is_ok());

        let encoded = v1.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &v1);
        prop_assert_eq!(decoded.all_ids().len(), 3);
        prop_assert!(decoded.find_block(&BlockId("b-child".to_owned())).is_some());

        // v2 retires b-root and b-child while preserving b-kept.
        let v2 = BlockTree {
            blocks: vec![kept],
        };
        let tombstones = TombstoneSet::derive(&[v1.clone()], &v2);
        prop_assert!(tombstones.contains(&BlockId("b-root".to_owned())));
        prop_assert!(tombstones.contains(&BlockId("b-child".to_owned())));
        prop_assert!(!tombstones.contains(&BlockId("b-kept".to_owned())));
        prop_assert!(tombstones.check_tree(&v2).is_ok());
        prop_assert!(matches!(
            tombstones.check_tree(&v1),
            Err(BlockError::TombstonedId(_))
        ));

        // Pinned anchor resolves against v1 even when removed from head (v2).
        let pinned_anchor = BlockAnchor {
            note: make_hash(1, note_seq),
            revision: Some(make_hash(2, note_seq)),
            block: BlockId("b-child".to_owned()),
        };
        prop_assert!(pinned_anchor.check().is_ok());
        prop_assert_eq!(
            resolve_anchor(&pinned_anchor, Some(&v1), Some(&v2)),
            AnchorResolution::Block {
                block: BlockId("b-child".to_owned()),
                pinned: true,
            }
        );

        // Unpinned anchor degrades to note when block is absent from head.
        let unpinned_anchor = BlockAnchor {
            note: make_hash(1, note_seq),
            revision: None,
            block: BlockId("b-child".to_owned()),
        };
        prop_assert_eq!(
            resolve_anchor(&unpinned_anchor, Some(&v1), Some(&v2)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        // Oversized block ID is rejected.
        let too_long = BlockId("a".repeat(MAX_BLOCK_ID_BYTES + 1));
        prop_assert!(matches!(too_long.check(), Err(BlockError::BlockId(_))));
    }

    #[test]
    fn chat_message_links_projection_history_and_rate_limit_invariants(
        msg_a in "[a-zA-Z0-9 ]{1,64}",
        msg_b in "[a-zA-Z0-9 ]{1,64}",
        blob_bytes in prop::collection::vec(any::<u8>(), 1..128),
        window_ms in 100u64..10_000,
        max_sends in 1usize..8,
        base_ms in 1_000u64..100_000,
    ) {
        let blob_hash = Hash::from_bytes(*blake3::hash(&blob_bytes).as_bytes());
        let author_a = make_author(1);
        let author_b = make_author(2);

        let blob_link = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author: author_a,
            hint: Some("node-a".to_owned()),
        };
        prop_assert!(blob_link.check().is_ok());
        prop_assert!(blob_link.verify_blob(&blob_bytes).is_ok());

        let mut wrong_bytes = blob_bytes.clone();
        wrong_bytes[0] ^= 0xff;
        prop_assert_eq!(blob_link.verify_blob(&wrong_bytes), Err(ChatError::Hash));

        let event_link = ChatLink {
            kind: ChatLinkKind::Event,
            hash: make_hash(9, 1),
            author: author_b,
            hint: None,
        };
        prop_assert_eq!(event_link.verify_blob(&blob_bytes), Err(ChatError::NotBlob));

        let clean_a = msg_a.trim();
        let clean_b = msg_b.trim();
        prop_assume!(!clean_a.is_empty() && !clean_b.is_empty());

        let m1 = ChatMessage::new(clean_a, vec![blob_link]).unwrap();
        let m2 = ChatMessage::new(clean_b, vec![]).unwrap();

        let id1 = make_hash(10, 1);
        let id2 = make_hash(10, 2);
        let id3 = make_hash(10, 3);
        let r1 = ChatRecord {
            id: id1,
            author: author_a,
            after: vec![],
            backlink: None,
            message: m1,
        };
        let r2 = ChatRecord {
            id: id2,
            author: author_b,
            after: vec![id1],
            backlink: None,
            message: m2.clone(),
        };
        let r3 = ChatRecord {
            id: id3,
            author: author_a,
            after: vec![id2],
            backlink: Some(id1),
            message: m2,
        };

        // Projection is invariant to delivery order and duplicate delivery.
        let forward = chat::project(vec![r1.clone(), r2.clone(), r3.clone()]);
        let reversed_dup = chat::project(vec![r3.clone(), r1.clone(), r2.clone(), r2.clone()]);
        prop_assert_eq!(&forward, &reversed_dup);
        prop_assert_eq!(forward.len(), 3);
        prop_assert_eq!(forward[0].id, id1);
        prop_assert_eq!(forward[1].id, id2);
        prop_assert_eq!(forward[2].id, id3);

        // Visible history under FromJoin excludes pre-join records.
        let mut parents = HashMap::new();
        parents.insert(id2, vec![id1]);
        parents.insert(id3, vec![id2, id1]);
        let full = chat::visible_history(forward.clone(), &History::Full, None, &parents);
        prop_assert_eq!(full.len(), 3);
        let from_join = chat::visible_history(forward, &History::FromJoin, Some(&id2), &parents);
        prop_assert_eq!(from_join.len(), 1);
        prop_assert_eq!(from_join[0].id, id3);

        // SendRate admits at most `max_sends` within `window_ms`, then recovers after window.
        let mut rate = SendRate::new(ChatRateConfig {
            max: max_sends,
            window_ms,
        });
        for _ in 0..max_sends {
            prop_assert!(rate.admit(base_ms));
        }
        prop_assert!(!rate.admit(base_ms));
        prop_assert!(rate.admit(base_ms + window_ms));

        // Boundary rejections for oversized text, hint, and links.
        let oversized_text = "x".repeat(MAX_TEXT_BYTES + 1);
        prop_assert!(matches!(
            ChatMessage::new(&oversized_text, vec![]),
            Err(ChatError::Text(_))
        ));
        let oversized_hint = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: blob_hash,
            author: author_a,
            hint: Some("h".repeat(MAX_HINT_BYTES + 1)),
        };
        prop_assert!(matches!(oversized_hint.check(), Err(ChatError::Hint(_))));
        let too_many_links: Vec<ChatLink> = (0..=MAX_LINKS)
            .map(|i| ChatLink {
                kind: ChatLinkKind::Blob,
                hash: make_hash(33, i as u64),
                author: author_a,
                hint: None,
            })
            .collect();
        prop_assert!(matches!(
            ChatMessage::new("ok", too_many_links),
            Err(ChatError::Links(_))
        ));
    }

    #[test]
    fn thread_text_command_format_parse_roundtrip_and_syntax_rejection(
        seq_a in 1u64..10_000,
        seq_b in 10_001u64..20_000,
        seq_c in 20_001u64..30_000,
        author_tag in 1u8..=250u8,
        hint in "[a-z0-9_-]{1,16}",
        include_supersedes in any::<bool>(),
    ) {
        let author = make_author(author_tag);
        let obj = ObjectRef::new(make_hash(1, seq_a), author);
        let blob = ChatLink {
            kind: ChatLinkKind::Blob,
            hash: make_hash(2, seq_b),
            author,
            hint: Some(hint),
        };

        let commands = vec![
            ThreadCommand::Accept {
                proposal: make_hash(3, seq_a),
            },
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::no_action(
                make_hash(4, seq_a),
            ))),
            ThreadCommand::event(ThreadEvent::Resolution(ChatResolution::edit(
                make_hash(4, seq_b),
                obj.clone(),
                make_hash(5, seq_c),
            ))),
            ThreadCommand::event(ThreadEvent::Proposal(ChatProposal {
                object: obj,
                base: make_hash(6, seq_a),
                content: blob,
                thread: make_hash(7, seq_b),
                supersedes: if include_supersedes {
                    Some(make_hash(8, seq_c))
                } else {
                    None
                },
            })),
            ThreadCommand::event(ThreadEvent::Withdrawal(ChatProposalWithdrawal {
                proposal: make_hash(9, seq_c),
            })),
        ];

        for cmd in commands {
            let line = format_command(&cmd).unwrap();
            let parsed = parse_command(&line).unwrap();
            prop_assert_eq!(parsed, cmd);
        }

        prop_assert!(parse_command("").is_err());
        prop_assert!(parse_command("unknown-cmd 1234").is_err());
        prop_assert!(parse_command("accept not-a-hex-hash").is_err());
    }

    #[test]
    fn event_rows_write_transaction_commit_abort_and_paginated_scan_invariants(
        count in 260usize..280usize,
        commit_flag in any::<bool>(),
    ) {
        let mut backend = MemBackend::default();

        // Populate across the 256-row scan_all page boundary and test commit vs abort.
        let outcome = with_write_transaction(MemTxn::new(&mut backend), |rows| {
            for i in 0..count {
                let key = format!("k-{i:04}").into_bytes();
                let val = (i as u32).to_be_bytes().to_vec();
                rows.put("events", &key, &val)?;
                rows.multi_put("idx", b"all", &key)?;
            }
            let scanned = rows.scan_all("events")?;
            assert_eq!(scanned.len(), count);
            Ok((scanned.len(), commit_flag))
        })
        .unwrap();

        prop_assert_eq!(outcome, (count, commit_flag));
        if commit_flag {
            prop_assert!(backend.committed);
            prop_assert!(!backend.aborted);
            prop_assert_eq!(backend.kv.len(), count);
            prop_assert_eq!(backend.multi.get(&("idx", b"all".to_vec())).unwrap().len(), count);
        } else {
            prop_assert!(!backend.committed);
            prop_assert!(backend.aborted);
            prop_assert!(backend.kv.is_empty());
        }
    }
}
