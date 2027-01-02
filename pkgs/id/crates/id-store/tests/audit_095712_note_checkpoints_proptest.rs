//! Property-based invariants for `id_store::note_checkpoints`
//! (audit batch `095712`, 2026-12-28T09:57:12Z).
//!
//! Covers:
//! - `create` vs `create_with_access`: observability of unset policy vs recorded policy
//!   across `recorded_access`, `access`, `policies`, and `from_events` rebuilds.
//! - `GroupRoles` authorization for `effective_role`, `may_read`, `may_append`, and
//!   `checkpoint_on_heads_checked` / `merge_checked`.
//! - `from_events_with_policies` precedence: agreeing seeded records succeed while
//!   disagreeing seeded records and unknown notes fail atomically.
//! - Order-independent `from_events` reconstruction and `NotConcurrent` guard on `merge`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    CheckpointError, GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePolicyRecord,
    NotePrincipal, NoteRole,
};
use id_store::notes::NoteError;
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn author(seed: u8) -> AuthorKey {
    [seed; 32]
}

fn doc_ref(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn create_vs_create_with_access_preserves_unset_policy_observability(
        note_a_seed in 1_u8..60_u8,
        note_b_offset in 1_u8..60_u8,
        owner_seed in 1_u8..60_u8,
        guest_offset in 1_u8..60_u8,
    ) {
        let note_a = hash(note_a_seed);
        let note_b = hash(note_a_seed.wrapping_add(note_b_offset));
        let owner = author(owner_seed);
        let guest = author(owner_seed.wrapping_add(guest_offset));

        let mut log = NoteCheckpoints::new();
        log.create(note_a, owner, doc_ref(b"plain")).unwrap();
        let scoped = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(guest),
            role: NoteRole::Read,
        }]);
        log.create_with_access(note_b, owner, doc_ref(b"scoped"), scoped.clone())
            .unwrap();

        // Plain note has no recorded policy, yet reads as Public via access().
        prop_assert_eq!(log.recorded_access(note_a), None);
        prop_assert_eq!(log.access(note_a), Some((owner, NoteAccess::Public)));

        // Scoped note has recorded policy and survives from_events() without seed_policies().
        prop_assert_eq!(log.recorded_access(note_b), Some((owner, scoped.clone())));
        let policies = log.policies().unwrap();
        prop_assert_eq!(policies.len(), 1);
        prop_assert_eq!(policies[0].note, note_b);
        prop_assert_eq!(policies[0].access.clone(), scoped.clone());

        let rebuilt = NoteCheckpoints::from_events(log.events().to_vec()).unwrap();
        prop_assert_eq!(rebuilt.recorded_access(note_a), None);
        prop_assert_eq!(rebuilt.recorded_access(note_b), Some((owner, scoped)));
    }

    #[test]
    fn group_roles_gate_read_append_and_checked_merge(
        note_seed in 1_u8..40_u8,
        group_seed in 41_u8..80_u8,
        owner_seed in 1_u8..40_u8,
        reader_offset in 1_u8..40_u8,
        writer_offset in 41_u8..80_u8,
    ) {
        let note_id = hash(note_seed);
        let group_id = hash(group_seed);
        let owner = author(owner_seed);
        let group_reader = author(owner_seed.wrapping_add(reader_offset));
        let group_writer = author(owner_seed.wrapping_add(writer_offset));

        let groups = GroupRoles::new(move |g, member| {
            if g != group_id {
                return None;
            }
            if member == group_writer {
                Some(NoteRole::Write)
            } else if member == group_reader {
                Some(NoteRole::Read)
            } else {
                None
            }
        });

        let mut log = NoteCheckpoints::new();
        let policy = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: NoteRole::Write,
        }]);
        log.create_with_access(note_id, owner, doc_ref(b"root"), policy)
            .unwrap();

        prop_assert!(log.may_read(note_id, group_reader, &groups));
        prop_assert!(!log.may_append(note_id, group_reader, &groups));
        prop_assert!(log.may_read(note_id, group_writer, &groups));
        prop_assert!(log.may_append(note_id, group_writer, &groups));

        // Single-head merge_checked refuses with NotConcurrent.
        let single_merge = log
            .merge_checked(note_id, hash(note_seed.wrapping_add(90)), group_writer, doc_ref(b"m"), &groups)
            .unwrap_err();
        prop_assert_eq!(
            single_merge,
            CheckpointError::NotConcurrent {
                note: note_id,
                heads: vec![note_id],
            }
        );

        // Create two concurrent heads, then verify group_reader is refused and group_writer succeeds.
        let h1 = hash(note_seed.wrapping_add(100));
        let h2 = hash(note_seed.wrapping_add(120));
        log.checkpoint_checked(note_id, h1, owner, doc_ref(b"b1"), vec![note_id], &groups)
            .unwrap();
        log.checkpoint_checked(note_id, h2, group_writer, doc_ref(b"b2"), vec![note_id], &groups)
            .unwrap();

        let reader_merge = log
            .merge_checked(note_id, hash(note_seed.wrapping_add(140)), group_reader, doc_ref(b"no"), &groups)
            .unwrap_err();
        let matched = matches!(reader_merge, CheckpointError::NotAuthorized { .. });
        prop_assert!(matched);

        let merge_id = hash(note_seed.wrapping_add(160));
        let merged = log
            .merge_checked(note_id, merge_id, group_writer, doc_ref(b"joined"), &groups)
            .unwrap();
        prop_assert_eq!(merged.heads, vec![merge_id]);
    }

    #[test]
    fn from_events_with_policies_enforces_fold_precedence_and_order_independence(
        note_seed in 1_u8..50_u8,
        owner_seed in 1_u8..50_u8,
    ) {
        let note_id = hash(note_seed);
        let owner = author(owner_seed);
        let rev1 = hash(note_seed.wrapping_add(70));
        let rev2 = hash(note_seed.wrapping_add(110));

        let scoped = NoteAccess::Scoped(Vec::new());
        let mut log = NoteCheckpoints::new();
        log.create_with_access(note_id, owner, doc_ref(b"v0"), scoped.clone())
            .unwrap();
        log.checkpoint_on_heads(note_id, rev1, owner, doc_ref(b"v1"))
            .unwrap();
        log.checkpoint_on_heads(note_id, rev2, owner, doc_ref(b"v2"))
            .unwrap();

        // Reversed event order folds to the identical head and policy.
        let mut reversed = log.events().to_vec();
        reversed.reverse();
        let agreeing = vec![NotePolicyRecord {
            note: note_id,
            owner,
            access: scoped.clone(),
        }];
        let rebuilt = NoteCheckpoints::from_events_with_policies(reversed.clone(), agreeing)
            .unwrap();
        prop_assert_eq!(rebuilt.heads(note_id).unwrap(), vec![rev2]);
        prop_assert_eq!(rebuilt.access(note_id), Some((owner, scoped)));

        // Disagreeing seeded policy conflicts with the folded note.set_access event.
        let disagreeing = vec![NotePolicyRecord {
            note: note_id,
            owner,
            access: NoteAccess::Public,
        }];
        let err = NoteCheckpoints::from_events_with_policies(reversed.clone(), disagreeing)
            .unwrap_err();
        prop_assert!(matches!(err, CheckpointError::Note(NoteError::Field(_))));

        // Seeded policy for an unknown note is rejected with UnknownNote.
        let unknown_note = hash(note_seed.wrapping_add(180));
        let unknown_err = NoteCheckpoints::from_events_with_policies(
            reversed,
            vec![NotePolicyRecord {
                note: unknown_note,
                owner,
                access: NoteAccess::Public,
            }],
        )
        .unwrap_err();
        prop_assert_eq!(unknown_err, CheckpointError::UnknownNote(unknown_note));
    }
}
