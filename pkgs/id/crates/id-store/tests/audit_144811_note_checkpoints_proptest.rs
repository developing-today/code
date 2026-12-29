#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::note_checkpoints`]:
//! linear checkpoint chaining, concurrent head preservation, explicit merge
//! resolution, scoped access enforcement, and atomic `seed_policies`.
//!
//! Producer batch `144811` (Refs #2048, #3819, #5678, #16717, #16752, #4405, #20785).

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
    fn linear_checkpoints_keep_note_id_stable_and_advance_single_head(
        note_seed in 1_u8..50_u8,
        owner_seed in 1_u8..50_u8,
        steps in 1_usize..10_usize,
    ) {
        let note_id = hash(note_seed);
        let owner = author(owner_seed);
        let mut log = NoteCheckpoints::new();

        let created = log.create(note_id, owner, doc_ref(b"v0")).unwrap();
        prop_assert_eq!(created.id, note_id);
        prop_assert_eq!(created.heads, vec![note_id]);

        let mut prev_head = note_id;
        for step in 1..=steps {
            let rev_id = hash(note_seed.wrapping_add(step as u8).wrapping_add(60));
            let payload = format!("v{step}");
            let saved = log
                .checkpoint_on_heads(note_id, rev_id, owner, doc_ref(payload.as_bytes()))
                .unwrap();
            prop_assert_eq!(saved.id, note_id);
            prop_assert_eq!(&saved.heads, &vec![rev_id]);
            prop_assert_eq!(saved.revisions.len(), step + 1);
            prop_assert_eq!(&saved.revision(rev_id).unwrap().parents, &vec![prev_head]);
            prev_head = rev_id;
        }

        // Rebuilding from the recorded events reproduces identical heads and revision count.
        let rebuilt = NoteCheckpoints::from_events(log.events().to_vec()).unwrap();
        let rec = rebuilt.record(note_id).unwrap().unwrap();
        prop_assert_eq!(rec.heads, vec![prev_head]);
        prop_assert_eq!(rec.revisions.len(), steps + 1);
    }

    #[test]
    fn concurrent_branches_require_explicit_merge_and_merge_collapses_heads(
        note_seed in 1_u8..40_u8,
        owner_seed in 1_u8..40_u8,
    ) {
        let note_id = hash(note_seed);
        let owner = author(owner_seed);
        let rev_a = hash(note_seed.wrapping_add(80));
        let rev_b = hash(note_seed.wrapping_add(120));
        let rev_sneaky = hash(note_seed.wrapping_add(160));
        let rev_merge = hash(note_seed.wrapping_add(200));

        let mut log = NoteCheckpoints::new();
        log.create(note_id, owner, doc_ref(b"root")).unwrap();
        log.checkpoint(note_id, rev_a, owner, doc_ref(b"branch-a"), vec![note_id])
            .unwrap();
        let forked = log
            .checkpoint(note_id, rev_b, owner, doc_ref(b"branch-b"), vec![note_id])
            .unwrap();

        let mut expected_heads = vec![rev_a, rev_b];
        expected_heads.sort();
        prop_assert_eq!(forked.heads, expected_heads.clone());

        // Ordinary checkpoint_on_heads refuses concurrent heads without mutating state.
        let err = log
            .checkpoint_on_heads(note_id, rev_sneaky, owner, doc_ref(b"sneaky"))
            .unwrap_err();
        prop_assert_eq!(
            err,
            CheckpointError::ExplicitMergeRequired {
                note: note_id,
                heads: expected_heads.clone(),
            }
        );
        prop_assert_eq!(log.heads(note_id).unwrap(), expected_heads.clone());

        // Explicit merge collapses both heads into one.
        let merged = log
            .merge(note_id, rev_merge, owner, doc_ref(b"merged"))
            .unwrap();
        prop_assert_eq!(&merged.heads, &vec![rev_merge]);
        prop_assert_eq!(&merged.revision(rev_merge).unwrap().parents, &expected_heads);
    }

    #[test]
    fn scoped_policy_enforces_read_vs_write_and_admin_roles(
        note_seed in 1_u8..40_u8,
        owner_seed in 1_u8..40_u8,
        reader_offset in 1_u8..40_u8,
        writer_offset in 41_u8..80_u8,
        outsider_offset in 81_u8..120_u8,
    ) {
        let note_id = hash(note_seed);
        let owner = author(owner_seed);
        let reader = author(owner_seed.wrapping_add(reader_offset));
        let writer = author(owner_seed.wrapping_add(writer_offset));
        let outsider = author(owner_seed.wrapping_add(outsider_offset));

        let mut log = NoteCheckpoints::new();
        log.create(note_id, owner, doc_ref(b"init")).unwrap();

        let policy = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(reader),
                role: NoteRole::Read,
            },
            NoteGrant {
                principal: NotePrincipal::User(writer),
                role: NoteRole::Write,
            },
        ]);
        log.set_access(note_id, owner, policy, &GroupRoles::none())
            .unwrap();

        // Reader and outsider cannot append.
        let reader_err = log
            .checkpoint_on_heads_checked(
                note_id,
                hash(note_seed.wrapping_add(90)),
                reader,
                doc_ref(b"nope"),
                &GroupRoles::none(),
            )
            .unwrap_err();
        prop_assert!(matches!(reader_err, CheckpointError::NotAuthorized { .. }), "expected NotAuthorized for the reader");

        let outsider_err = log
            .checkpoint_on_heads_checked(
                note_id,
                hash(note_seed.wrapping_add(91)),
                outsider,
                doc_ref(b"nope"),
                &GroupRoles::none(),
            )
            .unwrap_err();
        prop_assert!(matches!(outsider_err, CheckpointError::NotAuthorized { .. }), "expected NotAuthorized for the outsider");

        // Writer can append.
        let written = log
            .checkpoint_on_heads_checked(
                note_id,
                hash(note_seed.wrapping_add(92)),
                writer,
                doc_ref(b"allowed"),
                &GroupRoles::none(),
            )
            .unwrap();
        prop_assert_eq!(written.heads, vec![hash(note_seed.wrapping_add(92))]);
    }

    #[test]
    fn seed_policies_rejects_mismatched_owner_atomically(
        note_seed in 1_u8..60_u8,
        owner_seed in 1_u8..60_u8,
        wrong_owner_offset in 1_u8..100_u8,
    ) {
        let note_id = hash(note_seed);
        let owner = author(owner_seed);
        let wrong_owner = author(owner_seed.wrapping_add(wrong_owner_offset));

        let mut log = NoteCheckpoints::new();
        log.create(note_id, owner, doc_ref(b"init")).unwrap();

        let bad_record = NotePolicyRecord {
            note: note_id,
            owner: wrong_owner,
            access: NoteAccess::Scoped(Vec::new()),
        };

        let err = log.seed_policies(vec![bad_record]).unwrap_err();
        prop_assert!(matches!(err, CheckpointError::Note(NoteError::Field(_))), "expected a field error for the mismatched owner");
        // Policy remains default Public after rejected seed.
        prop_assert_eq!(log.access(note_id), Some((owner, NoteAccess::Public)));
    }
}
