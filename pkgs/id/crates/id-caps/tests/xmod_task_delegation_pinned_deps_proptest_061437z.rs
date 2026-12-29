//! Cross-module property-based tests for `task_delegation` and `pinned_deps`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T06:14:37Z (UTC) / 2026-12-26T00:14:37-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T06:14:37Z|2026-12-26T00:14:37-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{Assignee, DelegationError, TaskDelegation, delegation_board};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, SurfaceError, WorkSurfaces};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn content_id(bytes: &[u8]) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes).unwrap()
}

fn make_agent_ledger(byte: u8, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        WORLD,
        "participant",
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        T0,
    )
}

proptest! {
    #[test]
    fn pinned_deps_verify_and_reject_tampering_or_missing_bytes(
        dep_name in "[a-z][a-z0-9_-]{0,24}",
        dep_bytes in prop::collection::vec(any::<u8>(), 1..=128),
        prog_bytes in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let pin = content_id(&dep_bytes);
        let program = content_id(&prog_bytes);
        let toml_manifest = format!("[dependencies.pinned]\n\"{dep_name}\" = \"{pin}\"\n");
        let deps = PinnedDeps::from_toml(&toml_manifest).unwrap();
        prop_assert_eq!(deps.pins().get(&dep_name), Some(&pin));

        let dispatch = ProfileDispatch::default();
        let closure = deps
            .verify(&program, &dispatch, |want| {
                if *want == pin {
                    Some(dep_bytes.clone())
                } else {
                    None
                }
            })
            .unwrap();
        let reader = closure.dep_read();
        prop_assert_eq!(reader.by_name(&dep_name), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_digest(&pin), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_name("nonexistent"), None);

        // Missing bytes fails closed with Missing.
        let missing = deps.verify(&program, &dispatch, |_| None);
        prop_assert_eq!(
            missing.unwrap_err(),
            PinnedDepError::Missing { name: dep_name.clone() }
        );

        // Tampered bytes fails closed with Mismatch.
        let mut tampered = dep_bytes.clone();
        tampered[0] ^= 0xFF;
        let mismatch = deps.verify(&program, &dispatch, |_| Some(tampered.clone()));
        prop_assert_eq!(
            mismatch.unwrap_err(),
            PinnedDepError::Mismatch { name: dep_name }
        );
    }

    #[test]
    fn pinned_deps_name_bounds_and_url_import_verification(
        extra in 1usize..=32,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let pin = content_id(&payload);
        prop_assert_eq!(
            PinnedDeps::new([("".to_owned(), pin)]).unwrap_err(),
            PinnedDepError::BadName
        );
        prop_assert_eq!(
            PinnedDeps::new([("a".repeat(MAX_DEP_NAME_BYTES + extra), pin)]).unwrap_err(),
            PinnedDepError::BadName
        );
        prop_assert_eq!(
            PinnedDeps::new([("bad\nname".to_owned(), pin)]).unwrap_err(),
            PinnedDepError::BadName
        );

        let url = "https://example.com/lib.roc";
        let mut import = UrlImport::new(url, &pin.to_string()).unwrap();
        prop_assert_eq!(import.url(), url);
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        let dispatch = ProfileDispatch::default();
        let mut bad = payload.clone();
        bad[0] ^= 0x01;
        prop_assert_eq!(
            import.verify(&dispatch, &bad).unwrap_err(),
            PinnedDepError::Mismatch { name: url.to_owned() }
        );
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        prop_assert!(import.verify(&dispatch, &payload).is_ok());
        prop_assert_eq!(import.status(), RequirementStatus::Verified);
    }

    #[test]
    fn task_delegation_create_and_claim_respect_assignee_boundaries(
        title in "[a-zA-Z0-9 _-]{1,32}",
        body in "[a-zA-Z0-9 _-]{1,48}",
    ) {
        let mut registry = RoleRegistry::new(WORLD);
        registry.install_starters("owner", T0);
        assert!(registry.grant("participant", AgentId([1u8; 32]), "owner", T0).decision.is_ok());
        assert!(registry.grant("participant", AgentId([2u8; 32]), "owner", T0).decision.is_ok());

        let owner = SurfaceActor::owner("owner");
        let agent1 = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let agent2 = SurfaceActor::agent(AgentId([2u8; 32]), "participant");

        let mut surfaces = WorkSurfaces::new(WORLD);
        surfaces.define_board(&owner, delegation_board("work"), T0).unwrap();
        let mut delegation = TaskDelegation::new(WORLD);

        // create_item rejects trim-empty titles with SurfaceError::BadInput.
        let title_blank = title.trim().is_empty();
        let draft = ItemDraft {
            title,
            description: body,
            ..ItemDraft::default()
        };
        let created = delegation.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "work",
            draft,
            Assignee::Agent {
                agent: AgentId([1u8; 32]).to_hex(),
                role: "participant".to_owned(),
            },
            T0 + 1,
        );
        if title_blank {
            prop_assert_eq!(
                created,
                Err(DelegationError::Surface(SurfaceError::BadInput))
            );
            return Ok(());
        }
        let item_id = created.unwrap();

        prop_assert!(delegation.assignment("work", item_id).is_some());
        prop_assert!(!delegation.events().is_empty());

        // Agent acts now require the acting agent's own quota ledger
        // (DelegationError::LedgerMismatch without one).
        let mut agent1_ledger = make_agent_ledger(1, 8);
        let mut agent2_ledger = make_agent_ledger(2, 8);

        // Agent 2 is not the assignee and cannot claim Agent 1's task.
        let wrong_claim = delegation.claim(
            &mut surfaces,
            &registry,
            &agent2,
            Some(&mut agent2_ledger),
            "work",
            item_id,
            1,
            T0 + 2,
        );
        prop_assert_eq!(wrong_claim.unwrap_err(), DelegationError::NotAssignee);

        // Agent 1 is the assignee and can claim the task.
        let ok_claim = delegation.claim(
            &mut surfaces,
            &registry,
            &agent1,
            Some(&mut agent1_ledger),
            "work",
            item_id,
            1,
            T0 + 3,
        );
        prop_assert!(ok_claim.is_ok());
    }
}
