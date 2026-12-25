//! Cross-module boundary and adversarial property-based tests for
//! `location_index`, `location_policy`, and `read_authority` (Refs #4405).
//!
//! Covers:
//! - `AccessClass`, `LocationState`, and `TombstoneKind` token round-trips,
//!   `MAX_LABEL_BYTES` boundary checks, and `LocationIndex::from_entries`
//!   unpaired `ScopeCursor` rejection
//! - `LocationTombstoneV1` Ed25519 signing, verification, canonical CBOR
//!   decode round-trip, deterministic `tombstone_id`, bit-flip tamper
//!   rejection, `KeyMismatch`, and `UnsupportedSuite`
//! - `LocationIndex::encode`/`decode` round-trip and `ScopeAuthorization`
//!   visibility matrix across all `AccessClass` / `LocationState` pairs plus
//!   `AckResult` -> `ExternalAck` coalescing
//! - `read_authority::resolve_read` four-level precedence (`Object` >
//!   `UserDefault` > `ServerConfig` > `Public`) and `ReadDefaults` builders
//! - `read_authority::role_for` owner-Admin override, group-grant capping,
//!   best-grant maximization, and unknown-note denial (invariant 6)

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::{R2Locator, TypedLocator};
use id_core::signed_envelope::SUITE_ED25519;
use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationIndexError, LocationState,
    LocationTombstoneV1, MAX_LABEL_BYTES, ScopeCursor, TOMBSTONE_DOMAIN, TombstoneBodyV1,
    TombstoneKind,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::note_checkpoints::{GroupRoles, NoteCheckpoints};
use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, may_read, resolve_for, resolve_read, role_for,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn author_key(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(29).wrapping_add(7);
    out
}

fn note_role_from_u8(v: u8) -> NoteRole {
    match v % 3 {
        0 => NoteRole::Read,
        1 => NoteRole::Write,
        _ => NoteRole::Admin,
    }
}

fn make_r2_locator(key_suffix: &str) -> Result<TypedLocator, String> {
    let key = format!("objects/{key_suffix}");
    R2Locator::new("acct-1", "bucket-1", &key)
        .map(TypedLocator::from)
        .map_err(|err| format!("{err:?}"))
}

proptest! {
    #[test]
    fn prop_location_index_token_roundtrip_label_boundaries_and_cursor_pairing(
        bad_token in "[a-z_]{1,16}",
        gen_val in 1u64..10_000,
        seq_val in 1u64..10_000,
    ) {
        // Token bijections for AccessClass, LocationState, TombstoneKind.
        for cls in [AccessClass::Public, AccessClass::Scope, AccessClass::StoredUnverified] {
            prop_assert_eq!(AccessClass::from_token(cls.token()).ok(), Some(cls));
        }
        for state in [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ] {
            prop_assert_eq!(LocationState::from_token(state.token()).ok(), Some(state));
        }
        for kind in [TombstoneKind::Stale, TombstoneKind::Delete] {
            prop_assert_eq!(TombstoneKind::from_token(kind.token()).ok(), Some(kind));
        }

        if bad_token != "public" && bad_token != "scope" && bad_token != "stored_unverified" {
            prop_assert!(AccessClass::from_token(&bad_token).is_err());
        }
        if bad_token != "fresh"
            && bad_token != "stale"
            && bad_token != "deleted"
            && bad_token != "unverified"
        {
            prop_assert!(LocationState::from_token(&bad_token).is_err());
        }
        if bad_token != "stale" && bad_token != "deleted" {
            prop_assert!(TombstoneKind::from_token(&bad_token).is_err());
        }

        // Exact MAX_LABEL_BYTES boundaries for LocationIndex and ScopeAuthorization.
        let max_label = "a".repeat(MAX_LABEL_BYTES);
        let over_label = "a".repeat(MAX_LABEL_BYTES + 1);

        prop_assert!(LocationIndex::new(&max_label, &max_label).is_ok());
        prop_assert!(LocationIndex::new("", &max_label).is_err());
        prop_assert!(LocationIndex::new(&over_label, &max_label).is_err());
        prop_assert!(LocationIndex::new(&max_label, "").is_err());
        prop_assert!(LocationIndex::new(&max_label, &over_label).is_err());

        prop_assert!(ScopeAuthorization::for_scope(&max_label, &max_label).is_ok());
        prop_assert!(ScopeAuthorization::for_scope("", &max_label).is_err());
        prop_assert!(ScopeAuthorization::for_scope(&over_label, &max_label).is_err());
        prop_assert!(ScopeAuthorization::for_scope(&max_label, "").is_err());
        prop_assert!(ScopeAuthorization::for_scope(&max_label, &over_label).is_err());

        // Unpaired ScopeCursor fields must be rejected by from_entries.
        let bad_head_cursor = ScopeCursor {
            head_generation: Some(gen_val),
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        { let __pa = matches!(
            LocationIndex::from_entries("ns-1", "tenant-1", bad_head_cursor, None, Vec::new()),
            Err(LocationIndexError::Field {
                field: "head_snapshot_id",
                ..
            })
        ); prop_assert!(__pa); };

        let bad_tomb_cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: Some(gen_val),
            last_tombstone_sequence: None,
        };
        { let __pa = matches!(
            LocationIndex::from_entries("ns-1", "tenant-1", bad_tomb_cursor, None, Vec::new()),
            Err(LocationIndexError::Field {
                field: "last_tombstone_sequence",
                ..
            })
        ); prop_assert!(__pa); };

        // Paired tombstone cursor succeeds.
        let good_cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: Some(gen_val),
            last_tombstone_sequence: Some(seq_val),
        };
        let built = LocationIndex::from_entries("ns-1", "tenant-1", good_cursor.clone(), None, Vec::new());
        prop_assert!(built.is_ok());
        if let Ok(idx) = built {
            prop_assert_eq!(idx.cursor(), good_cursor);
            prop_assert!(idx.is_empty());
        }
    }

    #[test]
    fn prop_location_tombstone_v1_sign_verify_decode_and_tamper_rejection(
        key_seed in 1u8..250,
        content_seed in prop::collection::vec(any::<u8>(), 1..32),
        basis_gen in 0u64..10_000,
        seq in 0u64..10_000,
        observed_at in 0u64..1_000_000,
        is_deleted in any::<bool>(),
        flip_byte in 0usize..64,
    ) {
        let signing_key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);
        let cid = match ContentId::of_bytes(HashProfile::RawBlake3_256, &content_seed) {
            Ok(c) => c,
            Err(e) => {
                prop_assert!(false, "content id error: {e:?}");
                return Ok(());
            }
        };
        let locator = match make_r2_locator("tomb-item") {
            Ok(l) => l,
            Err(e) => {
                prop_assert!(false, "locator error: {e}");
                return Ok(());
            }
        };

        let body = TombstoneBodyV1 {
            basis_generation: basis_gen,
            content_id: cid,
            domain_context: String::from(TOMBSTONE_DOMAIN),
            kind: if is_deleted {
                TombstoneKind::Delete
            } else {
                TombstoneKind::Stale
            },
            locator,
            namespace_id: String::from("ns-tomb"),
            observed_at,
            sequence: seq,
            signer_id: String::from("signer-1"),
            key: signing_key.verifying_key().to_bytes(),
            suite: String::from(SUITE_ED25519),
            tenant_scope: String::from("tenant-tomb"),
        };

        // Wrong signing key fails with KeyMismatch.
        { let __pa = matches!(
            LocationTombstoneV1::sign(body.clone(), &wrong_key),
            Err(LocationIndexError::KeyMismatch)
        ); prop_assert!(__pa); };

        // Unsupported suite fails with UnsupportedSuite.
        let mut bad_suite_body = body.clone();
        bad_suite_body.suite = String::from("rsa-pkcs1");
        { let __pa = matches!(
            LocationTombstoneV1::sign(bad_suite_body, &signing_key),
            Err(LocationIndexError::UnsupportedSuite(_))
        ); prop_assert!(__pa); };

        // Valid sign -> verify -> canonical_bytes -> decode round-trip.
        let signed = match LocationTombstoneV1::sign(body, &signing_key) {
            Ok(t) => t,
            Err(e) => {
                prop_assert!(false, "sign failed: {e:?}");
                return Ok(());
            }
        };
        prop_assert!(signed.verify().is_ok());

        let id1 = signed.tombstone_id();
        let id2 = signed.tombstone_id();
        prop_assert!(id1.is_ok());
        prop_assert_eq!(id1.ok(), id2.ok());

        let raw = match signed.canonical_bytes() {
            Ok(b) => b,
            Err(e) => {
                prop_assert!(false, "canonical_bytes failed: {e:?}");
                return Ok(());
            }
        };
        let decoded = LocationTombstoneV1::decode(&raw);
        prop_assert_eq!(decoded.ok(), Some(signed.clone()));

        // Flipping any signature byte causes verify() to fail.
        let mut tampered = signed;
        tampered.signature[flip_byte] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn prop_location_policy_visibility_matrix_and_external_ack_coalescing(
        seed in prop::collection::vec(any::<u8>(), 1..24),
        same_scope in any::<bool>(),
        is_anon in any::<bool>(),
        public_vis in any::<bool>(),
        unverified_vis in any::<bool>(),
    ) {
        let cid = match ContentId::of_bytes(HashProfile::RawBlake3_256, &seed) {
            Ok(c) => c,
            Err(e) => {
                prop_assert!(false, "cid error: {e:?}");
                return Ok(());
            }
        };

        let cases: [(&str, LocationState, Option<AccessClass>); 5] = [
            ("pub-fresh", LocationState::Fresh, Some(AccessClass::Public)),
            ("scope-fresh", LocationState::Fresh, Some(AccessClass::Scope)),
            ("unver", LocationState::Unverified, Some(AccessClass::StoredUnverified)),
            ("stale", LocationState::Stale, Some(AccessClass::Public)),
            ("tomb-del", LocationState::Deleted, None),
        ];

        let mut entries = Vec::with_capacity(cases.len());
        let mut locators = Vec::with_capacity(cases.len());
        for (idx, &(suffix, state, access_class)) in cases.iter().enumerate() {
            let loc = match make_r2_locator(suffix) {
                Ok(l) => l,
                Err(e) => {
                    prop_assert!(false, "locator error: {e}");
                    return Ok(());
                }
            };
            locators.push((loc.clone(), state, access_class));
            entries.push(LocationEntry {
                content_id: cid,
                locator: loc,
                state,
                occurrence_ref: None,
                source_version_ref: None,
                observed_at: 1_000 + (idx as u64),
                access_class,
                signer: String::from("signer-a"),
                asserted_by: None,
                asserted_generation: None,
                tombstoned_by: None,
            });
        }

        let empty_cursor = ScopeCursor {
            head_generation: None,
            head_snapshot_id: None,
            last_tombstone_basis: None,
            last_tombstone_sequence: None,
        };
        let index = match LocationIndex::from_entries("ns-a", "tenant-a", empty_cursor, None, entries) {
            Ok(i) => i,
            Err(e) => {
                prop_assert!(false, "from_entries error: {e:?}");
                return Ok(());
            }
        };

        // CBOR encode/decode round-trip preserves length and cursor.
        let encoded = match index.encode() {
            Ok(b) => b,
            Err(e) => {
                prop_assert!(false, "encode error: {e:?}");
                return Ok(());
            }
        };
        let decoded = match LocationIndex::decode(&encoded) {
            Ok(i) => i,
            Err(e) => {
                prop_assert!(false, "decode error: {e:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded.len(), index.len());
        prop_assert_eq!(decoded.cursor(), index.cursor());

        let auth = if is_anon {
            ScopeAuthorization::anonymous()
                .with_public_visible(public_vis)
                .with_unverified_visible(unverified_vis)
        } else if same_scope {
            match ScopeAuthorization::for_scope("ns-a", "tenant-a") {
                Ok(a) => a
                    .with_public_visible(public_vis)
                    .with_unverified_visible(unverified_vis),
                Err(e) => {
                    prop_assert!(false, "auth error: {e:?}");
                    return Ok(());
                }
            }
        } else {
            match ScopeAuthorization::for_scope("ns-other", "tenant-other") {
                Ok(a) => a
                    .with_public_visible(public_vis)
                    .with_unverified_visible(unverified_vis),
                Err(e) => {
                    prop_assert!(false, "auth error: {e:?}");
                    return Ok(());
                }
            }
        };

        let view = auth.view(&decoded);
        let proj = view.projection();
        prop_assert_eq!(view.visible_len(), proj.len());
        prop_assert_eq!(view.is_visibly_empty(), proj.is_empty());
        prop_assert_eq!(view.candidate_count(&cid), proj.len());

        let covers = !is_anon && same_scope;
        for (loc, state, access_class) in &locators {
            let expected_visible = match access_class {
                Some(AccessClass::Public) => public_vis || covers,
                Some(AccessClass::Scope) | None => covers,
                Some(AccessClass::StoredUnverified) => covers && unverified_vis,
            };
            prop_assert_eq!(view.entry(&cid, loc).is_some(), expected_visible);

            let ack = view.acknowledge(&cid, loc);
            let ext = view.acknowledge_external(&cid, loc);
            let expected_ack = if !expected_visible {
                AckResult::NotPresent
            } else {
                match state {
                    LocationState::Fresh => AckResult::VerifiedPresent,
                    LocationState::Unverified => AckResult::Indeterminate,
                    LocationState::Stale | LocationState::Deleted => AckResult::NotPresent,
                }
            };
            prop_assert_eq!(ack, expected_ack);

            let expected_ext = match expected_ack {
                AckResult::VerifiedPresent => ExternalAck::VerifiedPresent,
                AckResult::NotPresent | AckResult::Indeterminate => ExternalAck::NotVerifiedPresent,
            };
            prop_assert_eq!(ext, expected_ext);
        }
    }

    #[test]
    fn prop_read_authority_four_level_precedence_and_defaults_constructors(
        has_obj in any::<bool>(),
        has_user in any::<bool>(),
        has_server in any::<bool>(),
        obj_public in any::<bool>(),
        user_public in any::<bool>(),
        server_public in any::<bool>(),
    ) {
        let obj_access = if obj_public {
            NoteAccess::Public
        } else {
            NoteAccess::Scoped(Vec::new())
        };
        let user_access = if user_public {
            NoteAccess::Public
        } else {
            NoteAccess::Scoped(Vec::new())
        };
        let server_access = if server_public {
            NoteAccess::Public
        } else {
            NoteAccess::Scoped(Vec::new())
        };

        let defaults = match (has_user, has_server) {
            (false, false) => ReadDefaults::none(),
            (true, false) => ReadDefaults::user(user_access.clone()),
            (false, true) => ReadDefaults::server(server_access.clone()),
            (true, true) => ReadDefaults::both(user_access.clone(), server_access.clone()),
        };

        let resolved = resolve_read(if has_obj { Some(&obj_access) } else { None }, &defaults);
        if has_obj {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(resolved.access, obj_access);
        } else if has_user {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(resolved.access, user_access);
        } else if has_server {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(resolved.access, server_access);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access, NoteAccess::Public);
        }
    }

    #[test]
    fn prop_read_authority_role_for_owner_override_group_cap_and_unknown_note_denial(
        owner_seed in 0u8..50,
        reader_seed in 51u8..100,
        group_member_role_u8 in 0u8..3,
        group_grant_cap_u8 in 0u8..3,
        user_grant_role_opt in prop::option::of(0u8..3),
        unknown_note_seed in any::<u64>(),
    ) {
        let owner = author_key(owner_seed);
        let reader = author_key(reader_seed);
        let group_id = Hash::digest(b"group-read-auth");

        // Owner is always Admin even on empty Scoped access.
        let empty_scoped = NoteAccess::Scoped(Vec::new());
        prop_assert_eq!(
            role_for(owner, &empty_scoped, owner, &GroupRoles::none()),
            Some(NoteRole::Admin)
        );
        prop_assert_eq!(
            role_for(owner, &empty_scoped, reader, &GroupRoles::none()),
            None
        );

        // Public note grants Write to any non-owner reader and Admin to owner.
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Public, owner, &GroupRoles::none()),
            Some(NoteRole::Admin)
        );
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Public, reader, &GroupRoles::none()),
            Some(NoteRole::Write)
        );

        // Group grant is capped at min(resolved_member_role, grant.role),
        // and combined with an optional direct user grant via max().
        let member_role = note_role_from_u8(group_member_role_u8);
        let group_cap = note_role_from_u8(group_grant_cap_u8);
        let groups = GroupRoles::new(move |g, m| {
            if g == group_id && m == reader {
                Some(member_role)
            } else {
                None
            }
        });

        let mut grants = vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: group_cap,
        }];
        let mut expected = member_role.min(group_cap);
        if let Some(u_role_u8) = user_grant_role_opt {
            let u_role = note_role_from_u8(u_role_u8);
            grants.push(NoteGrant {
                principal: NotePrincipal::User(reader),
                role: u_role,
            });
            expected = expected.max(u_role);
        }

        let scoped = NoteAccess::Scoped(grants);
        prop_assert_eq!(role_for(owner, &scoped, reader, &groups), Some(expected));

        // Unknown notes are always denied (design invariant 6).
        let empty_notes = NoteCheckpoints::new();
        let unknown_note = Hash::digest(&unknown_note_seed.to_le_bytes());
        prop_assert_eq!(resolve_for(&empty_notes, unknown_note, &ReadDefaults::none()), None);
        prop_assert!(!may_read(
            &empty_notes,
            unknown_note,
            owner,
            &groups,
            &ReadDefaults::none()
        ));

        let owner_defaults: BTreeMap<[u8; 32], NoteAccess> = BTreeMap::new();
        let note_reader = NoteReader::new(&empty_notes, owner, &groups, &owner_defaults, None);
        prop_assert_eq!(note_reader.defaults_for(unknown_note), None);
        prop_assert_eq!(note_reader.resolve(unknown_note), None);
        prop_assert!(!note_reader.may_read(&unknown_note));
    }
}
