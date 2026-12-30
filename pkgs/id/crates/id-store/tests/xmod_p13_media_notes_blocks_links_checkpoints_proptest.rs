//! Phase 13 Completion cross-module property-based integration tests for
//! `media`, `notes`, `note_blocks`, `note_links`, and `note_checkpoints` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::documents::DocumentRef;
use id_store::media::{
    MEDIA_KIND, MEDIA_REMOVAL_KIND, MediaError, MediaRef, MediaSort, is_media_kind,
    is_media_removal_kind,
};
use id_store::note_checkpoints::{
    GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use p2panda_core::Hash;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `MediaRef::for_bytes` must validate matching content, detect single-byte
    /// tampering with `MediaError::Hash`, and detect length mismatches with
    /// `MediaError::Size`.
    #[test]
    fn prop_media_ref_verification_and_tamper_detection(
        payload in prop::collection::vec(any::<u8>(), 2..=128),
        flip_idx in any::<usize>(),
        dims in prop::option::of((1u32..4096, 1u32..4096)),
        created_at in any::<u64>(),
    ) {
        let (width, height) = match dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        prop_assert!(is_media_kind(MEDIA_KIND));
        prop_assert!(is_media_removal_kind(MEDIA_REMOVAL_KIND));
        prop_assert_eq!(MediaSort::Image.media_type_prefix(), "image/");
        prop_assert_eq!(MediaSort::Audio.media_type_prefix(), "audio/");
        prop_assert_eq!(MediaSort::Video.media_type_prefix(), "video/");

        let mref = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &payload,
            width,
            height,
            None,
            created_at,
        )
        .unwrap();
        mref.check().unwrap();
        mref.verify_content(&payload).unwrap();

        let mut flipped = payload.clone();
        let idx = flip_idx % flipped.len();
        flipped[idx] ^= 0x81;
        prop_assert_eq!(mref.verify_content(&flipped), Err(MediaError::Hash));

        let shorter = &payload[..payload.len() - 1];
        { let __pa = matches!(mref.verify_content(shorter), Err(MediaError::Size { .. })); prop_assert!(__pa); };
    }

    /// `NoteCheckpoints` must enforce scoped read/append permissions for owner,
    /// group-granted reader, and ungranted outsider, and return empty heads for
    /// unknown note IDs.
    #[test]
    fn prop_note_checkpoints_scoped_access_and_heads(
        note_seed in any::<[u8; 32]>(),
        missing_seed in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
        group_seed in any::<[u8; 32]>(),
        body in "[a-zA-Z0-9 #_-]{1,64}",
    ) {
        prop_assume!(note_seed != missing_seed);
        prop_assume!(owner != reader && owner != outsider && reader != outsider);

        let note_id = Hash::digest(&note_seed);
        let missing_id = Hash::digest(&missing_seed);
        let group_id = Hash::digest(&group_seed);

        let mut cp = NoteCheckpoints::new();
        let access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: NoteRole::Read,
        }]);
        let doc = DocumentRef::for_bytes("text/markdown", body.as_bytes()).unwrap();
        let rec = cp.create_with_access(note_id, owner, doc, access).unwrap();
        prop_assert_eq!(rec.id, note_id);
        prop_assert_eq!(cp.heads(note_id).unwrap(), vec![note_id]);
        prop_assert_eq!(cp.heads(missing_id).unwrap(), Vec::<Hash>::new());

        let groups = GroupRoles::new(move |g, m| {
            if g == group_id && m == reader {
                Some(NoteRole::Read)
            } else {
                None
            }
        });
        prop_assert!(cp.may_read(note_id, owner, &groups));
        prop_assert!(cp.may_append(note_id, owner, &groups));
        prop_assert!(cp.may_read(note_id, reader, &groups));
        prop_assert!(!cp.may_append(note_id, reader, &groups));
        prop_assert!(!cp.may_read(note_id, outsider, &groups));
    }
}
