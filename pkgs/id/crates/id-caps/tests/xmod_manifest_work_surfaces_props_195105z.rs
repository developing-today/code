//! Cross-module property-based tests for `session_synth::manifest` and `work_surfaces`.
//!
//! Covers:
//! - `StorageScopeKind` / `StorageAccessMode` wire-name bijections,
//!   `StorageScopePolicy::narrow` lattice laws, and `partition_digest` domain isolation.
//! - `WorldPreflightManifest::build`, `sign`, `verify_digest`, `verify_signature`,
//!   canonical CBOR / JSON round-trips, RFC 9110 `etag` / `matches_if_none_match`,
//!   tamper detection, and `render_parity_card`.
//! - `WorkSurfaces` board item creation, claim lease contention, release, expiry
//!   state restoration, and closing-state invariants.
//! - `WorkSurfaces` document conflict models (`AppendOnly` vs `LastWriterWins`),
//!   stale-decision diagnostics, review reset on edit, and `catch_up` diff vs snapshot
//!   retention boundaries.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::AgentId;
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
use id_caps::role_config::RoleRegistry;
use id_caps::session_synth::{
    PreflightManifestError, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    WorldPreflightManifest,
};
use id_caps::work_surfaces::{
    BoardDefinition, CatchUp, ConflictModel, DocumentDefinition, EVENT_CLAIM_EXPIRE, EditOp,
    ItemDraft, ReviewState, SurfaceActor, SurfaceError, SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

const WORLD: &str = "studio";
const OTHER_WORLD: &str = "other-studio";
const BOARD: &str = "work";
const DOC_APPEND: &str = "append-notes";
const DOC_LWW: &str = "lww-notes";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn scope_kind(idx: u8) -> StorageScopeKind {
    match idx % 3 {
        0 => StorageScopeKind::PerWorldUser,
        1 => StorageScopeKind::PerWorld,
        _ => StorageScopeKind::PerUser,
    }
}

fn access_mode(idx: u8) -> StorageAccessMode {
    if idx.is_multiple_of(2) {
        StorageAccessMode::Ro
    } else {
        StorageAccessMode::Rw
    }
}

fn first_catalog_cap() -> String {
    PROVIDER_REGISTRY
        .entries()
        .first()
        .map_or_else(|| "chat.say".to_owned(), |e| e.name.to_owned())
}

fn simple_requirements(cap: &str) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::Atom {
            cap: cap.to_owned(),
            params: BTreeMap::new(),
        },
        optional: Vec::new(),
    }
}

fn simple_ceiling(cap: &str) -> CapOfferSet {
    let mut caps = BTreeMap::new();
    caps.insert(cap.to_owned(), BTreeMap::new());
    CapOfferSet { caps }
}

fn agent_id(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn actor_for(byte: u8, role: &str) -> SurfaceActor {
    SurfaceActor::agent(agent_id(byte), role)
}

fn owner_actor() -> SurfaceActor {
    SurfaceActor::owner(OWNER)
}

fn draft_item(title: &str) -> ItemDraft {
    ItemDraft {
        title: title.to_owned(),
        ..ItemDraft::default()
    }
}

fn setup_surfaces(world: &str, retained: usize) -> Option<(RoleRegistry, WorkSurfaces)> {
    let mut registry = RoleRegistry::new(world);
    registry.install_starters(OWNER, T0);
    for (byte, role) in [
        (1_u8, "participant"),
        (2_u8, "participant"),
        (5_u8, "observer"),
    ] {
        if registry
            .grant(role, agent_id(byte), OWNER, T0)
            .decision
            .is_err()
        {
            return None;
        }
    }
    let mut surfaces = WorkSurfaces::with_retention(world, retained);
    surfaces
        .define_board(&owner_actor(), BoardDefinition::starter(BOARD), T0)
        .ok()?;
    surfaces
        .define_document(
            &owner_actor(),
            DocumentDefinition {
                name: DOC_APPEND.to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .ok()?;
    surfaces
        .define_document(
            &owner_actor(),
            DocumentDefinition {
                name: DOC_LWW.to_owned(),
                conflict_model: ConflictModel::LastWriterWins,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .ok()?;
    Some((registry, surfaces))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_storage_scope_policy_lattice_and_partition_digest(
        s1 in 0u8..3,
        m1 in 0u8..2,
        b1 in any::<Option<u64>>(),
        f1 in any::<Option<u64>>(),
        s2 in 0u8..3,
        m2 in 0u8..2,
        b2 in any::<Option<u64>>(),
        f2 in any::<Option<u64>>(),
        pk1 in any::<[u8; 32]>(),
        pk2 in any::<[u8; 32]>(),
    ) {
        let k1 = scope_kind(s1);
        let k2 = scope_kind(s2);
        let am1 = access_mode(m1);
        let am2 = access_mode(m2);

        // Wire-name round-trips and unknown rejection.
        prop_assert_eq!(StorageScopeKind::from_wire_name(k1.wire_name()), Some(k1));
        prop_assert_eq!(StorageAccessMode::from_wire_name(am1.wire_name()), Some(am1));
        prop_assert_eq!(StorageScopeKind::from_wire_name("invalid-scope"), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name("rwx"), None);

        let p1 = StorageScopePolicy::new(k1, am1, b1, f1);
        let p2 = StorageScopePolicy::new(k2, am2, b2, f2);

        // Lattice meet laws: idempotent, commutative, and narrowing.
        prop_assert_eq!(p1.narrow(&p1), p1.clone());
        let n12 = p1.narrow(&p2);
        let n21 = p2.narrow(&p1);
        prop_assert_eq!(&n12, &n21);
        prop_assert!(n12.scope <= p1.scope && n12.scope <= p2.scope);
        prop_assert!(n12.mode <= p1.mode && n12.mode <= p2.mode);

        // Partition digest determinism and scope-appropriate isolation.
        let d_a = p1.partition_digest(WORLD, &pk1);
        let d_a_again = p1.partition_digest(WORLD, &pk1);
        prop_assert_eq!(d_a, d_a_again);

        let d_other_world = p1.partition_digest(OTHER_WORLD, &pk1);
        let d_other_user = p1.partition_digest(WORLD, &pk2);
        match k1 {
            StorageScopeKind::PerWorldUser => {
                prop_assert_ne!(d_a, d_other_world);
                if pk1 != pk2 {
                    prop_assert_ne!(d_a, d_other_user);
                }
            }
            StorageScopeKind::PerWorld => {
                prop_assert_ne!(d_a, d_other_world);
                prop_assert_eq!(d_a, d_other_user);
            }
            StorageScopeKind::PerUser => {
                prop_assert_eq!(d_a, d_other_world);
                if pk1 != pk2 {
                    prop_assert_ne!(d_a, d_other_user);
                }
            }
        }
    }

    #[test]
    fn prop_world_preflight_manifest_build_sign_roundtrip_and_etag(
        world_id in "[a-z][a-z0-9-]{2,20}",
        release_hex in "[0-9a-f]{16,32}",
        key_byte in 1u8..250,
        scope_idx in 0u8..3,
        mode_idx in 0u8..2,
    ) {
        let cap = first_catalog_cap();
        let reqs = simple_requirements(&cap);
        let ceiling = simple_ceiling(&cap);
        let storage = StorageScopePolicy::new(
            scope_kind(scope_idx),
            access_mode(mode_idx),
            Some(4096),
            Some(16),
        );

        let mut manifest = match WorldPreflightManifest::build(
            world_id.clone(),
            release_hex,
            PurityLevel::UnscopedImpure,
            vec!["web-html".to_owned(), "cli".to_owned(), "cli".to_owned()],
            &reqs,
            &ceiling,
            None,
            Vec::new(),
            Some(storage),
            &PROVIDER_REGISTRY,
        ) {
            Ok(m) => m,
            Err(err) => {
                prop_assert!(false, "WorldPreflightManifest::build failed: {err}");
                return Ok(());
            }
        };

        // Platforms are canonically sorted and deduplicated.
        prop_assert_eq!(
            manifest.supported_platforms.clone(),
            vec!["cli".to_owned(), "web-html".to_owned()]
        );
        prop_assert_eq!(manifest.verify_digest(), Ok(()));
        prop_assert_eq!(
            manifest.verify_signature(),
            Err(PreflightManifestError::SignatureMissing)
        );

        // Sign and verify with torsion-free Ed25519.
        let signing_key = SigningKey::from_bytes(&[key_byte; 32]);
        prop_assert_eq!(manifest.sign(&signing_key), Ok(()));
        prop_assert_eq!(manifest.verify_signature(), Ok(()));
        prop_assert_eq!(manifest.validate(&PROVIDER_REGISTRY), Ok(()));

        // Canonical CBOR round-trip.
        let cbor_bytes = match manifest.to_canonical_cbor() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "to_canonical_cbor failed: {err}");
                return Ok(());
            }
        };
        let from_cbor = WorldPreflightManifest::from_canonical_cbor(&cbor_bytes, &PROVIDER_REGISTRY);
        prop_assert_eq!(from_cbor, Ok(manifest.clone()));

        // Canonical JSON round-trip.
        let json_str = match manifest.to_canonical_json() {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "to_canonical_json failed: {err}");
                return Ok(());
            }
        };
        let from_json = WorldPreflightManifest::from_canonical_json(&json_str, &PROVIDER_REGISTRY);
        prop_assert_eq!(from_json, Ok(manifest.clone()));

        // RFC 9110 ETag and If-None-Match checks.
        let etag = manifest.etag();
        prop_assert!(manifest.matches_if_none_match("*"));
        prop_assert!(manifest.matches_if_none_match(&etag));
        let weak_etag = format!("W/{etag}");
        prop_assert!(manifest.matches_if_none_match(&weak_etag));
        let list_header = format!("\"0000\", {etag}");
        prop_assert!(manifest.matches_if_none_match(&list_header));
        // Unquoted hex or lowercase w/ must not match.
        prop_assert!(!manifest.matches_if_none_match(manifest.manifest_digest_hex()));
        let bad_weak = format!("w/{etag}");
        prop_assert!(!manifest.matches_if_none_match(&bad_weak));

        // Tampering with world_id invalidates digest.
        let mut tampered = manifest.clone();
        tampered.world_id = format!("{world_id}-tampered");
        prop_assert!(matches!(
            tampered.verify_digest(),
            Err(PreflightManifestError::DigestMismatch { .. })
        ), "expected Err(PreflightManifestError::DigestMismatch)");

        // Parity card renders world_id and digest prefix.
        let card = manifest.render_parity_card("cli", &BTreeSet::new());
        prop_assert!(card.contains(&world_id));
        let prefix: String = manifest.manifest_digest_hex().chars().take(16).collect();
        prop_assert!(card.contains(&prefix));
    }

    #[test]
    fn prop_work_surfaces_board_claim_contention_expiry_and_close(
        title in "[a-zA-Z0-9_-]{1,24}",
        extra_time in 0u64..500,
    ) {
        let Some((registry, mut surfaces)) = setup_surfaces(WORLD, 64) else {
            prop_assert!(false, "setup_surfaces failed");
            return Ok(());
        };
        let p1 = actor_for(1, "participant");
        let p2 = actor_for(2, "participant");

        let item_id = match surfaces.create_item(&registry, &p1, BOARD, draft_item(&title), T0 + 1) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "create_item failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(item_id, 1);

        // Stale seen_version is rejected.
        let stale = surfaces.claim(&registry, &p1, BOARD, item_id, 99, T0 + 2);
        prop_assert!(matches!(stale, Err(SurfaceError::Stale { seen: 99, current: 1, .. })), "expected Err(SurfaceError::Stale)");

        // Valid claim by p1 succeeds and sets lease.
        let claim = match surfaces.claim(&registry, &p1, BOARD, item_id, 1, T0 + 2) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "claim failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(claim.holder, p1.clone());
        prop_assert_eq!(claim.epoch, 1);

        // Contention by p2 while lease is live fails with Contended.
        let contended = surfaces.claim(&registry, &p2, BOARD, item_id, 2, T0 + 3);
        prop_assert!(matches!(contended, Err(SurfaceError::Contended { .. })), "expected Err(SurfaceError::Contended)");

        // Non-holder release fails with NotHolder.
        let bad_release = surfaces.release(&registry, &p2, BOARD, item_id, T0 + 3);
        prop_assert_eq!(bad_release, Err(SurfaceError::NotHolder));

        // Expiring after lease restores item and emits EVENT_CLAIM_EXPIRE.
        let expire_at = claim.expires_at.saturating_add(extra_time);
        let expired = surfaces.expire_claims(expire_at);
        prop_assert_eq!(expired, vec![(BOARD.to_owned(), item_id)]);
        prop_assert!(surfaces
            .events()
            .iter()
            .any(|e| e.kind == EVENT_CLAIM_EXPIRE && e.item == Some(item_id)));

        // Owner closes the item (version is now 3 after expire); new claims fail with Closed.
        let closed_ver = surfaces.move_item(
            &registry,
            &owner_actor(),
            BOARD,
            item_id,
            "done",
            3,
            expire_at + 1,
        );
        prop_assert!(closed_ver.is_ok());
        if let Ok(v) = closed_ver {
            let after_close = surfaces.claim(&registry, &p1, BOARD, item_id, v, expire_at + 2);
            prop_assert_eq!(after_close, Err(SurfaceError::Closed));
        }
    }

    #[test]
    fn prop_work_surfaces_document_models_stale_and_review(
        text1 in "[a-zA-Z0-9 ]{1,30}",
        text2 in "[a-zA-Z0-9 ]{1,30}",
    ) {
        let Some((registry, mut surfaces)) = setup_surfaces(WORLD, 64) else {
            prop_assert!(false, "setup_surfaces failed");
            return Ok(());
        };
        let owner = owner_actor();

        // Empty edit is rejected with BadInput.
        prop_assert_eq!(
            surfaces.edit_document(
                &registry,
                &owner,
                DOC_APPEND,
                EditOp::Append { text: String::new() },
                0,
                T0 + 1,
            ),
            Err(SurfaceError::BadInput)
        );

        // AppendOnly rejects Replace with WrongModel.
        prop_assert_eq!(
            surfaces.edit_document(
                &registry,
                &owner,
                DOC_APPEND,
                EditOp::Replace { text: text1.clone() },
                0,
                T0 + 2,
            ),
            Err(SurfaceError::WrongModel)
        );

        // Append succeeds on AppendOnly and advances revision to 1.
        let rev1 = surfaces.edit_document(
            &registry,
            &owner,
            DOC_APPEND,
            EditOp::Append { text: text1.clone() },
            0,
            T0 + 3,
        );
        prop_assert_eq!(rev1, Ok(1));

        // Review succeeds at rev 1, fails with StaleDecision at rev 0.
        prop_assert!(matches!(
            surfaces.review_document(&registry, &owner, DOC_APPEND, ReviewState::Approved, 0, T0 + 4),
            Err(SurfaceError::StaleDecision(_))
        ), "expected Err(SurfaceError::StaleDecision)");
        prop_assert_eq!(
            surfaces.review_document(&registry, &owner, DOC_APPEND, ReviewState::Approved, 1, T0 + 4),
            Ok(())
        );

        // Another edit resets review state back to Draft.
        let rev2 = surfaces.edit_document(
            &registry,
            &owner,
            DOC_APPEND,
            EditOp::Append { text: text2.clone() },
            1,
            T0 + 5,
        );
        prop_assert_eq!(rev2, Ok(2));
        if let Ok(view) = surfaces.document(&registry, &owner, DOC_APPEND, T0 + 6) {
            prop_assert_eq!(view.review, ReviewState::Draft);
            prop_assert_eq!(view.content, format!("{text1}{text2}"));
        } else {
            prop_assert!(false, "document view failed");
        }

        // LastWriterWins accepts Replace and preserves prior text in history.
        prop_assert_eq!(
            surfaces.edit_document(
                &registry,
                &owner,
                DOC_LWW,
                EditOp::Append { text: text1.clone() },
                0,
                T0 + 7,
            ),
            Ok(1)
        );
        prop_assert_eq!(
            surfaces.edit_document(
                &registry,
                &owner,
                DOC_LWW,
                EditOp::Replace { text: text2.clone() },
                1,
                T0 + 8,
            ),
            Ok(2)
        );
        if let Ok(view) = surfaces.document(&registry, &owner, DOC_LWW, T0 + 9) {
            prop_assert_eq!(view.content, text2);
            prop_assert_eq!(view.history.len(), 2);
            prop_assert_eq!(view.history[1].replaced.clone(), Some(text1));
        } else {
            prop_assert!(false, "lww document view failed");
        }
    }

    #[test]
    fn prop_work_surfaces_catch_up_retention_and_world_isolation(
        retained in 1usize..5,
        creates in 1usize..10,
        pk in any::<[u8; 32]>(),
    ) {
        let Some((registry, mut surfaces)) = setup_surfaces(WORLD, retained) else {
            prop_assert!(false, "setup_surfaces failed");
            return Ok(());
        };
        let p1 = actor_for(1, "participant");
        let surface = SurfaceId::Board(BOARD.to_owned());

        for i in 0..creates {
            let at = T0 + 10 + u64::try_from(i).unwrap_or(0);
            let title = format!("task-{i}");
            prop_assert!(surfaces
                .create_item(&registry, &p1, BOARD, draft_item(&title), at)
                .is_ok());
        }

        // Catch-up from current revision always yields empty Diffs.
        let latest_rev = surfaces.revision();
        let fresh = surfaces.catch_up(&registry, &p1, &surface, latest_rev, T0 + 100);
        prop_assert!(matches!(
            fresh,
            Ok(CatchUp::Diffs { through, ref changes }) if through == latest_rev && changes.is_empty()
        ), "expected Ok(CatchUp::Diffs)");

        // When total changes exceed retained, catching up from rev 0 falls back to Snapshot.
        let from_zero = surfaces.catch_up(&registry, &p1, &surface, 0, T0 + 101);
        if latest_rev > u64::try_from(retained).unwrap_or(0) {
            prop_assert!(matches!(from_zero, Ok(CatchUp::Snapshot { .. })), "expected Ok(CatchUp::Snapshot)");
        } else {
            prop_assert!(matches!(from_zero, Ok(CatchUp::Diffs { .. })), "expected Ok(CatchUp::Diffs)");
        }

        // Cross-module world isolation: a RoleRegistry for OTHER_WORLD is rejected with UngrantedRole.
        let mut other_reg = RoleRegistry::new(OTHER_WORLD);
        other_reg.install_starters(OWNER, T0);
        let _ = other_reg.grant("participant", agent_id(1), OWNER, T0);
        let wrong_world = surfaces.catch_up(&other_reg, &p1, &surface, 0, T0 + 102);
        prop_assert_eq!(wrong_world, Err(SurfaceError::UngrantedRole));

        // StorageScopePolicy::PerWorldUser isolates WORLD vs OTHER_WORLD with distinct BLAKE3 digests.
        let policy = StorageScopePolicy::new(
            StorageScopeKind::PerWorldUser,
            StorageAccessMode::Rw,
            None,
            None,
        );
        prop_assert_ne!(
            policy.partition_digest(surfaces.world(), &pk),
            policy.partition_digest(other_reg.world(), &pk)
        );
    }
}
