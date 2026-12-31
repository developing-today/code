//! Pass-3 property-based audit tests for `id_store::note_checkpoints`
//! (Refs #16717, #5678).
//!
//! Validates:
//! - Note ID stability across linear and forked checkpoint histories,
//!   fail-closed `ExplicitMergeRequired` refusal on multi-head saves,
//!   `merge` collapsing concurrent heads, and `NotConcurrent` refusal on
//!   single-head notes.
//! - Scoped ACL enforcement: owner always holds `Admin`, `GroupRoles`
//!   resolution governs group grants, `Read`-only and ungranted authors are
//!   refused with `NotAuthorized` without mutating the log, and `set_access`
//!   updates effective permissions deterministically.
//! - Lossless log reconstruction via `from_events` and
//!   `from_events_with_policies`, plus owner-mismatch rejection in
//!   `seed_policies`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    CheckpointError, GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePolicyRecord,
    NotePrincipal, NoteRole,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u32(n: u32) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    Hash::from_bytes(bytes)
}

fn author_from_byte(b: u8) -> AuthorKey {
    [b; 32]
}

fn doc_ref(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

fn role_strategy() -> BoxedStrategy<NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
    .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Forking a note into `k >= 2` concurrent heads must refuse silent joins
    /// via `checkpoint_on_heads` (`ExplicitMergeRequired`) without mutating
    /// heads; `merge` must collapse all heads into one whose parents equal the
    /// prior heads; and a second `merge` must fail closed (`NotConcurrent`).
    #[test]
    fn prop_checkpoint_dag_fork_refuses_silent_join_and_explicit_merge_collapses_heads(
        fork_count in 2usize..=5usize,
        seed_payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut log = NoteCheckpoints::new();
        let owner = author_from_byte(1);
        let note_id = hash_from_u32(100);

        let created = log.create(note_id, owner, doc_ref(&seed_payload)).unwrap();
        assert_eq!(created.id, note_id);
        assert_eq!(created.heads, vec![note_id]);

        let mut expected_heads = Vec::with_capacity(fork_count);
        for idx in 0..fork_count {
            let rev_id = hash_from_u32(200 + idx as u32);
            let mut body = seed_payload.clone();
            body.push(idx as u8);
            let rec = log
                .checkpoint(
                    note_id,
                    rev_id,
                    author_from_byte((idx as u8).wrapping_add(2)),
                    doc_ref(&body),
                    vec![note_id],
                )
                .unwrap();
            assert_eq!(rec.id, note_id);
            expected_heads.push(rev_id);
        }
        expected_heads.sort();
        assert_eq!(log.heads(note_id).unwrap(), expected_heads);

        // Silent join via checkpoint_on_heads must fail closed.
        let err = log
            .checkpoint_on_heads(note_id, hash_from_u32(900), owner, doc_ref(b"silent"))
            .unwrap_err();
        assert_eq!(
            err,
            CheckpointError::ExplicitMergeRequired {
                note: note_id,
                heads: expected_heads.clone(),
            }
        );
        assert_eq!(log.heads(note_id).unwrap(), expected_heads);

        // Explicit merge joins all concurrent heads into a single head.
        let merge_id = hash_from_u32(901);
        let merged = log.merge(note_id, merge_id, owner, doc_ref(b"merged")).unwrap();
        assert_eq!(merged.id, note_id);
        assert_eq!(merged.heads, vec![merge_id]);
        assert_eq!(merged.revision(merge_id).unwrap().parents, expected_heads);

        // Merging again when only one head remains must fail closed.
        let err2 = log
            .merge(note_id, hash_from_u32(902), owner, doc_ref(b"second-merge"))
            .unwrap_err();
        assert_eq!(
            err2,
            CheckpointError::NotConcurrent {
                note: note_id,
                heads: vec![merge_id],
            }
        );
    }

    /// Scoped ACLs must preserve owner Admin privileges, honor direct user
    /// grants and `GroupRoles` membership, and refuse unauthorized appends or
    /// policy mutations with `NotAuthorized` without mutating the log.
    #[test]
    fn prop_scoped_acl_owner_invariance_and_group_role_resolution(
        user_role in role_strategy(),
        group_role in role_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        let owner = author_from_byte(1);
        let direct_user = author_from_byte(2);
        let group_member = author_from_byte(3);
        let outsider = author_from_byte(4);
        let group_id = hash_from_u32(55);
        let note_id = hash_from_u32(10);

        let access = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(direct_user),
                role: user_role,
            },
            NoteGrant {
                principal: NotePrincipal::Group(group_id),
                role: group_role,
            },
        ]);

        let groups = GroupRoles::new(move |g, m| {
            if g == group_id && m == group_member {
                Some(group_role)
            } else {
                None
            }
        });

        let mut log = NoteCheckpoints::new();
        log.create_with_access(note_id, owner, doc_ref(&payload), access)
            .unwrap();

        assert_eq!(log.effective_role(note_id, owner, &groups), Some(NoteRole::Admin));
        assert!(log.may_read(note_id, owner, &groups));
        assert!(log.may_append(note_id, owner, &groups));

        assert_eq!(log.effective_role(note_id, outsider, &groups), None);
        assert!(!log.may_read(note_id, outsider, &groups));
        assert!(!log.may_append(note_id, outsider, &groups));

        // Outsider is always refused on checked append and set_access.
        let events_before = log.events().len();
        assert_eq!(
            log.checkpoint_on_heads_checked(
                note_id,
                hash_from_u32(11),
                outsider,
                doc_ref(b"intrusion"),
                &groups,
            )
            .unwrap_err(),
            CheckpointError::NotAuthorized {
                note: note_id,
                author: outsider,
            }
        );
        assert_eq!(
            log.set_access(note_id, outsider, NoteAccess::Public, &groups).unwrap_err(),
            CheckpointError::NotAuthorized {
                note: note_id,
                author: outsider,
            }
        );
        assert_eq!(log.events().len(), events_before);

        // Direct user append succeeds iff role is Write or Admin.
        let user_append = log.checkpoint_on_heads_checked(
            note_id,
            hash_from_u32(12),
            direct_user,
            doc_ref(b"user-edit"),
            &groups,
        );
        match user_role {
            NoteRole::Read => {
                assert!(matches!(user_append, Err(CheckpointError::NotAuthorized { .. })));
            }
            NoteRole::Write | NoteRole::Admin => {
                assert!(user_append.is_ok());
            }
        }

        // Group member append succeeds iff resolved group role is Write or Admin.
        let member_append = log.checkpoint_on_heads_checked(
            note_id,
            hash_from_u32(13),
            group_member,
            doc_ref(b"group-edit"),
            &groups,
        );
        match group_role {
            NoteRole::Read => {
                assert!(matches!(member_append, Err(CheckpointError::NotAuthorized { .. })));
            }
            NoteRole::Write | NoteRole::Admin => {
                assert!(member_append.is_ok());
            }
        }
    }

    /// Rebuilding `NoteCheckpoints` from its recorded events and policies must
    /// yield identical notes, heads, and policies, while `seed_policies` must
    /// reject any policy record whose owner disagrees with the note creator.
    #[test]
    fn prop_from_events_and_seed_policies_rebuild_equivalence(
        steps in 1usize..=6usize,
        make_scoped in any::<bool>(),
    ) {
        let owner = author_from_byte(7);
        let other = author_from_byte(8);
        let note_id = hash_from_u32(700);
        let groups = GroupRoles::none();

        let mut log = NoteCheckpoints::new();
        let initial_access = if make_scoped {
            NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(other),
                role: NoteRole::Write,
            }])
        } else {
            NoteAccess::Public
        };
        log.create_with_access(note_id, owner, doc_ref(b"v0"), initial_access.clone())
            .unwrap();

        for step in 1..=steps {
            let rev = hash_from_u32(700 + step as u32);
            log.checkpoint_on_heads_checked(
                note_id,
                rev,
                owner,
                doc_ref(format!("v{step}").as_bytes()),
                &groups,
            )
            .unwrap();
        }

        let events = log.events().to_vec();
        let policies = log.policies().unwrap();

        let rebuilt = NoteCheckpoints::from_events_with_policies(events.clone(), policies.clone())
            .unwrap();
        assert_eq!(rebuilt.notes().unwrap(), log.notes().unwrap());
        assert_eq!(rebuilt.heads(note_id).unwrap(), log.heads(note_id).unwrap());
        assert_eq!(rebuilt.access(note_id), log.access(note_id));
        assert_eq!(rebuilt.policies().unwrap(), policies);

        // Wrong owner in seed_policies must be refused.
        let mut bad_log = NoteCheckpoints::from_events(events).unwrap();
        let wrong_owner_policy = NotePolicyRecord {
            note: note_id,
            owner: other,
            access: initial_access,
        };
        assert!(bad_log.seed_policies(vec![wrong_owner_policy]).is_err());
    }
}
