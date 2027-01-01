//! Pass 5 Batch 27 (`043602`) property-based tests for `id_store::note_checkpoints`.
//!
//! Validates fork/explicit-merge invariants, order-independent `from_events`
//! fold reconstruction, scoped access enforcement (`Read`/`Write`/`Admin`) with
//! policy persistence across rebuilds, and `GroupRoles` / unknown-note fail-closed
//! behavior.
//!
//! Refs #16717

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    CheckpointError, GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_of(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn author_of(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn doc_ref(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes)
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err}")))
}

proptest! {
    #[test]
    fn fork_explicit_merge_and_order_independent_rebuild(
        note_b in 1u8..=60,
        rev1_b in 61u8..=120,
        rev2_b in 121u8..=180,
        merge_b in 181u8..=240,
        owner_b in 1u8..=100,
        collab_b in 101u8..=200,
        p0 in "[a-z0-9 ]{1,24}",
        p1 in "[a-z0-9 ]{1,24}",
        p2 in "[a-z0-9 ]{1,24}",
        pm in "[a-z0-9 ]{1,24}",
    ) {
        let note_id = hash_of(note_b);
        let rev1_id = hash_of(rev1_b);
        let rev2_id = hash_of(rev2_b);
        let merge_id = hash_of(merge_b);
        let owner = author_of(owner_b);
        let collab = author_of(collab_b);

        let mut log = NoteCheckpoints::new();
        let created = log
            .create(note_id, owner, doc_ref(p0.as_bytes())?)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;
        prop_assert_eq!(created.id, note_id);
        prop_assert_eq!(created.heads, vec![note_id]);
        prop_assert!(log.recorded_access(note_id).is_none());
        prop_assert_eq!(log.access(note_id), Some((owner, NoteAccess::Public)));

        // Two concurrent checkpoints from the same parent produce two heads.
        log.checkpoint(note_id, rev1_id, owner, doc_ref(p1.as_bytes())?, vec![note_id])
            .map_err(|err| TestCaseError::fail(format!("rev1 failed: {err}")))?;
        let forked = log
            .checkpoint(note_id, rev2_id, collab, doc_ref(p2.as_bytes())?, vec![note_id])
            .map_err(|err| TestCaseError::fail(format!("rev2 failed: {err}")))?;
        prop_assert_eq!(forked.heads.len(), 2);

        // Ordinary checkpoint_on_heads must refuse multi-head notes without mutating the log.
        let events_before = log.events().len();
        let silent_err = log.checkpoint_on_heads(
            note_id,
            merge_id,
            owner,
            doc_ref(pm.as_bytes())?,
        );
        let explicit_merge = matches!(
            silent_err,
            Err(CheckpointError::ExplicitMergeRequired { note, .. }) if note == note_id
        );
        prop_assert!(explicit_merge);
        prop_assert_eq!(log.events().len(), events_before);

        // Explicit merge joins both heads into a single head.
        let merged = log
            .merge(note_id, merge_id, owner, doc_ref(pm.as_bytes())?)
            .map_err(|err| TestCaseError::fail(format!("merge failed: {err}")))?;
        prop_assert_eq!(merged.heads, vec![merge_id]);

        // Merging a single-head note fails closed with NotConcurrent.
        let not_concurrent = log.merge(
            note_id,
            hash_of(250),
            owner,
            doc_ref(b"extra")?,
        );
        let not_concurrent_err = matches!(
            not_concurrent,
            Err(CheckpointError::NotConcurrent { note, .. }) if note == note_id
        );
        prop_assert!(not_concurrent_err);

        // Rebuilding from reversed events yields identical heads and record.
        let mut reversed = log.events().to_vec();
        reversed.reverse();
        let rebuilt = NoteCheckpoints::from_events(reversed)
            .map_err(|err| TestCaseError::fail(format!("from_events failed: {err}")))?;
        prop_assert_eq!(
            rebuilt.heads(note_id).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            log.heads(note_id).map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );
        prop_assert_eq!(
            rebuilt.record(note_id).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            log.record(note_id).map_err(|e| TestCaseError::fail(format!("{e}")))?,
        );
    }

    #[test]
    fn scoped_access_boundary_and_policy_event_rebuild(
        note_b in 1u8..=80,
        rev_b in 81u8..=160,
        owner_b in 1u8..=50,
        reader_b in 51u8..=100,
        writer_b in 101u8..=150,
        outsider_b in 151u8..=200,
        body in "[a-z0-9 ]{1,24}",
    ) {
        let note_id = hash_of(note_b);
        let rev_id = hash_of(rev_b);
        let owner = author_of(owner_b);
        let reader = author_of(reader_b);
        let writer = author_of(writer_b);
        let outsider = author_of(outsider_b);
        let groups = GroupRoles::none();

        let scoped = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(reader),
                role: NoteRole::Read,
            },
            NoteGrant {
                principal: NotePrincipal::User(writer),
                role: NoteRole::Write,
            },
        ]);

        let mut log = NoteCheckpoints::new();
        log.create_with_access(note_id, owner, doc_ref(body.as_bytes())?, scoped.clone())
            .map_err(|err| TestCaseError::fail(format!("create_with_access failed: {err}")))?;

        prop_assert!(log.may_read(note_id, owner, &groups));
        prop_assert!(log.may_read(note_id, reader, &groups));
        prop_assert!(log.may_read(note_id, writer, &groups));
        prop_assert!(!log.may_read(note_id, outsider, &groups));

        prop_assert!(log.may_append(note_id, owner, &groups));
        prop_assert!(!log.may_append(note_id, reader, &groups));
        prop_assert!(log.may_append(note_id, writer, &groups));
        prop_assert!(!log.may_append(note_id, outsider, &groups));

        // Reader and outsider are refused on checked append without mutating the log.
        let events_before = log.events().len();
        let reader_refused = matches!(
            log.checkpoint_on_heads_checked(
                note_id,
                rev_id,
                reader,
                doc_ref(b"reader-edit")?,
                &groups,
            ),
            Err(CheckpointError::NotAuthorized { note, author })
                if note == note_id && author == reader
        );
        prop_assert!(reader_refused);
        let outsider_refused = matches!(
            log.checkpoint_on_heads_checked(
                note_id,
                rev_id,
                outsider,
                doc_ref(b"outsider-edit")?,
                &groups,
            ),
            Err(CheckpointError::NotAuthorized { note, author })
                if note == note_id && author == outsider
        );
        prop_assert!(outsider_refused);
        prop_assert_eq!(log.events().len(), events_before);

        // Writer can append, but cannot change access policy.
        log.checkpoint_on_heads_checked(
            note_id,
            rev_id,
            writer,
            doc_ref(b"writer-edit")?,
            &groups,
        )
        .map_err(|err| TestCaseError::fail(format!("writer append failed: {err}")))?;

        let writer_refused = matches!(
            log.set_access(note_id, writer, NoteAccess::Public, &groups),
            Err(CheckpointError::NotAuthorized { note, author })
                if note == note_id && author == writer
        );
        prop_assert!(writer_refused);

        // Rebuilding from events alone preserves the scoped boundary (never silently reopens).
        let rebuilt = NoteCheckpoints::from_events(log.events().to_vec())
            .map_err(|err| TestCaseError::fail(format!("rebuild failed: {err}")))?;
        prop_assert_eq!(rebuilt.recorded_access(note_id), Some((owner, scoped)));
        prop_assert!(!rebuilt.may_read(note_id, outsider, &groups));
        prop_assert!(rebuilt.may_append(note_id, writer, &groups));
    }

    #[test]
    fn group_roles_resolution_and_unknown_note_fail_closed(
        note_b in 1u8..=80,
        unknown_b in 81u8..=160,
        group_b in 161u8..=220,
        owner_b in 1u8..=100,
        member_b in 101u8..=200,
        role_idx in 0u8..=2,
    ) {
        let note_id = hash_of(note_b);
        let unknown_id = hash_of(unknown_b);
        let group_id = hash_of(group_b);
        let owner = author_of(owner_b);
        let member = author_of(member_b);
        let role = match role_idx {
            0 => NoteRole::Read,
            1 => NoteRole::Write,
            _ => NoteRole::Admin,
        };

        let mut log = NoteCheckpoints::new();
        let policy = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role,
        }]);
        log.create_with_access(note_id, owner, doc_ref(b"group-note")?, policy)
            .map_err(|err| TestCaseError::fail(format!("create_with_access failed: {err}")))?;

        let no_groups = GroupRoles::none();
        prop_assert!(!log.may_read(note_id, member, &no_groups));

        let with_group = GroupRoles::new(move |g, m| {
            if g == group_id && m == member {
                Some(role)
            } else {
                None
            }
        });
        prop_assert_eq!(log.effective_role(note_id, member, &with_group), Some(role));
        prop_assert!(log.may_read(note_id, member, &with_group));
        prop_assert_eq!(
            log.may_append(note_id, member, &with_group),
            role >= NoteRole::Write
        );

        // Unknown notes fail closed across checked entry points.
        prop_assert_eq!(
            log.set_access(unknown_id, owner, NoteAccess::Public, &no_groups),
            Err(CheckpointError::UnknownNote(unknown_id))
        );
        prop_assert_eq!(
            log.checkpoint_on_heads_checked(
                unknown_id,
                hash_of(251),
                owner,
                doc_ref(b"x")?,
                &no_groups,
            ),
            Err(CheckpointError::UnknownNote(unknown_id))
        );
        let unknown_merge = matches!(
            log.merge_checked(
                unknown_id,
                hash_of(252),
                owner,
                doc_ref(b"x")?,
                &no_groups,
            ),
            Err(CheckpointError::NotConcurrent { note, heads })
                if note == unknown_id && heads.is_empty()
        );
        prop_assert!(unknown_merge);
    }
}
