//! Cross-module property-based tests coupling `declaration` and `work_surfaces`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:06:28Z
//! - Timestamp (America/Chicago): 2026-12-25T17:06:28-06:00
//! - Seed: `Gemini|2026-12-25T23:06:28Z|2026-12-25T17:06:28-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, DeclarationRegistry, ProviderIdentity,
    host_attested_identity,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, EVENT_BOARD_DEFINE, EVENT_ITEM_CREATE, ItemDraft, MAX_TITLE_BYTES, Priority,
    SurfaceActor, SurfaceError, WorkSurfaces,
};
use proptest::prelude::*;

fn arb_priority() -> impl Strategy<Value = Priority> {
    prop_oneof![
        Just(Priority::Low),
        Just(Priority::Normal),
        Just(Priority::High),
        Just(Priority::Urgent),
    ]
}

proptest! {
    /// `ContractVersion::compatible_with` is an equivalence relation partitioned
    /// strictly by `major` version, and `ProviderIdentity::to_hex` /
    /// `host_attested_identity` are deterministic 64-character lowercase hex.
    #[test]
    fn declaration_contract_version_and_identity_invariants(
        maj_a in 0u32..=10,
        min_a in 0u32..=50,
        maj_b in 0u32..=10,
        min_b in 0u32..=50,
        raw_key in any::<[u8; 32]>(),
        name_a in "[a-z][a-z0-9._-]{1,16}",
        name_b in "[a-z][a-z0-9._-]{1,16}",
    ) {
        prop_assert_eq!(CURRENT_FORMAT_VERSION, 1);

        let va = ContractVersion {
            major: maj_a,
            minor: min_a,
        };
        let vb = ContractVersion {
            major: maj_b,
            minor: min_b,
        };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);

        let id = ProviderIdentity(raw_key);
        let hex = id.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));

        let h1 = host_attested_identity(&name_a);
        let h2 = host_attested_identity(&name_a);
        prop_assert_eq!(h1, h2);
        if name_a != name_b {
            prop_assert_ne!(h1, host_attested_identity(&name_b));
        }

        let empty_reg = DeclarationRegistry::new();
        prop_assert!(empty_reg.declaration_view().is_empty());
        prop_assert!(empty_reg.default_ceiling_names().is_empty());
    }

    /// `WorkSurfaces` enforces owner-only board definition, monotonically
    /// increments revisions and item IDs on creation, rejects empty or
    /// oversized titles and unknown blockers, and audits every attempt.
    #[test]
    fn work_surfaces_board_and_item_creation_invariants(
        board_name in "[a-z][a-z0-9-]{1,12}",
        // First char alphanumeric: `create_item` validates the title
        // (trimmed non-empty, work_surfaces.rs `check_text`) before the
        // unknown-blocker check, so a whitespace-only generated title
        // would mask the UnknownItem case and can never be created.
        title in "[a-zA-Z0-9][a-zA-Z0-9 _-]{0,39}",
        priority in arb_priority(),
        agent_key in any::<[u8; 32]>(),
        now in 1_000u64..=10_000_000u64,
    ) {
        let mut surfaces = WorkSurfaces::new("world-beta");
        let roles = RoleRegistry::new("world-beta");
        let owner = SurfaceActor::owner("alice");
        let non_owner = SurfaceActor::agent(AgentId(agent_key), "visitor");

        prop_assert_eq!(surfaces.world(), "world-beta");
        prop_assert_eq!(surfaces.revision(), 0);

        // Non-owner cannot define a board.
        let denied = surfaces.define_board(&non_owner, BoardDefinition::starter(&board_name), now);
        prop_assert!(denied.is_err());
        if let Err(err) = denied {
            prop_assert!(!err.code().is_empty());
        }
        prop_assert_eq!(surfaces.revision(), 0);

        // Owner defines starter board at version 1.
        let ver = surfaces.define_board(&owner, BoardDefinition::starter(&board_name), now + 1);
        prop_assert_eq!(ver, Ok(1));
        prop_assert_eq!(surfaces.revision(), 1);

        // Empty title is rejected.
        let empty_draft = ItemDraft {
            title: String::new(),
            description: String::new(),
            priority,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let empty_res = surfaces.create_item(&roles, &owner, &board_name, empty_draft, now + 2);
        prop_assert!(empty_res.is_err());

        // Oversized title (> MAX_TITLE_BYTES) is rejected.
        let big_draft = ItemDraft {
            title: "x".repeat(MAX_TITLE_BYTES + 1),
            description: String::new(),
            priority,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let big_res = surfaces.create_item(&roles, &owner, &board_name, big_draft, now + 3);
        prop_assert!(big_res.is_err());

        // Unknown blocking item id is rejected with UnknownItem.
        let mut unknown_blockers = BTreeSet::new();
        unknown_blockers.insert(999_999);
        let blocked_draft = ItemDraft {
            title: title.clone(),
            description: String::new(),
            priority,
            blocked_by: unknown_blockers,
            artifacts: Vec::new(),
        };
        let blk_res = surfaces.create_item(&roles, &owner, &board_name, blocked_draft, now + 4);
        prop_assert_eq!(blk_res, Err(SurfaceError::UnknownItem));

        // Valid item creation succeeds with item id 1 and advances revision.
        let ok_draft = ItemDraft {
            title,
            description: "desc".to_owned(),
            priority,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let created = surfaces.create_item(&roles, &owner, &board_name, ok_draft, now + 5);
        prop_assert_eq!(created, Ok(1));
        prop_assert_eq!(surfaces.revision(), 2);

        // Audit log captures both board definition and item creation events.
        prop_assert!(surfaces.events().iter().any(|e| e.kind == EVENT_BOARD_DEFINE));
        prop_assert!(surfaces.events().iter().any(|e| e.kind == EVENT_ITEM_CREATE));
        prop_assert!(surfaces.expire_claims(now + 10).is_empty());
    }
}
