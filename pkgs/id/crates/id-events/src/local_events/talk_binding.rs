//! An object's talk conversation, as this node may read it (#7849, #5872).
//!
//! A talk page is a conversation whose log carries a `chat.anchor.v1` `talk-for`
//! binding to the object (see [`id_store::chat_anchor`]). There is no talk-page entity
//! and no index from an object to its conversation, so a client that starts from an
//! object has to find the binding. [`LocalEvents::object_talk`] does that from the
//! anchor events this node may read, and nothing else:
//!
//! - The object must be visible to this node, by the same rule and the same refusal as
//!   the object's talk-post page, so the lookup never confirms that an object exists.
//! - Only conversations this node is a member of are read, each through the store's
//!   policy-enforcing anchor read, so a binding in another group never shows.
//! - The records of every readable conversation are folded together, so two
//!   conversations claiming the same object fold to a visible dispute, exactly as the
//!   design's fold rules it, instead of each looking canonical on its own.
//! - A binding counts only when it names the object's actual author, the key that
//!   signed the object's event. A binding to the same object ID under another key is a
//!   claim about a different object and is ignored, so a client cannot be steered to an
//!   unrelated conversation by a mislabelled anchor.

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use p2panda_core::Hash;

use super::LocalEvents;
use super::talk::NOT_VISIBLE;
use id_store::chat_anchor::{
    AnchorOp, AnchorRelation, CHAT_ANCHOR_KIND, TalkBindingState, project_anchors,
};

/// Where an object's talk page is, as this node may read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectTalk {
    /// No conversation this node can read binds the object as its talk page.
    Unbound,
    /// One conversation is the object's canonical talk page.
    Canonical {
        /// The conversation group.
        conversation: Hash,
        /// The `talk-for` bind event in force.
        binding: Hash,
    },
    /// More than one binding claims the object and the fold chose none. Every claimant
    /// this node can read is listed, in hash order, so a client can show them all.
    Disputed {
        /// The claiming conversation groups.
        conversations: Vec<Hash>,
    },
    /// The canonical binding was explicitly unbound in its conversation.
    Withdrawn {
        /// The conversation that was the talk page.
        conversation: Hash,
    },
}

impl ObjectTalk {
    /// The conversation a client may open as the object's talk page: only a canonical
    /// binding names one.
    #[must_use]
    pub const fn conversation(&self) -> Option<Hash> {
        match self {
            Self::Canonical { conversation, .. } => Some(*conversation),
            Self::Unbound | Self::Disputed { .. } | Self::Withdrawn { .. } => None,
        }
    }
}

impl LocalEvents {
    /// Finds the conversation bound as `object`'s talk page among the conversations
    /// this node is a member of.
    ///
    /// # Errors
    ///
    /// Fails if this node cannot see `object` (the same refusal as
    /// [`Self::talk_page`]), or the store cannot be read.
    pub fn object_talk(&self, object: Hash) -> Result<ObjectTalk> {
        self.visible_object(object)?;
        let Some(author) = self.read_store(|store| store.event_by_id(&object))? else {
            bail!(NOT_VISIBLE);
        };
        let author = *author.header.verifying_key.as_bytes();

        // Every group that carries an applied anchor event, from one snapshot.
        let groups: BTreeSet<[u8; 32]> = self.read_store(|store| {
            let mut groups = BTreeSet::new();
            for (chain_author, _) in store.chains()? {
                for event in store.applied_events(&chain_author, None, None, usize::MAX)? {
                    let ext = &event.header.extensions;
                    if ext.kind == CHAT_ANCHOR_KIND
                        && let Some(group) = ext.group
                    {
                        groups.insert(*group.as_bytes());
                    }
                }
            }
            Ok(groups)
        })?;

        let me = self.author();
        let mut records = Vec::new();
        for group in groups {
            let group = Hash::from_bytes(group);
            if !self.is_member(group)? {
                continue;
            }
            records.extend(self.read_store(|store| store.anchor_records(&group, &me))?);
        }

        let claimants: BTreeSet<[u8; 32]> = records
            .iter()
            .filter_map(|record| match &record.anchor {
                AnchorOp::Bind {
                    target,
                    relation: AnchorRelation::TalkFor,
                    ..
                } if target.object_id == object && target.author == author => {
                    Some(*record.conversation.as_bytes())
                }
                _ => None,
            })
            .collect();

        let projection = project_anchors(records);
        let Some(binding) = projection
            .talk
            .iter()
            .find(|binding| binding.target.object_id == object && binding.target.author == author)
        else {
            return Ok(ObjectTalk::Unbound);
        };
        Ok(match binding.state {
            TalkBindingState::Canonical => ObjectTalk::Canonical {
                conversation: binding.conversation,
                binding: binding.binding_id,
            },
            TalkBindingState::Unbound => ObjectTalk::Withdrawn {
                conversation: binding.conversation,
            },
            TalkBindingState::Disputed => ObjectTalk::Disputed {
                conversations: claimants.into_iter().map(Hash::from_bytes).collect(),
            },
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::path::Path;

    use id_core::membership::AuthId;
    use id_core::membership::body::encode_body;
    use id_store::chain::{ChainExt, Event, sign};
    use id_store::chat::ChatMessage;
    use id_store::chat_anchor::{ChatAnchor, ObjectRef};
    use p2panda_auth::group::{GroupAction, GroupMember};
    use p2panda_core::SigningKey;

    use super::*;
    use crate::local_events::now_ms;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn ext(kind: &str) -> ChainExt {
        ChainExt {
            kind: kind.to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        }
    }

    /// A group create event, the first of `manager`'s chain, with every key in `writers`
    /// as a writer, and its encoded body.
    fn create_group(manager: &SigningKey, writers: &[&SigningKey]) -> (Event, Vec<u8>) {
        let member = |key: &SigningKey| {
            GroupMember::Individual(AuthId::Key(*key.verifying_key().as_bytes()))
        };
        let mut initial_members = vec![(member(manager), p2panda_auth::Access::manage())];
        for writer in writers {
            initial_members.push((member(writer), p2panda_auth::Access::write()));
        }
        let body = encode_body(&GroupAction::Create { initial_members }).unwrap();
        let event = sign(manager, 0, None, Some(&body), ext("group.op")).unwrap();
        (event, body)
    }

    fn node(dir: &Path, key: SigningKey, creates: &[&(Event, Vec<u8>)]) -> LocalEvents {
        let node = LocalEvents::open(dir, key).unwrap();
        for (event, body) in creates {
            node.store.ingest(&event.bytes, Some(body), 0).unwrap();
        }
        node
    }

    /// Moves every applied event of `from`'s author, with its body, into `to`'s store.
    fn exchange(from: &LocalEvents, to: &LocalEvents) {
        let carried = from
            .read_store(|store| {
                let mut carried = Vec::new();
                for event in store.applied_events(&from.author(), None, None, usize::MAX)? {
                    let body = store.stored_body(&event.id)?;
                    carried.push((event, body));
                }
                Ok(carried)
            })
            .unwrap();
        for (event, body) in carried {
            to.store
                .ingest(&event.bytes, body.as_deref(), now_ms())
                .unwrap();
        }
    }

    fn talk_for(object: Hash, author: [u8; 32]) -> ChatAnchor {
        ChatAnchor::bind(
            ObjectRef::new(object, author),
            AnchorRelation::TalkFor,
            None,
        )
        .unwrap()
    }

    #[test]
    fn test_a_canonical_binding_names_the_conversation_and_a_withdrawn_one_does_not() {
        let (alice_key, bob_key) = (key(91), key(92));
        let create = create_group(&alice_key, &[&bob_key]);
        let group = create.0.id;
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut alice = node(dirs[0].path(), alice_key, &[&create]);
        let bob = node(dirs[1].path(), bob_key, &[&create]);

        let object = alice.create_note("text/plain", b"the object").unwrap();
        assert_eq!(alice.object_talk(object).unwrap(), ObjectTalk::Unbound);

        let binding = alice
            .send_anchor(group, talk_for(object, alice.author()))
            .unwrap();
        let found = alice.object_talk(object).unwrap();
        assert_eq!(
            found,
            ObjectTalk::Canonical {
                conversation: group,
                binding,
            }
        );
        assert_eq!(found.conversation(), Some(group));

        // Another member reads the same binding once it has the events.
        exchange(&alice, &bob);
        assert_eq!(bob.object_talk(object).unwrap(), found);

        alice
            .send_anchor(group, ChatAnchor::unbind(binding))
            .unwrap();
        let withdrawn = alice.object_talk(object).unwrap();
        assert_eq!(
            withdrawn,
            ObjectTalk::Withdrawn {
                conversation: group
            }
        );
        assert_eq!(withdrawn.conversation(), None);
    }

    #[test]
    fn test_concurrent_bindings_in_one_conversation_are_disputed_with_one_conversation() {
        let (alice_key, bob_key) = (key(93), key(94));
        let create = create_group(&alice_key, &[&bob_key]);
        let group = create.0.id;
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut alice = node(dirs[0].path(), alice_key, &[&create]);
        let mut bob = node(dirs[1].path(), bob_key, &[&create]);

        let object = alice.create_note("text/plain", b"the object").unwrap();
        exchange(&alice, &bob);
        // Both members see the same object and conversation frontier, then
        // independently bind that object to the same conversation.
        alice
            .send_anchor(group, talk_for(object, alice.author()))
            .unwrap();
        bob.send_anchor(group, talk_for(object, alice.author()))
            .unwrap();
        exchange(&bob, &alice);

        assert_eq!(
            alice.object_talk(object).unwrap(),
            ObjectTalk::Disputed {
                conversations: vec![group]
            }
        );
    }

    #[test]
    fn test_two_conversations_claiming_one_object_are_a_dispute_with_both_listed() {
        let (alice_key, bob_key) = (key(93), key(94));
        let first = create_group(&alice_key, &[&bob_key]);
        let second = create_group(&bob_key, &[&alice_key]);
        let dir = tempfile::tempdir().unwrap();
        let bob_dir = tempfile::tempdir().unwrap();
        let mut alice = node(dir.path(), alice_key, &[&first, &second]);
        let mut bob = node(bob_dir.path(), bob_key, &[&first, &second]);

        let object = alice.create_note("text/plain", b"the object").unwrap();
        exchange(&alice, &bob);
        alice
            .send_anchor(first.0.id, talk_for(object, alice.author()))
            .unwrap();
        bob.send_anchor(second.0.id, talk_for(object, alice.author()))
            .unwrap();
        exchange(&bob, &alice);

        let mut expected = vec![first.0.id, second.0.id];
        expected.sort_by_key(|hash| *hash.as_bytes());
        let found = alice.object_talk(object).unwrap();
        assert_eq!(
            found,
            ObjectTalk::Disputed {
                conversations: expected
            }
        );
        assert_eq!(found.conversation(), None);
    }

    #[test]
    fn test_a_binding_under_another_author_or_in_an_unread_group_is_ignored() {
        let (alice_key, bob_key, carol_key) = (key(95), key(96), key(97));
        let create = create_group(&alice_key, &[&bob_key]);
        let group = create.0.id;
        let dirs = [
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        ];
        let mut alice = node(dirs[0].path(), alice_key, &[&create]);
        let mut bob = node(dirs[1].path(), bob_key, &[&create]);
        let carol = node(dirs[2].path(), carol_key, &[&create]);

        // Bob binds Alice's object ID under his own key: a claim about another object.
        let object = alice.create_note("text/plain", b"the object").unwrap();
        exchange(&alice, &bob);
        bob.send_anchor(group, talk_for(object, bob.author()))
            .unwrap();
        exchange(&bob, &alice);
        assert_eq!(alice.object_talk(object).unwrap(), ObjectTalk::Unbound);

        // A real binding in a group Carol is not in: Carol sees the object (a note in no
        // group) but not the binding.
        alice
            .send_anchor(group, talk_for(object, alice.author()))
            .unwrap();
        exchange(&alice, &carol);
        exchange(&bob, &carol);
        assert!(matches!(
            alice.object_talk(object).unwrap(),
            ObjectTalk::Canonical { .. }
        ));
        assert_eq!(carol.object_talk(object).unwrap(), ObjectTalk::Unbound);
    }

    #[test]
    fn test_an_object_this_node_cannot_see_is_refused_like_the_talk_page() {
        let (alice_key, bob_key, carol_key) = (key(98), key(99), key(100));
        let create = create_group(&alice_key, &[&bob_key]);
        let group = create.0.id;
        let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
        let mut alice = node(dirs[0].path(), alice_key, &[&create]);
        let carol = node(dirs[1].path(), carol_key, &[&create]);

        let unknown = Hash::digest(b"no such object");
        assert_eq!(
            carol.object_talk(unknown).unwrap_err().to_string(),
            NOT_VISIBLE
        );

        // A message in the group is an object only members see.
        let object = alice
            .send_chat(group, ChatMessage::new("the object", Vec::new()).unwrap())
            .unwrap();
        alice
            .send_anchor(group, talk_for(object, alice.author()))
            .unwrap();
        exchange(&alice, &carol);
        assert_eq!(
            carol.object_talk(object).unwrap_err().to_string(),
            carol.talk_page(object).unwrap_err().to_string()
        );
    }
}
