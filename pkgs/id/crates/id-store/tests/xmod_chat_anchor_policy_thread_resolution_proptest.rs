//! Cross-module property-based integration tests spanning `chat`, `chat_anchor`,
//! `policy`, and `thread_resolution` in `id-store`.
//!
//! Covers end-to-end invariants across the four conversation/policy/anchor/
//! resolution modules:
//! 1. `chat::project` permutation and duplicate-delivery invariance paired with
//!    `policy::History` (`Full`, `FromJoin`, `Recent`, `Causal`) visibility
//!    monotonicity via `chat::visible_history` and `chat::causally_follows`.
//! 2. `chat_anchor::PartAnchor` v1 fragment encode/parse roundtrip,
//!    `project_anchors` permutation/duplicate invariance, and
//!    `AnchorProjection::tombstone` state transitions (`Unbound` preserved,
//!    live links tombstoned, unrelated targets untouched).
//! 3. `thread_resolution::project_threads` permutation/duplicate invariance and
//!    `ThreadAuthority` gating (unauthorized events refused and excluded).
//! 4. `ThreadProjection::visible_to` fail-closed filtering (refused list
//!    cleared, unreadable threads/objects dropped, cross-thread superseding
//!    proposals stripped with clean `Superseded` -> `Proposed` downgrade).
//! 5. End-to-end bridge across `chat`, `policy`, `chat_anchor`, and
//!    `thread_resolution` linking a conversation, anchored object part,
//!    proposal, accepting edit, and settled edit resolution.
//! 6. Kind-checking (`check_chat_anchor`, `check_thread_event`) and JSON
//!    roundtrip invariants for valid and mismatched event kinds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeSet, HashMap, HashSet};

use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::chat::{
    ChatLink, ChatLinkKind, ChatMessage, ChatRecord, causally_follows, project, visible_history,
};
use id_store::chat_anchor::{
    AnchorOp, AnchorRecord, AnchorRelation, CHAT_ANCHOR_KIND, ChatAnchor, LinkState, ObjectRef,
    PartAnchor, PartSelector, check_chat_anchor, project_anchors,
};
use id_store::policy::History;
use id_store::thread_resolution::{
    AcceptingEdit, ChatProposal, ChatProposalRejection, ChatProposalWithdrawal, ChatResolution,
    ProposalState, ThreadAuthority, ThreadEvent, ThreadEventRecord, check_thread_event,
    project_threads,
};

fn hash_from_seed(seed: u64) -> Hash {
    Hash::digest(seed.to_le_bytes())
}

fn author_from_byte(b: u8) -> [u8; 32] {
    [b; 32]
}

fn blob_link(seed: u64, author_byte: u8) -> ChatLink {
    ChatLink {
        kind: ChatLinkKind::Blob,
        hash: hash_from_seed(seed),
        author: author_from_byte(author_byte),
        hint: None,
    }
}

#[derive(Debug, Clone)]
struct MapAuthority {
    resolvers: HashSet<(Hash, [u8; 32])>,
    writers: BTreeSet<(ObjectRef, [u8; 32])>,
}

impl ThreadAuthority for MapAuthority {
    fn may_resolve(&self, thread: &Hash, author: &[u8; 32]) -> bool {
        self.resolvers.contains(&(*thread, *author))
    }

    fn may_write(&self, object: &ObjectRef, author: &[u8; 32]) -> bool {
        self.writers.contains(&(*object, *author))
    }
}

fn apply_permutation<T: Clone>(items: &[T], keys: &[u64]) -> Vec<T> {
    let mut indexed: Vec<(u64, usize, T)> = items
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, item)| (keys.get(i).copied().unwrap_or(i as u64), i, item))
        .collect();
    indexed.sort_by_key(|(k, i, _)| (*k, *i));
    indexed.into_iter().map(|(_, _, item)| item).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `chat::project` is permutation-invariant and duplicate-idempotent, and
    /// `chat::visible_history` enforces `policy::History` monotonicity:
    /// `Full` returns all projected records, while `FromJoin`, `Recent(n)`,
    /// and `Causal` agree on the exact causal future of `join` (and return
    /// empty when `join` is `None`).
    #[test]
    fn chat_project_permutation_duplicate_invariance_and_history_policy_monotonicity(
        n_before in 1usize..=4,
        n_after in 1usize..=4,
        recent_n in 1u32..=100,
        perm_keys in prop::collection::vec(any::<u64>(), 10..=16),
        dup_idx in 0usize..16,
    ) {
        let mut records = Vec::new();
        let mut parents: HashMap<Hash, Vec<Hash>> = HashMap::new();
        let mut prev: Option<Hash> = None;

        for i in 0..n_before {
            let id = hash_from_seed(100 + i as u64);
            let after = prev.into_iter().collect::<Vec<_>>();
            parents.insert(id, after.clone());
            records.push(ChatRecord {
                id,
                author: author_from_byte(1),
                after,
                backlink: None,
                message: ChatMessage::new(&format!("before-{i}"), Vec::new()).unwrap(),
            });
            prev = Some(id);
        }

        let join_id = hash_from_seed(500);
        let join_parents = prev.into_iter().collect::<Vec<_>>();
        parents.insert(join_id, join_parents);

        let mut after_prev = join_id;
        for j in 0..n_after {
            let id = hash_from_seed(600 + j as u64);
            let after = vec![after_prev];
            parents.insert(id, after.clone());
            records.push(ChatRecord {
                id,
                author: author_from_byte(2),
                after,
                backlink: None,
                message: ChatMessage::new(&format!("after-{j}"), Vec::new()).unwrap(),
            });
            after_prev = id;
        }

        let canonical = project(records.clone());
        let mut shuffled = apply_permutation(&records, &perm_keys);
        let dup = shuffled[dup_idx % shuffled.len()].clone();
        shuffled.push(dup);
        let projected_shuffled = project(shuffled);
        prop_assert_eq!(&canonical, &projected_shuffled);

        let full = visible_history(canonical.clone(), &History::Full, Some(&join_id), &parents);
        prop_assert_eq!(&full, &canonical);

        let from_join = visible_history(
            canonical.clone(),
            &History::FromJoin,
            Some(&join_id),
            &parents,
        );
        let recent = visible_history(
            canonical.clone(),
            &History::Recent(recent_n),
            Some(&join_id),
            &parents,
        );
        let causal = visible_history(
            canonical.clone(),
            &History::Causal,
            Some(&join_id),
            &parents,
        );
        prop_assert_eq!(&from_join, &recent);
        prop_assert_eq!(&from_join, &causal);
        prop_assert_eq!(from_join.len(), n_after);
        for rec in &from_join {
            prop_assert!(causally_follows(rec, &join_id, &parents), "assertion failed");
            prop_assert_ne!(rec.id, join_id);
        }

        let none_visible = visible_history(canonical, &History::FromJoin, None, &parents);
        prop_assert!(none_visible.is_empty(), "assertion failed");
    }

    /// `PartAnchor` v1 fragment encoding roundtrips losslessly, `project_anchors`
    /// is permutation- and duplicate-invariant, and `AnchorProjection::tombstone`
    /// marks live links on the target tombstoned without disturbing `Unbound`
    /// links or links targeting other objects.
    #[test]
    fn anchor_part_selector_v1_roundtrip_and_bind_relocate_tombstone_invariants(
        part_id in "[a-z][a-z0-9_-]{0,12}",
        block_id in "[a-z][a-z0-9_-]{0,12}",
        start in 0u64..10_000,
        span in 1u64..10_000,
        rev_seed in 1u64..1_000,
        perm_keys in prop::collection::vec(any::<u64>(), 6..=10),
    ) {
        let rev = hash_from_seed(rev_seed);
        let text_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::TextRange {
                part_id: part_id.clone(),
                start,
                end: start + span,
            },
        };
        let block_anchor = PartAnchor {
            origin_revision_id: rev,
            selector: PartSelector::Block { part_id, block_id },
        };
        prop_assert_eq!(PartAnchor::parse_v1(&text_anchor.encode_v1()).unwrap(), text_anchor.clone());
        prop_assert_eq!(PartAnchor::parse_v1(&block_anchor.encode_v1()).unwrap(), block_anchor.clone());

        let target_a = ObjectRef::new(hash_from_seed(10), author_from_byte(1));
        let target_b = ObjectRef::new(hash_from_seed(20), author_from_byte(2));
        let conv = hash_from_seed(30);

        let bind_live_id = hash_from_seed(101);
        let reloc_id = hash_from_seed(102);
        let bind_unbound_id = hash_from_seed(103);
        let unbind_id = hash_from_seed(104);
        let bind_other_id = hash_from_seed(105);

        let records = vec![
            AnchorRecord {
                id: bind_live_id,
                author: author_from_byte(1),
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::AnchoredToPart,
                    part: Some(text_anchor),
                },
            },
            AnchorRecord {
                id: reloc_id,
                author: author_from_byte(1),
                conversation: conv,
                after: vec![bind_live_id],
                anchor: AnchorOp::Relocate {
                    link_id: bind_live_id,
                    part: block_anchor,
                },
            },
            AnchorRecord {
                id: bind_unbound_id,
                author: author_from_byte(1),
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: target_a,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
            AnchorRecord {
                id: unbind_id,
                author: author_from_byte(1),
                conversation: conv,
                after: vec![bind_unbound_id],
                anchor: AnchorOp::Unbind {
                    link_id: bind_unbound_id,
                },
            },
            AnchorRecord {
                id: bind_other_id,
                author: author_from_byte(2),
                conversation: conv,
                after: Vec::new(),
                anchor: AnchorOp::Bind {
                    target: target_b,
                    relation: AnchorRelation::About,
                    part: None,
                },
            },
        ];

        let proj_a = project_anchors(records.clone());
        let mut shuffled = apply_permutation(&records, &perm_keys);
        shuffled.push(records[0].clone());
        let proj_b = project_anchors(shuffled);
        prop_assert_eq!(&proj_a, &proj_b);

        let mut tombstoned = proj_a;
        tombstoned.tombstone(&target_a);

        for link in &tombstoned.links {
            if link.link_id == bind_live_id {
                prop_assert_eq!(link.state, LinkState::Tombstoned);
            } else if link.link_id == bind_unbound_id {
                prop_assert_eq!(link.state, LinkState::Unbound);
            } else if link.link_id == bind_other_id {
                prop_assert_eq!(link.state, LinkState::Current);
            }
        }
    }

    /// `project_threads` is permutation- and duplicate-invariant, and
    /// `ThreadAuthority` gates resolutions and writer rejections cleanly.
    #[test]
    fn thread_resolution_permutation_duplicate_invariance_and_authority_gating(
        perm_keys in prop::collection::vec(any::<u64>(), 6..=10),
        allow_resolver in any::<bool>(),
        allow_writer in any::<bool>(),
    ) {
        let thread = hash_from_seed(700);
        let obj = ObjectRef::new(hash_from_seed(701), author_from_byte(3));
        let base_rev = hash_from_seed(702);
        let proposer = author_from_byte(4);
        let resolver = author_from_byte(5);
        let writer = author_from_byte(6);

        let prop_id = hash_from_seed(710);
        let rej_id = hash_from_seed(711);
        let res_id = hash_from_seed(712);

        let events = vec![
            ThreadEventRecord {
                id: prop_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj,
                    base: base_rev,
                    content: blob_link(720, 4),
                    thread,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: rej_id,
                author: writer,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Rejection(ChatProposalRejection {
                    proposal: prop_id,
                    reason: blob_link(721, 6),
                }),
            },
            ThreadEventRecord {
                id: res_id,
                author: resolver,
                after: vec![rej_id],
                backlink: None,
                event: ThreadEvent::Resolution(
                    ChatResolution::decision(thread, blob_link(722, 5)).unwrap(),
                ),
            },
        ];

        let mut resolvers = HashSet::new();
        if allow_resolver {
            resolvers.insert((thread, resolver));
        }
        let mut writers = BTreeSet::new();
        if allow_writer {
            writers.insert((obj, writer));
        }
        let auth = MapAuthority { resolvers, writers };

        let proj_a = project_threads(events.clone(), Vec::new(), &auth);
        let mut shuffled = apply_permutation(&events, &perm_keys);
        shuffled.push(events[0].clone());
        let proj_b = project_threads(shuffled, Vec::new(), &auth);
        prop_assert_eq!(&proj_a, &proj_b);

        if allow_resolver {
            prop_assert!(proj_a.resolution_of(&thread).is_some(), "assertion failed");
            prop_assert!(!proj_a.refused.contains(&res_id), "assertion failed");
        } else {
            prop_assert!(proj_a.resolution_of(&thread).is_none(), "assertion failed");
            prop_assert!(proj_a.refused.contains(&res_id), "assertion failed");
        }

        let props = proj_a.proposals_for(&obj);
        prop_assert_eq!(props.len(), 1);
        if allow_writer {
            prop_assert_eq!(props[0].state, ProposalState::Rejected);
            prop_assert!(!proj_a.refused.contains(&rej_id), "assertion failed");
        } else {
            prop_assert_eq!(props[0].state, ProposalState::Proposed);
            prop_assert!(proj_a.refused.contains(&rej_id), "assertion failed");
        }
    }

    /// `ThreadProjection::visible_to` clears `refused`, drops unreadable
    /// threads and objects, and downgrades a proposal from `Superseded` back to
    /// `Proposed` when its superseding proposal lives on an unreadable thread.
    #[test]
    fn thread_projection_visible_to_fail_closed_and_supersede_downgrade(
        can_see_t2 in any::<bool>(),
        can_see_obj in any::<bool>(),
    ) {
        let t1 = hash_from_seed(801);
        let t2 = hash_from_seed(802);
        let obj = ObjectRef::new(hash_from_seed(803), author_from_byte(7));
        let base_rev = hash_from_seed(804);
        let proposer = author_from_byte(8);
        let p1_id = hash_from_seed(810);
        let p2_id = hash_from_seed(811);
        let bad_res_id = hash_from_seed(812);

        let events = vec![
            ThreadEventRecord {
                id: p1_id,
                author: proposer,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj,
                    base: base_rev,
                    content: blob_link(820, 8),
                    thread: t1,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: p2_id,
                author: proposer,
                after: vec![p1_id],
                backlink: Some(p1_id),
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj,
                    base: base_rev,
                    content: blob_link(821, 8),
                    thread: t2,
                    supersedes: Some(p1_id),
                }),
            },
            ThreadEventRecord {
                id: bad_res_id,
                author: author_from_byte(9),
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::no_action(t1)),
            },
        ];

        let auth = MapAuthority {
            resolvers: HashSet::new(),
            writers: BTreeSet::new(),
        };
        let full = project_threads(events, Vec::new(), &auth);
        prop_assert!(full.refused.contains(&bad_res_id), "assertion failed");

        let view = full.visible_to(
            &|t| *t == t1 || (can_see_t2 && *t == t2),
            &|o| can_see_obj && *o == obj,
        );
        prop_assert!(view.refused.is_empty(), "assertion failed");

        if !can_see_obj {
            prop_assert!(view.proposals.is_empty(), "assertion failed");
        } else if can_see_t2 {
            prop_assert_eq!(view.proposals.len(), 2);
            let p1 = view.proposals.iter().find(|p| p.id == p1_id).unwrap();
            prop_assert_eq!(p1.state, ProposalState::Superseded);
            prop_assert_eq!(&p1.superseded_by, &vec![p2_id]);
        } else {
            prop_assert_eq!(view.proposals.len(), 1);
            let p1 = &view.proposals[0];
            prop_assert_eq!(p1.id, p1_id);
            prop_assert_eq!(p1.state, ProposalState::Proposed);
            prop_assert!(p1.superseded_by.is_empty(), "assertion failed");
        }
    }

    /// End-to-end bridge across `chat`, `policy`, `chat_anchor`, and
    /// `thread_resolution`: a chat thread carrying an object link, anchored to
    /// an object part, produces a proposal accepted by an admitted edit and
    /// settled by an `Edit` resolution.
    #[test]
    fn cross_module_chat_anchor_thread_resolution_lifecycle_bridge(
        seed in 1u64..10_000,
    ) {
        let author = author_from_byte(11);
        let editor = author_from_byte(12);
        let conv = hash_from_seed(seed);
        let join_id = hash_from_seed(seed + 1);
        let thread_root = hash_from_seed(seed + 2);
        let obj_id = hash_from_seed(seed + 3);
        let base_rev = hash_from_seed(seed + 4);
        let prop_id = hash_from_seed(seed + 5);
        let edit_id = hash_from_seed(seed + 6);
        let res_id = hash_from_seed(seed + 7);
        let anchor_id = hash_from_seed(seed + 8);
        let obj = ObjectRef::new(obj_id, author);

        // 1. Chat timeline + History::FromJoin
        let obj_link = ChatLink {
            kind: ChatLinkKind::Object,
            hash: obj.object_hash(),
            author: obj.author,
            hint: None,
        };
        let msg = ChatMessage::new("proposing fix for anchored section", vec![obj_link]).unwrap();
        let chat_rec = ChatRecord {
            id: thread_root,
            author,
            after: vec![join_id],
            backlink: None,
            message: msg,
        };
        let mut parents = HashMap::new();
        parents.insert(thread_root, vec![join_id]);
        let timeline = project(vec![chat_rec]);
        let visible = visible_history(timeline, &History::FromJoin, Some(&join_id), &parents);
        prop_assert_eq!(visible.len(), 1);
        prop_assert_eq!(visible[0].id, thread_root);

        // 2. Part anchor binding for the conversation -> object
        let part = PartAnchor {
            origin_revision_id: base_rev,
            selector: PartSelector::TextRange {
                part_id: "body".to_owned(),
                start: 0,
                end: 42,
            },
        };
        let anchor = ChatAnchor::bind(obj, AnchorRelation::AnchoredToPart, Some(part)).unwrap();
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok(), "assertion failed");
        let anchor_proj = project_anchors(vec![AnchorRecord {
            id: anchor_id,
            author,
            conversation: conv,
            after: Vec::new(),
            anchor: anchor.op,
        }]);
        prop_assert_eq!(anchor_proj.links.len(), 1);
        prop_assert_eq!(anchor_proj.links[0].state, LinkState::Current);

        // 3. Proposal -> AcceptingEdit -> Edit resolution
        let mut resolvers = HashSet::new();
        resolvers.insert((thread_root, editor));
        let mut writers = BTreeSet::new();
        writers.insert((obj, editor));
        let auth = MapAuthority { resolvers, writers };

        let t_events = vec![
            ThreadEventRecord {
                id: prop_id,
                author,
                after: Vec::new(),
                backlink: None,
                event: ThreadEvent::Proposal(ChatProposal {
                    object: obj,
                    base: base_rev,
                    content: blob_link(seed + 9, 11),
                    thread: thread_root,
                    supersedes: None,
                }),
            },
            ThreadEventRecord {
                id: res_id,
                author: editor,
                after: vec![prop_id],
                backlink: None,
                event: ThreadEvent::Resolution(ChatResolution::edit(thread_root, obj, edit_id)),
            },
        ];
        let edits = vec![AcceptingEdit {
            id: edit_id,
            author: editor,
            object: obj,
            proposal: prop_id,
        }];

        let t_proj = project_threads(t_events, edits, &auth);
        let settled = t_proj.resolution_of(&thread_root).expect("settled resolution");
        prop_assert!(!settled.is_concurrent(), "assertion failed");
        prop_assert_eq!(t_proj.resolutions_producing(&obj, &edit_id).len(), 1);
        let props = t_proj.proposals_for(&obj);
        prop_assert_eq!(props.len(), 1);
        prop_assert_eq!(props[0].state, ProposalState::Accepted);
    }

    /// `check_chat_anchor` and `check_thread_event` reject mismatched kinds,
    /// accept exact kinds, and preserve `ChatAnchor` / `ThreadEvent` through
    /// JSON serialization roundtrips.
    #[test]
    fn thread_event_and_anchor_kind_check_rejects_mismatched_kinds(
        bad_kind in "[a-z]{3,10}\\.[a-z]{3,10}\\.v9",
        seed in 1u64..10_000,
    ) {
        let target = ObjectRef::new(hash_from_seed(seed), author_from_byte(15));
        let anchor = ChatAnchor::bind(target, AnchorRelation::About, None).unwrap();
        prop_assert!(check_chat_anchor(CHAT_ANCHOR_KIND, &anchor).is_ok(), "assertion failed");
        prop_assert!(check_chat_anchor(&bad_kind, &anchor).is_err(), "assertion failed");
        let anchor_json = serde_json::to_string(&anchor).unwrap();
        let anchor_rt: ChatAnchor = serde_json::from_str(&anchor_json).unwrap();
        prop_assert_eq!(anchor_rt, anchor);

        let withdrawal = ThreadEvent::Withdrawal(ChatProposalWithdrawal {
            proposal: hash_from_seed(seed + 1),
        });
        prop_assert!(check_thread_event(withdrawal.kind(), &withdrawal).is_ok(), "assertion failed");
        prop_assert!(check_thread_event(&bad_kind, &withdrawal).is_err(), "assertion failed");
        let ev_json = serde_json::to_string(&withdrawal).unwrap();
        let ev_rt: ThreadEvent = serde_json::from_str(&ev_json).unwrap();
        prop_assert_eq!(ev_rt, withdrawal);
    }
}
