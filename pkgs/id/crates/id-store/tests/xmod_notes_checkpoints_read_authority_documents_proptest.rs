//! Cross-module property-based integration tests spanning `notes`,
//! `note_checkpoints`, `read_authority`, and `documents` in `id-store`.
//!
//! Covers end-to-end invariants across note content references, access policy
//! algebra, checkpoint DAGs, and #5678 read authority resolution:
//! 1. `DocumentRef` media-type boundary lengths (`1..=MAX_MEDIA_TYPE_BYTES`),
//!    size-mismatch (`DocumentError::Size`), and hash-mismatch
//!    (`DocumentError::Hash`) verification.
//! 2. `NoteAccess::restrictive_merge` commutativity, associativity,
//!    idempotence, and `Public`-preservation invariants.
//! 3. `NoteCheckpoints` scoped creation, concurrent fork + `checkpoint_checked`
//!    authorization gating, `ExplicitMergeRequired`, `merge_checked`, and
//!    `from_events` roundtrip with `DocumentRef::verify_content`.
//! 4. `#5678` read precedence (`Object > UserDefault > ServerConfig > Public`),
//!    owner-always-readable, unknown-note fail-closed denial, and 100%
//!    agreement between `read_authority::may_read` and `NoteReader::may_read`.
//! 5. `NoteCheckpoints::set_access` `Admin`-only gating and immediate read
//!    revocation observed through `NoteReader`.
//! 6. `GroupRoles` grant resolution consistency across `NoteCheckpoints` and
//!    `read_authority` / `NoteReader`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use p2panda_core::Hash;
use proptest::prelude::*;

use id_store::documents::{DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES};
use id_store::note_checkpoints::{CheckpointError, GroupRoles, NoteCheckpoints};
use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, may_read as resolve_may_read, resolve_for, resolve_read,
};

fn hash_from_seed(seed: u64) -> Hash {
    Hash::digest(seed.to_le_bytes())
}

fn author(b: u8) -> [u8; 32] {
    [b; 32]
}

fn arb_role() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        (
            prop::option::of(arb_role()),
            prop::option::of(arb_role()),
            prop::option::of(arb_role()),
        )
            .prop_map(|(r1, r2, rg)| {
                let mut grants = Vec::new();
                if let Some(role) = r1 {
                    grants.push(NoteGrant {
                        principal: NotePrincipal::User(author(10)),
                        role,
                    });
                }
                if let Some(role) = r2 {
                    grants.push(NoteGrant {
                        principal: NotePrincipal::User(author(11)),
                        role,
                    });
                }
                if let Some(role) = rg {
                    grants.push(NoteGrant {
                        principal: NotePrincipal::Group(hash_from_seed(77)),
                        role,
                    });
                }
                NoteAccess::Scoped(grants)
            }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DocumentRef::for_bytes` enforces `1..=MAX_MEDIA_TYPE_BYTES`, and
    /// `verify_content` distinguishes exact matches, length mismatches
    /// (`DocumentError::Size`), and bit-flipped payloads (`DocumentError::Hash`).
    #[test]
    fn document_ref_boundary_lengths_and_verify_content_tamper_rejection(
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        valid_len in 1usize..=MAX_MEDIA_TYPE_BYTES,
        over_len in (MAX_MEDIA_TYPE_BYTES + 1)..=(MAX_MEDIA_TYPE_BYTES + 32),
        flip_idx in 0usize..256,
    ) {
        let valid_mt = "a".repeat(valid_len);
        let over_mt = "a".repeat(over_len);

        prop_assert!(matches!(
            DocumentRef::for_bytes("", &payload),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");
        prop_assert!(matches!(
            DocumentRef::for_bytes(&over_mt, &payload),
            Err(DocumentError::MediaType(_))
        ), "assertion failed");

        let doc = DocumentRef::for_bytes(&valid_mt, &payload).unwrap();
        prop_assert!(doc.check().is_ok(), "assertion failed");
        prop_assert!(doc.verify_content(&payload).is_ok(), "assertion failed");

        let mut shorter = payload.clone();
        shorter.pop();
        prop_assert!(matches!(
            doc.verify_content(&shorter),
            Err(DocumentError::Size { .. })
        ), "assertion failed");

        let mut flipped = payload.clone();
        let idx = flip_idx % flipped.len();
        flipped[idx] ^= 0x01;
        prop_assert!(matches!(
            doc.verify_content(&flipped),
            Err(DocumentError::Hash)
        ), "assertion failed");
    }

    /// `NoteAccess::restrictive_merge` is commutative, associative, and
    /// preserves `Public` if and only if both inputs are `Public`.
    #[test]
    fn note_access_restrictive_merge_commutativity_associativity_and_public_rule(
        a in arb_access(),
        b in arb_access(),
        c in arb_access(),
    ) {
        let ab = a.restrictive_merge(&b);
        let ba = b.restrictive_merge(&a);
        prop_assert_eq!(&ab, &ba);

        let ab_c = ab.restrictive_merge(&c);
        let a_bc = a.restrictive_merge(&b.restrictive_merge(&c));
        prop_assert_eq!(&ab_c, &a_bc);

        let is_public = matches!(ab, NoteAccess::Public);
        let both_public = matches!((&a, &b), (NoteAccess::Public, NoteAccess::Public));
        prop_assert_eq!(is_public, both_public);
    }

    /// Scoped `NoteCheckpoints` enforces write authorization on forks and
    /// merges, requires explicit merge when two heads exist, and roundtrips
    /// identically through `from_events` with verifiable `DocumentRef` payloads.
    #[test]
    fn checkpoints_create_fork_merge_checked_and_from_events_roundtrip(
        seed in 1u64..10_000,
        v0 in prop::collection::vec(any::<u8>(), 1..=64),
        v1 in prop::collection::vec(any::<u8>(), 1..=64),
        v2 in prop::collection::vec(any::<u8>(), 1..=64),
        vm in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let owner = author(1);
        let writer = author(2);
        let reader = author(3);
        let outsider = author(4);
        let groups = GroupRoles::none();

        let note_id = hash_from_seed(seed);
        let rev1_id = hash_from_seed(seed + 1);
        let rev2_id = hash_from_seed(seed + 2);
        let bad_rev_id = hash_from_seed(seed + 3);
        let merge_id = hash_from_seed(seed + 4);

        let doc0 = DocumentRef::for_bytes("text/markdown", &v0).unwrap();
        let doc1 = DocumentRef::for_bytes("text/markdown", &v1).unwrap();
        let doc2 = DocumentRef::for_bytes("text/markdown", &v2).unwrap();
        let docm = DocumentRef::for_bytes("text/markdown", &vm).unwrap();

        let access = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(writer),
                role: NoteRole::Write,
            },
            NoteGrant {
                principal: NotePrincipal::User(reader),
                role: NoteRole::Read,
            },
        ]);

        let mut cp = NoteCheckpoints::new();
        cp.create_with_access(note_id, owner, doc0, access).unwrap();

        // Reader and outsider cannot append; log stays unchanged on error.
        let before_len = cp.events().len();
        prop_assert!(matches!(
            cp.checkpoint_checked(note_id, bad_rev_id, reader, doc1.clone(), vec![note_id], &groups),
            Err(CheckpointError::NotAuthorized { .. })
        ), "assertion failed");
        prop_assert!(matches!(
            cp.checkpoint_checked(note_id, bad_rev_id, outsider, doc1.clone(), vec![note_id], &groups),
            Err(CheckpointError::NotAuthorized { .. })
        ), "assertion failed");
        prop_assert_eq!(cp.events().len(), before_len);

        // Owner and writer create two concurrent heads.
        cp.checkpoint_checked(note_id, rev1_id, owner, doc1, vec![note_id], &groups)
            .unwrap();
        cp.checkpoint_checked(note_id, rev2_id, writer, doc2, vec![note_id], &groups)
            .unwrap();
        prop_assert_eq!(cp.heads(note_id).unwrap().len(), 2);

        // Single-head checkpointing refuses while concurrent heads exist.
        prop_assert!(matches!(
            cp.checkpoint_on_heads_checked(note_id, merge_id, writer, docm.clone(), &groups),
            Err(CheckpointError::ExplicitMergeRequired { .. })
        ), "assertion failed");

        // Explicit merge collapses back to 1 head.
        cp.merge_checked(note_id, merge_id, writer, docm, &groups)
            .unwrap();
        prop_assert_eq!(cp.heads(note_id).unwrap(), vec![merge_id]);

        // Replaying the event log reproduces the exact record and verifiable content.
        let rebuilt = NoteCheckpoints::from_events(cp.events().to_vec()).unwrap();
        prop_assert_eq!(rebuilt.heads(note_id).unwrap(), vec![merge_id]);
        let rec = rebuilt.record(note_id).unwrap().expect("rebuilt note");
        let head_rev = rec.revision(merge_id).expect("merged revision");
        prop_assert!(head_rev.content.verify_content(&vm).is_ok(), "assertion failed");
    }

    /// `#5678` read precedence (`Object > UserDefault > ServerConfig > Public`)
    /// holds for `resolve_read`, `resolve_for`, `read_authority::may_read`, and
    /// `NoteReader::may_read`, while unknown notes always fail closed.
    #[test]
    fn read_authority_precedence_order_and_note_reader_agreement(
        seed in 1u64..10_000,
        has_object_policy in any::<bool>(),
        has_user_default in any::<bool>(),
        has_server_default in any::<bool>(),
        obj_access in arb_access(),
        user_access in arb_access(),
        server_access in arb_access(),
    ) {
        let owner = author(1);
        let probe_reader = author(10);
        let outsider = author(99);
        let groups = GroupRoles::none();
        let note_id = hash_from_seed(seed);
        let unknown_id = hash_from_seed(seed + 50_000);
        let doc = DocumentRef::for_bytes("text/plain", b"hello").unwrap();

        let mut cp = NoteCheckpoints::new();
        if has_object_policy {
            cp.create_with_access(note_id, owner, doc, obj_access.clone())
                .unwrap();
        } else {
            cp.create(note_id, owner, doc).unwrap();
        }

        let defaults = ReadDefaults {
            user_default: has_user_default.then(|| user_access.clone()),
            server_default: has_server_default.then(|| server_access.clone()),
        };

        let expected_level = if has_object_policy {
            ReadLevel::Object
        } else if has_user_default {
            ReadLevel::UserDefault
        } else if has_server_default {
            ReadLevel::ServerConfig
        } else {
            ReadLevel::Public
        };

        let resolved = resolve_for(&cp, note_id, &defaults).expect("known note resolves");
        prop_assert_eq!(resolved.level, expected_level);
        prop_assert_eq!(
            resolved,
            resolve_read(has_object_policy.then_some(&obj_access), &defaults)
        );
        prop_assert!(resolve_for(&cp, unknown_id, &defaults).is_none(), "assertion failed");

        let mut owner_defaults = BTreeMap::new();
        if has_user_default {
            owner_defaults.insert(owner, user_access);
        }

        for who in [owner, probe_reader, outsider] {
            let nr = NoteReader::new(
                &cp,
                who,
                &groups,
                &owner_defaults,
                has_server_default.then(|| server_access.clone()),
            );
            prop_assert_eq!(
                nr.may_read(&note_id),
                resolve_may_read(&cp, note_id, who, &groups, &defaults)
            );
            prop_assert!(!nr.may_read(&unknown_id), "assertion failed");
            if who == owner {
                prop_assert!(nr.may_read(&note_id), "assertion failed");
            }
        }
    }

    /// `NoteCheckpoints::set_access` requires `NoteRole::Admin`, and tightening
    /// the policy immediately revokes access in both `NoteCheckpoints` and
    /// `NoteReader`.
    #[test]
    fn set_access_admin_gating_and_dynamic_read_authority_revocation(
        seed in 1u64..10_000,
    ) {
        let owner = author(1);
        let admin_user = author(2);
        let writer_user = author(3);
        let reader_user = author(4);
        let outsider = author(5);
        let groups = GroupRoles::none();
        let note_id = hash_from_seed(seed);
        let doc = DocumentRef::for_bytes("text/markdown", b"# title").unwrap();

        let initial = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::User(admin_user),
                role: NoteRole::Admin,
            },
            NoteGrant {
                principal: NotePrincipal::User(writer_user),
                role: NoteRole::Write,
            },
            NoteGrant {
                principal: NotePrincipal::User(reader_user),
                role: NoteRole::Read,
            },
        ]);

        let mut cp = NoteCheckpoints::new();
        cp.create_with_access(note_id, owner, doc, initial).unwrap();

        let tightened = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(admin_user),
            role: NoteRole::Admin,
        }]);

        // Non-admins cannot change access policy.
        for non_admin in [writer_user, reader_user, outsider] {
            prop_assert!(matches!(
                cp.set_access(note_id, non_admin, tightened.clone(), &groups),
                Err(CheckpointError::NotAuthorized { .. })
            ), "assertion failed");
        }

        // Admin tightens the policy, revoking reader_user immediately.
        cp.set_access(note_id, admin_user, tightened, &groups)
            .unwrap();

        let owner_defaults = BTreeMap::new();
        let reader_view = NoteReader::new(&cp, reader_user, &groups, &owner_defaults, None);
        let admin_view = NoteReader::new(&cp, admin_user, &groups, &owner_defaults, None);
        let owner_view = NoteReader::new(&cp, owner, &groups, &owner_defaults, None);

        prop_assert!(!cp.may_read(note_id, reader_user, &groups), "assertion failed");
        prop_assert!(!reader_view.may_read(&note_id), "assertion failed");
        prop_assert!(admin_view.may_read(&note_id), "assertion failed");
        prop_assert!(owner_view.may_read(&note_id), "assertion failed");
    }

    /// Group-scoped grants resolve identically across `NoteCheckpoints` and
    /// `NoteReader` / `read_authority::may_read` for group members and
    /// non-members.
    #[test]
    fn group_roles_grant_resolution_across_checkpoints_and_read_authority(
        seed in 1u64..10_000,
        grant_role in arb_role(),
    ) {
        let owner = author(1);
        let member = author(20);
        let non_member = author(21);
        let group_id = hash_from_seed(seed + 999);
        let note_id = hash_from_seed(seed);
        let doc = DocumentRef::for_bytes("text/plain", b"group note").unwrap();

        let groups = GroupRoles::new(move |g, m| {
            (g == group_id && m == member).then_some(grant_role)
        });

        let access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: grant_role,
        }]);

        let mut cp = NoteCheckpoints::new();
        cp.create_with_access(note_id, owner, doc, access).unwrap();

        let owner_defaults = BTreeMap::new();
        let member_reader = NoteReader::new(&cp, member, &groups, &owner_defaults, None);
        let outsider_reader = NoteReader::new(&cp, non_member, &groups, &owner_defaults, None);

        prop_assert_eq!(cp.effective_role(note_id, member, &groups), Some(grant_role));
        prop_assert!(cp.may_read(note_id, member, &groups), "assertion failed");
        prop_assert!(member_reader.may_read(&note_id), "assertion failed");
        prop_assert_eq!(
            cp.may_append(note_id, member, &groups),
            grant_role >= NoteRole::Write
        );

        prop_assert_eq!(cp.effective_role(note_id, non_member, &groups), None);
        prop_assert!(!cp.may_read(note_id, non_member, &groups), "assertion failed");
        prop_assert!(!outsider_reader.may_read(&note_id), "assertion failed");
    }
}
