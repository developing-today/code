//! Pass 6 property-based audit tests for `id_store::notes` (#2048, #3814, #3819, #7849, #16717, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::documents::DocumentRef;
use id_store::notes::{
    AppliedNote, CREATE_KIND, MAX_PARENTS, NoteAccess, NoteError, NoteFoldError, NoteGrant,
    NoteOp, NotePrincipal, NoteRole, REVISE_KIND, SET_ACCESS_KIND, accepting_edits, check_note_op,
    fold_notes, is_note_kind, mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn h(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn author(byte: u8) -> [u8; 32] {
    [byte; 32]
}

fn doc(seed: u8) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", &[seed; 4]).unwrap()
}

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn principal_strategy() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        (1u8..=8).prop_map(|b| NotePrincipal::User(author(b))),
        (1u8..=8).prop_map(|b| NotePrincipal::Group(h(b))),
    ]
}

/// Produces a canonical `NoteAccess` (deduplicated principals sorted by principal order).
fn canonical_access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec((principal_strategy(), role_strategy()), 0..=6).prop_map(|pairs| {
            let raw: Vec<NoteGrant> = pairs
                .into_iter()
                .map(|(principal, role)| NoteGrant { principal, role })
                .collect();
            // Self-merge canonicalizes principal order and deduplicates to min role.
            NoteAccess::Scoped(raw).restrictive_merge(&NoteAccess::Scoped(Vec::new()))
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn restrictive_merge_semilattice_laws_on_canonical_policies(
        a in canonical_access_strategy(),
        b in canonical_access_strategy(),
        c in canonical_access_strategy(),
    ) {
        // Commutativity
        prop_assert_eq!(a.restrictive_merge(&b), b.restrictive_merge(&a));
        // Associativity
        prop_assert_eq!(
            a.restrictive_merge(&b).restrictive_merge(&c),
            a.restrictive_merge(&b.restrictive_merge(&c))
        );
        // Idempotence
        prop_assert_eq!(a.restrictive_merge(&a), a.clone());
        // Public is the identity element on canonical Scoped policies
        prop_assert_eq!(NoteAccess::Public.restrictive_merge(&a), a.clone());
        prop_assert_eq!(a.restrictive_merge(&NoteAccess::Public), a.clone());
        // Public survives iff both heads are Public
        let merged = a.restrictive_merge(&b);
        prop_assert_eq!(
            matches!(merged, NoteAccess::Public),
            matches!(a, NoteAccess::Public) && matches!(b, NoteAccess::Public)
        );
    }

    #[test]
    fn mint_policy_event_id_parent_order_and_dedup_invariance(
        note_b in 1u8..=40,
        author_b in 1u8..=40,
        parent_bytes in prop::collection::vec(1u8..=20, 0..=6),
        access in canonical_access_strategy(),
    ) {
        let note = h(note_b);
        let auth = author(author_b);
        let parents: Vec<Hash> = parent_bytes.iter().copied().map(h).collect();
        let mut rev_parents = parents.clone();
        rev_parents.reverse();
        let mut dup_parents = parents.clone();
        if let Some(&first) = parents.first() {
            dup_parents.push(first);
        }

        let id1 = mint_policy_event_id(note, auth, &parents, &access);
        let id2 = mint_policy_event_id(note, auth, &rev_parents, &access);
        let id3 = mint_policy_event_id(note, auth, &dup_parents, &access);
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(id1, id3);

        // Changing the note ID changes the minted policy event ID.
        let other_note = h(note_b.wrapping_add(100));
        prop_assert_ne!(id1, mint_policy_event_id(other_note, auth, &parents, &access));
    }

    #[test]
    fn check_note_op_enforces_kind_and_parent_bounds(
        parent_count in 0usize..=(MAX_PARENTS + 3),
    ) {
        let parents: Vec<Hash> = (0..parent_count)
            .map(|i| Hash::from_bytes([u8::try_from(i % 250 + 1).unwrap(); 32]))
            .collect();
        let revise_op = NoteOp::Revise {
            note: h(251),
            content: doc(1),
            parents: parents.clone(),
            proposal: None,
        };
        let rev_res = check_note_op(REVISE_KIND, &revise_op);
        if parent_count == 0 || parent_count > MAX_PARENTS {
            prop_assert!(matches!(rev_res, Err(NoteError::Field(_))));
        } else {
            prop_assert!(rev_res.is_ok());
        }

        let policy_op = NoteOp::SetAccess {
            note: h(251),
            access: NoteAccess::Public,
            parents,
        };
        let pol_res = check_note_op(SET_ACCESS_KIND, &policy_op);
        if parent_count > MAX_PARENTS {
            prop_assert!(matches!(pol_res, Err(NoteError::Field(_))));
        } else {
            prop_assert!(pol_res.is_ok());
        }

        // Kind mismatch check
        let is_kind_mismatch = matches!(
            check_note_op(CREATE_KIND, &policy_op),
            Err(NoteError::KindMismatch { .. })
        );
        prop_assert!(is_kind_mismatch);
    }

    #[test]
    fn fold_notes_permutation_invariance_heads_and_accepting_edits(
        rotate_by in 0usize..12,
        include_merge in any::<bool>(),
        proposal_byte in prop::option::of(200u8..=220),
    ) {
        let owner = author(1);
        let co_admin = author(2);
        let note_id = h(10);
        let rev_a = h(11);
        let rev_b = h(12);
        let rev_merge = h(13);
        let pol_1 = h(21);
        let pol_2 = h(22);

        let mut events = vec![
            AppliedNote {
                id: note_id,
                author: owner,
                op: NoteOp::Create { content: doc(1) },
            },
            AppliedNote {
                id: rev_a,
                author: owner,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc(2),
                    parents: vec![note_id],
                    proposal: proposal_byte.map(h),
                },
            },
            AppliedNote {
                id: rev_b,
                author: co_admin,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc(3),
                    parents: vec![note_id],
                    proposal: None,
                },
            },
            AppliedNote {
                id: pol_1,
                author: owner,
                op: NoteOp::SetAccess {
                    note: note_id,
                    access: NoteAccess::Scoped(vec![NoteGrant {
                        principal: NotePrincipal::User(co_admin),
                        role: NoteRole::Admin,
                    }]),
                    parents: Vec::new(),
                },
            },
            AppliedNote {
                id: pol_2,
                author: co_admin,
                op: NoteOp::SetAccess {
                    note: note_id,
                    access: NoteAccess::Public,
                    parents: vec![pol_1],
                },
            },
        ];

        if include_merge {
            events.push(AppliedNote {
                id: rev_merge,
                author: owner,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc(4),
                    parents: vec![rev_b, rev_a],
                    proposal: None,
                },
            });
        }

        let baseline = fold_notes(&events).unwrap();
        prop_assert_eq!(baseline.len(), 1);
        let rec = &baseline[0];
        if include_merge {
            prop_assert_eq!(&rec.heads, &vec![rev_merge]);
        } else {
            prop_assert_eq!(&rec.heads, &vec![rev_a, rev_b]);
        }
        prop_assert_eq!(&rec.policy_heads, &vec![pol_2]);
        prop_assert_eq!(&rec.policy, &Some(NoteAccess::Public));

        let edits = accepting_edits(&baseline);
        prop_assert_eq!(edits.len(), usize::from(proposal_byte.is_some()));

        let mut rotated = events.clone();
        let shift = rotate_by % rotated.len();
        rotated.rotate_left(shift);
        prop_assert_eq!(fold_notes(&rotated).unwrap(), baseline.clone());

        let mut reversed = events;
        reversed.reverse();
        prop_assert_eq!(fold_notes(&reversed).unwrap(), baseline);
    }

    #[test]
    fn applied_note_serde_json_roundtrip(
        note_b in 1u8..=50,
        auth_b in 1u8..=50,
        access in canonical_access_strategy(),
        proposal in prop::option::of(60u8..=90),
    ) {
        let items = vec![
            AppliedNote {
                id: h(note_b),
                author: author(auth_b),
                op: NoteOp::Create { content: doc(1) },
            },
            AppliedNote {
                id: h(note_b.wrapping_add(1)),
                author: author(auth_b),
                op: NoteOp::Revise {
                    note: h(note_b),
                    content: doc(2),
                    parents: vec![h(note_b)],
                    proposal: proposal.map(h),
                },
            },
            AppliedNote {
                id: h(note_b.wrapping_add(2)),
                author: author(auth_b),
                op: NoteOp::SetAccess {
                    note: h(note_b),
                    access,
                    parents: Vec::new(),
                },
            },
        ];
        let encoded = serde_json::to_string(&items).unwrap();
        let decoded: Vec<AppliedNote> = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, items);
    }
}

#[test]
fn fold_notes_rejects_duplicates_orphans_cycles_and_unauthorized_policy() {
    assert!(is_note_kind(CREATE_KIND));
    assert!(is_note_kind(REVISE_KIND));
    assert!(is_note_kind(SET_ACCESS_KIND));
    assert!(!is_note_kind("note.delete"));

    let owner = author(1);
    let intruder = author(9);
    let n1 = h(1);
    let n2 = h(2);

    // Duplicate event ID
    let dup = vec![
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(1) },
        },
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(2) },
        },
    ];
    assert_eq!(fold_notes(&dup), Err(NoteFoldError::DuplicateEvent(n1)));

    // Unknown note
    let orphan = vec![AppliedNote {
        id: h(3),
        author: owner,
        op: NoteOp::Revise {
            note: n1,
            content: doc(1),
            parents: vec![n1],
            proposal: None,
        },
    }];
    assert_eq!(
        fold_notes(&orphan),
        Err(NoteFoldError::UnknownNote {
            revision: h(3),
            note: n1,
        })
    );

    // Cross-note parent
    let cross = vec![
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(1) },
        },
        AppliedNote {
            id: n2,
            author: owner,
            op: NoteOp::Create { content: doc(2) },
        },
        AppliedNote {
            id: h(3),
            author: owner,
            op: NoteOp::Revise {
                note: n1,
                content: doc(3),
                parents: vec![n2],
                proposal: None,
            },
        },
    ];
    assert_eq!(
        fold_notes(&cross),
        Err(NoteFoldError::ParentOfAnotherNote {
            revision: h(3),
            parent: n2,
            note: n2,
        })
    );

    // Revision cycle
    let cycle = vec![
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(1) },
        },
        AppliedNote {
            id: h(3),
            author: owner,
            op: NoteOp::Revise {
                note: n1,
                content: doc(2),
                parents: vec![h(4)],
                proposal: None,
            },
        },
        AppliedNote {
            id: h(4),
            author: owner,
            op: NoteOp::Revise {
                note: n1,
                content: doc(3),
                parents: vec![h(3)],
                proposal: None,
            },
        },
    ];
    assert!(matches!(
        fold_notes(&cycle),
        Err(NoteFoldError::CyclicParent { .. })
    ));

    // Policy naming create as parent -> PolicyParentNotPolicy
    let bad_pol_parent = vec![
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(1) },
        },
        AppliedNote {
            id: h(5),
            author: owner,
            op: NoteOp::SetAccess {
                note: n1,
                access: NoteAccess::Public,
                parents: vec![n1],
            },
        },
    ];
    assert_eq!(
        fold_notes(&bad_pol_parent),
        Err(NoteFoldError::PolicyParentNotPolicy {
            event: h(5),
            parent: n1,
            note: n1,
        })
    );

    // Unauthorized first policy event by non-owner
    let unauth = vec![
        AppliedNote {
            id: n1,
            author: owner,
            op: NoteOp::Create { content: doc(1) },
        },
        AppliedNote {
            id: h(6),
            author: intruder,
            op: NoteOp::SetAccess {
                note: n1,
                access: NoteAccess::Public,
                parents: Vec::new(),
            },
        },
    ];
    assert_eq!(
        fold_notes(&unauth),
        Err(NoteFoldError::UnauthorizedPolicy {
            event: h(6),
            note: n1,
            author: intruder,
        })
    );
}
