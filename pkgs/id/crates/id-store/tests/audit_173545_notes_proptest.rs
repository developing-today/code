//! Property-based audit tests for `id_store::notes` (run 173545).
//!
//! Audits `pkgs/id/crates/id-store/src/notes.rs` (Rank #9, seed `4591ab0305`):
//! - `NoteAccess::restrictive_merge` commutativity, associativity, idempotence, and
//!   non-loosening invariants across `Scoped` policies
//! - `NoteAccess::grants_admin_directly` exact user-Admin matching
//! - `mint_policy_event_id` parent-order and duplicate-parent invariance
//! - `check_note_op` `SetAccess` parent bounds (`0..=MAX_PARENTS`, no duplicates) and
//!   `KindMismatch` enforcement; `is_note_kind` completeness
//!
//! Refs #4405, #20785, #3814, #16717

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::notes::{
    CREATE_KIND, MAX_PARENTS, NoteAccess, NoteError, NoteGrant, NoteOp, NotePrincipal, NoteRole,
    REVISE_KIND, SET_ACCESS_KIND, check_note_op, is_note_kind, mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn principal_strategy() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        (0u8..8u8).prop_map(|b| NotePrincipal::User([b; 32])),
        (0u8..8u8).prop_map(|b| NotePrincipal::Group(Hash::digest([b]))),
    ]
}

fn grant_strategy() -> impl Strategy<Value = NoteGrant> {
    (principal_strategy(), role_strategy())
        .prop_map(|(principal, role)| NoteGrant { principal, role })
}

fn scoped_access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop::collection::vec(grant_strategy(), 0..10).prop_map(NoteAccess::Scoped)
}

fn distinct_hashes(count: usize, salt: u64) -> Vec<Hash> {
    (0..count)
        .map(|i| {
            let mut buf = [0u8; 16];
            buf[..8].copy_from_slice(&salt.to_le_bytes());
            buf[8..].copy_from_slice(&(i as u64).to_le_bytes());
            Hash::digest(buf)
        })
        .collect()
}

#[test]
fn note_kind_constants_and_classifier_are_consistent() {
    assert!(is_note_kind(CREATE_KIND));
    assert!(is_note_kind(REVISE_KIND));
    assert!(is_note_kind(SET_ACCESS_KIND));
    assert!(!is_note_kind("note.delete"));
    assert!(!is_note_kind("document.put"));
    assert_eq!(
        NoteAccess::Public.restrictive_merge(&NoteAccess::Public),
        NoteAccess::Public
    );
}

proptest! {
    #[test]
    fn restrictive_merge_scoped_is_commutative_associative_and_idempotent(
        a in scoped_access_strategy(),
        b in scoped_access_strategy(),
        c in scoped_access_strategy(),
    ) {
        let ab = a.restrictive_merge(&b);
        let ba = b.restrictive_merge(&a);
        prop_assert_eq!(&ab, &ba);

        let ab_c = ab.restrictive_merge(&c);
        let a_bc = a.restrictive_merge(&b.restrictive_merge(&c));
        prop_assert_eq!(&ab_c, &a_bc);

        let aa = a.restrictive_merge(&a);
        prop_assert_eq!(&aa, &aa.restrictive_merge(&aa));
    }

    #[test]
    fn restrictive_merge_scoped_never_loosens_any_principal_and_deduplicates(
        a in scoped_access_strategy(),
        b in scoped_access_strategy(),
    ) {
        let merged = a.restrictive_merge(&b);
        let NoteAccess::Scoped(merged_grants) = merged else {
            prop_assert!(false, "merging two Scoped policies must stay Scoped");
            unreachable!();
        };

        // No duplicate principals in merged output.
        for (idx, g) in merged_grants.iter().enumerate() {
            prop_assert!(
                merged_grants[idx + 1..]
                    .iter()
                    .all(|other| other.principal != g.principal)
            );
        }

        // Every principal's role is <= every grant for that principal in a or b.
        let NoteAccess::Scoped(la) = &a else { unreachable!() };
        let NoteAccess::Scoped(rb) = &b else { unreachable!() };
        for g in &merged_grants {
            for orig in la.iter().chain(rb.iter()) {
                if orig.principal == g.principal {
                    prop_assert!(g.role <= orig.role);
                }
            }
        }
    }

    #[test]
    fn grants_admin_directly_matches_only_user_admin_grant(
        grants in prop::collection::vec(grant_strategy(), 0..10),
        author_byte in 0u8..8u8,
    ) {
        let author = [author_byte; 32];
        prop_assert!(!NoteAccess::Public.grants_admin_directly(author));

        let expected = grants.iter().any(|g| {
            g.principal == NotePrincipal::User(author) && g.role == NoteRole::Admin
        });
        let access = NoteAccess::Scoped(grants);
        prop_assert_eq!(access.grants_admin_directly(author), expected);
    }

    #[test]
    fn mint_policy_event_id_is_parent_order_and_duplicate_invariant(
        note_seed in any::<[u8; 8]>(),
        author_byte in any::<u8>(),
        parent_count in 0usize..=8usize,
        salt in any::<u64>(),
        access in prop_oneof![Just(NoteAccess::Public), scoped_access_strategy()],
    ) {
        let note = Hash::digest(note_seed);
        let author = [author_byte; 32];
        let parents = distinct_hashes(parent_count, salt);

        let mut reversed = parents.clone();
        reversed.reverse();

        let mut duplicated = parents.clone();
        duplicated.extend(parents.iter().copied());

        let id_orig = mint_policy_event_id(note, author, &parents, &access);
        let id_rev = mint_policy_event_id(note, author, &reversed, &access);
        let id_dup = mint_policy_event_id(note, author, &duplicated, &access);

        prop_assert_eq!(id_orig, id_rev);
        prop_assert_eq!(id_orig, id_dup);
    }

    #[test]
    fn check_note_op_enforces_set_access_parent_bounds_and_kind_matching(
        note_seed in any::<[u8; 8]>(),
        valid_count in 0usize..=MAX_PARENTS,
        extra in 1usize..=8usize,
        salt in any::<u64>(),
        access in prop_oneof![Just(NoteAccess::Public), scoped_access_strategy()],
    ) {
        let note = Hash::digest(note_seed);
        let valid_op = NoteOp::SetAccess {
            note,
            access: access.clone(),
            parents: distinct_hashes(valid_count, salt),
        };
        prop_assert!(check_note_op(SET_ACCESS_KIND, &valid_op).is_ok());
        prop_assert!(valid_op.content().is_none());

        // Mismatched kind is rejected.
        prop_assert!(matches!(
            check_note_op(CREATE_KIND, &valid_op),
            Err(NoteError::KindMismatch { .. })
        ), "expected NoteError::KindMismatch");
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &valid_op),
            Err(NoteError::KindMismatch { .. })
        ), "expected NoteError::KindMismatch");

        // Exceeding MAX_PARENTS is rejected.
        let too_many_op = NoteOp::SetAccess {
            note,
            access: access.clone(),
            parents: distinct_hashes(MAX_PARENTS + extra, salt),
        };
        prop_assert!(matches!(
            check_note_op(SET_ACCESS_KIND, &too_many_op),
            Err(NoteError::Field(_))
        ));

        // Duplicate parent is rejected.
        let p = Hash::digest(salt.to_le_bytes());
        let dup_op = NoteOp::SetAccess {
            note,
            access,
            parents: vec![p, p],
        };
        prop_assert!(matches!(
            check_note_op(SET_ACCESS_KIND, &dup_op),
            Err(NoteError::Field(_))
        ));
    }
}
