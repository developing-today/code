//! Live validity (writer-set spec §4.6; the last part of #3789).
//!
//! [`crate::idset::project::project`] evaluates `applied` against a pinned
//! resolution `R`, so a saved total never moves. [`EventStore::validity_now`]
//! is the other, explicitly named operation: it asks whether one event is in
//! force under the store's *current* resolution, so a reader can learn that
//! a claim already in a total has since been forked or voided without the
//! total being rewritten.
//!
//! The answers follow `resolve.rs`'s own rules. `APPLIED` is rebuilt inside
//! every ingest transaction, so a stored event that is not applied has
//! already been judged: at or above its author's fork point it is
//! [`Validity::Forked`] (rule 1), and otherwise its authority was voided
//! (rules 2–4), which is [`Validity::Voided`].

use p2panda_core::Hash;
use redb::{ReadableDatabase, ReadableTable};

use super::{
    APPLIED, EventStore, FORKS, HASHES, PROOF_IDS, StoreError, lowest_proof, split_position,
};

/// Whether an event is in force under the current resolution (§4.6). A
/// separate answer space from [`crate::idset::project::WhyNotCounted`]:
/// this reports on a claim that may already be in a total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validity {
    /// Stored and applied.
    Applies,
    /// At or above its author's fork point, or kept only as one of a fork
    /// proof's two headers. Never applies.
    Forked,
    /// Stored and resolved, but not in force: the authority it stood on was
    /// voided (a refused or voided group operation, or content depending on
    /// one by an author who lost access at its position). No fork involved.
    Voided,
    /// Not resolvable from this store: not stored, or still waiting for a
    /// dependency. Never a synonym for `Forked`.
    Unknown,
}

impl EventStore {
    /// The live validity of the event with this ID (§4.6).
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub fn validity_now(&self, id: &Hash) -> Result<Validity, StoreError> {
        let key = id.as_bytes().as_slice();
        let txn = self.db.begin_read()?;
        if txn.open_table(APPLIED)?.get(key)?.is_some() {
            return Ok(Validity::Applies);
        }
        if let Some(position) = txn.open_table(HASHES)?.get(key)? {
            let (author, seq) = split_position(position.value())?;
            let forks = txn.open_table(FORKS)?;
            return Ok(match lowest_proof(&forks, &author)? {
                Some(proof) if seq >= proof.seq => Validity::Forked,
                _ => Validity::Voided,
            });
        }
        if txn.open_table(PROOF_IDS)?.get(key)?.is_some() {
            return Ok(Validity::Forked);
        }
        Ok(Validity::Unknown)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use id_core::membership::AuthId;
    use id_core::waiting::{AuthorKey, WaitingLimits};
    use id_store::chain::{ChainExt, Event, sign};
    use p2panda_auth::group::{GroupAction, GroupMember};
    use p2panda_core::{SeqNum, SigningKey};

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn author(key: &SigningKey) -> AuthorKey {
        *key.verifying_key().as_bytes()
    }

    fn ext(kind: &str, group: Option<Hash>, after: Vec<Hash>) -> ChainExt {
        ChainExt {
            kind: kind.to_owned(),
            group,
            after,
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

    fn open_temp() -> (tempfile::TempDir, EventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        (dir, store)
    }

    fn plain(key: &SigningKey, seq: SeqNum, backlink: Option<Hash>, after: Vec<Hash>) -> Event {
        sign(key, seq, backlink, None, ext("didit.record", None, after)).unwrap()
    }

    fn group_op(
        key: &SigningKey,
        seq: SeqNum,
        backlink: Option<Hash>,
        after: Vec<Hash>,
        group: Option<Hash>,
        action: &GroupAction<AuthId, ()>,
    ) -> (Event, Vec<u8>) {
        let body = id_core::membership::body::encode_body(action).unwrap();
        let event = sign(
            key,
            seq,
            backlink,
            Some(&body),
            ext("group.op", group, after),
        )
        .unwrap();
        (event, body)
    }

    fn individual(key: &SigningKey) -> GroupMember<AuthId> {
        GroupMember::Individual(AuthId::Key(author(key)))
    }

    #[test]
    fn applied_absent_and_waiting_events() {
        let (_dir, mut store) = open_temp();
        let alice = key(2);
        let first = plain(&alice, 0, None, vec![]);
        store.ingest(&first.bytes, 0).unwrap();
        assert_eq!(store.validity_now(&first.id).unwrap(), Validity::Applies);
        assert_eq!(
            store.validity_now(&Hash::from([66; 32])).unwrap(),
            Validity::Unknown
        );
        // An event naming a dependency the store lacks waits: present, and
        // neither applied nor refused yet.
        let waiting = plain(&key(3), 0, None, vec![Hash::from([67; 32])]);
        store.ingest(&waiting.bytes, 0).unwrap();
        assert!(store.waiting_event(&waiting.id).unwrap().is_some());
        assert_eq!(store.validity_now(&waiting.id).unwrap(), Validity::Unknown);
    }

    #[test]
    fn a_later_fork_proof_flips_counted_events_to_forked() {
        let (_dir, mut store) = open_temp();
        let alice = key(16);
        let mut chain: Vec<Event> = Vec::new();
        for seq in 0..4 {
            let event = plain(&alice, seq, chain.last().map(|event| event.id), vec![]);
            store.ingest(&event.bytes, 0).unwrap();
            chain.push(event);
        }
        assert!(
            chain
                .iter()
                .all(|event| store.validity_now(&event.id).unwrap() == Validity::Applies)
        );
        let rival = sign(
            &alice,
            2,
            Some(chain[1].id),
            None,
            ext("rival", None, vec![]),
        )
        .unwrap();
        store.ingest(&rival.bytes, 0).unwrap();
        let answers: Vec<Validity> = chain
            .iter()
            .map(|event| store.validity_now(&event.id).unwrap())
            .collect();
        assert_eq!(
            answers,
            vec![
                Validity::Applies,
                Validity::Applies,
                Validity::Forked,
                Validity::Forked
            ]
        );
        assert_eq!(store.validity_now(&rival.id).unwrap(), Validity::Forked);
    }

    // Oracle: each applied single-writer membership action must change
    // the resolved account roster, with and without intervening content.
    #[test]
    fn test_backlink_only_group_membership_matches_the_signed_author_chain() {
        let (_dir, mut store) = open_temp();
        let (admin, editor) = (key(81), key(82));
        let create = GroupAction::Create {
            initial_members: vec![(individual(&admin), p2panda_auth::Access::manage())],
        };
        let (first, bytes) = group_op(&admin, 0, None, vec![], None, &create);
        let group = first.id;
        store
            .ingest_with_body(&first.bytes, Some(&bytes), 0)
            .unwrap();
        let join = GroupAction::Add {
            member: individual(&editor),
            access: p2panda_auth::Access::write(),
        };
        let (add, body) = group_op(&admin, 1, Some(group), vec![], Some(group), &join);
        store.ingest_with_body(&add.bytes, Some(&body), 0).unwrap();
        assert!(
            store.event_applied(&add.id).unwrap(),
            "expected applied join"
        );
        assert!(
            store.roster(&group).unwrap().contains(&author(&editor)),
            "expected roster inclusion"
        );

        let intermediate = plain(&admin, 2, Some(add.id), vec![]);
        store.ingest(&intermediate.bytes, 0).unwrap();
        let remove = GroupAction::Remove {
            member: individual(&editor),
        };
        let (cut, bytes) = group_op(
            &admin,
            3,
            Some(intermediate.id),
            vec![],
            Some(group),
            &remove,
        );
        store.ingest_with_body(&cut.bytes, Some(&bytes), 0).unwrap();
        assert!(store.event_applied(&cut.id).unwrap());
        assert_eq!(store.roster(&group).unwrap(), vec![author(&admin)]);
    }

    #[test]
    fn a_refused_group_operation_is_voided_not_forked() {
        let (_dir, mut store) = open_temp();
        let (alice, bob, carol) = (key(31), key(32), key(33));
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&alice), p2panda_auth::Access::manage()),
                (individual(&bob), p2panda_auth::Access::manage()),
                (individual(&carol), p2panda_auth::Access::read()),
            ],
        };
        let (create_event, create_body) = group_op(&alice, 0, None, vec![], None, &create);
        store
            .ingest_with_body(&create_event.bytes, Some(&create_body), 0)
            .unwrap();
        // Bob, a manager but not the Admin, changes Carol's role: the group
        // fold refuses it, so it is stored and resolved but not in force.
        let promote = GroupAction::Promote {
            member: individual(&carol),
            access: p2panda_auth::Access::write(),
        };
        let (bob_event, bob_body) = group_op(
            &bob,
            0,
            None,
            vec![create_event.id],
            Some(create_event.id),
            &promote,
        );
        store
            .ingest_with_body(&bob_event.bytes, Some(&bob_body), 0)
            .unwrap();
        assert_eq!(
            store.validity_now(&create_event.id).unwrap(),
            Validity::Applies
        );
        assert_eq!(store.validity_now(&bob_event.id).unwrap(), Validity::Voided);
        assert!(store.fork_proof(&author(&bob)).unwrap().is_none());
    }

    #[test]
    fn test_membership_history_requires_signed_bodies_and_tracks_the_live_resolution() {
        let (_dir, mut store) = open_temp();
        let (admin, reader) = (key(71), key(72));
        let create = GroupAction::Create {
            initial_members: vec![(individual(&admin), p2panda_auth::Access::manage())],
        };
        let (first, body) = group_op(&admin, 0, None, vec![], None, &create);
        let group = first.id;
        let mut tampered = first.bytes.clone();
        tampered[15] ^= 1;
        store.ingest_with_body(&tampered, Some(&body), 0).unwrap();
        assert!(store.membership_history(&group).unwrap().is_none());
        store
            .ingest_with_body(&first.bytes, Some(&body), 0)
            .unwrap();
        let join = GroupAction::Add {
            member: individual(&reader),
            access: p2panda_auth::Access::read(),
        };
        // The bridge must follow non-membership causal intermediaries.
        let link = plain(&admin, 1, Some(group), vec![group]);
        store.ingest(&link.bytes, 0).unwrap();
        let (add, content) = group_op(&admin, 2, Some(link.id), vec![link.id], Some(group), &join);
        store.ingest_with_body(&add.bytes, Some(&body), 0).unwrap();
        assert_eq!(store.membership_history(&group).unwrap().unwrap().len(), 1);
        store.ingest(&add.bytes, 0).unwrap();
        assert!(store.membership_history(&group).unwrap().is_none());
        store
            .ingest_with_body(&add.bytes, Some(&content), 0)
            .unwrap();
        let applied = store.membership_history(&group).unwrap().unwrap();
        assert_eq!(applied.len(), 2);
        assert_eq!(applied[1].id, add.id);
        assert_eq!(applied[1].after, vec![group]);
        assert_eq!(applied[1].author, author(&admin));

        // Injecting the action index without the committed body is never evidence.
        let (_dir2, mut other) = open_temp();
        other
            .ingest_with_action(&first.bytes, Some(&create), 0)
            .unwrap();
        assert!(other.event_applied(&group).unwrap());
        assert!(other.membership_history(&group).unwrap().is_none());

        let rival = plain(&admin, 2, Some(link.id), vec![group]);
        store.ingest(&rival.bytes, 0).unwrap();
        assert_eq!(store.membership_history(&group).unwrap().unwrap().len(), 1);
    }

    #[test]
    fn test_signed_membership_history_omits_policy_refusals() {
        let (_dir, mut store) = open_temp();
        let (admin, manager, reader) = (key(74), key(75), key(76));
        let create = GroupAction::Create {
            initial_members: vec![
                (individual(&admin), p2panda_auth::Access::manage()),
                (individual(&manager), p2panda_auth::Access::manage()),
                (individual(&reader), p2panda_auth::Access::read()),
            ],
        };
        let (first, body) = group_op(&admin, 0, None, vec![], None, &create);
        store
            .ingest_with_body(&first.bytes, Some(&body), 0)
            .unwrap();
        let group = first.id;
        let promote = GroupAction::Promote {
            member: individual(&reader),
            access: p2panda_auth::Access::write(),
        };
        let (void, bytes) = group_op(&manager, 0, None, vec![group], Some(group), &promote);
        store
            .ingest_with_body(&void.bytes, Some(&bytes), 0)
            .unwrap();
        assert_eq!(store.validity_now(&void.id).unwrap(), Validity::Voided);
        assert_eq!(store.membership_history(&group).unwrap().unwrap().len(), 1);
        let (approved, bytes) =
            group_op(&admin, 1, Some(group), vec![void.id], Some(group), &promote);
        store
            .ingest_with_body(&approved.bytes, Some(&bytes), 0)
            .unwrap();
        let applied = store.membership_history(&group).unwrap().unwrap();
        assert_eq!(applied[1].id, approved.id);
        assert_eq!(applied[1].after, vec![group]);
    }
}
