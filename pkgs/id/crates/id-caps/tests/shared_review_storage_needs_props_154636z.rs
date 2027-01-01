//! Property-based tests for `id_caps::shared_review` and `id_caps::storage_needs` (Run 154636z).
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp, SpendCharger,
    SurfaceSpend, requesting_agents,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, NeedSpec, Retention,
    StorageNeedsError, storage_needs_from_app_toml,
};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, ItemDraft, SurfaceActor, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;
const BOARD: &str = "work";
const DOC: &str = "notes";

fn setup_world() -> Result<(RoleRegistry, WorkSurfaces), TestCaseError> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for (byte, role) in [
        (1_u8, "participant"),
        (3_u8, "archivist-editor"),
        (5_u8, "observer"),
    ] {
        if registry
            .grant(role, AgentId([byte; 32]), "owner", T0)
            .decision
            .is_err()
        {
            return Err(TestCaseError::fail("failed to grant starter role"));
        }
    }
    let owner = SurfaceActor::owner("owner");
    let mut surfaces = WorkSurfaces::new(WORLD);
    if surfaces
        .define_board(&owner, BoardDefinition::starter(BOARD), T0)
        .is_err()
    {
        return Err(TestCaseError::fail("failed to define starter board"));
    }
    if surfaces
        .define_document(
            &owner,
            DocumentDefinition {
                name: DOC.to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .is_err()
    {
        return Err(TestCaseError::fail("failed to define starter document"));
    }
    Ok((registry, surfaces))
}

proptest! {
    #[test]
    fn shared_edit_queue_expiry_and_one_shot_invariants(
        ttl in 1_u64..=86_400,
        delta in 0_u64..=100_000,
    ) {
        let (registry, mut surfaces) = setup_world()?;
        let editor = SurfaceActor::agent(AgentId([3_u8; 32]), "archivist-editor");
        let observer = SurfaceActor::agent(AgentId([5_u8; 32]), "observer");
        let owner = SurfaceActor::owner("owner");
        let draft = ItemDraft {
            title: "blocked-item".to_owned(),
            ..ItemDraft::default()
        };

        // Archivist-editor cannot create items on starter board -> not_permitted refusal.
        let res = surfaces.create_item(&registry, &editor, BOARD, draft.clone(), T0 + 1);
        prop_assert!(res.is_err());

        let mut queue = SharedEditQueue::new(ttl);
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft,
        };

        // Owner actor is rejected as NotAnAgent; observer has queueing off.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &owner, op.clone(), T0 + 1),
            Err(OfferRefusal::NotAnAgent)
        );
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &observer, op.clone(), T0 + 1),
            Err(OfferRefusal::QueueingOff)
        );

        let req_id = match queue.offer(&surfaces, &registry, "owner", &editor, op.clone(), T0 + 1) {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("offer failed: {err:?}"))),
        };
        // Duplicate offer on same audit index fails with AlreadyHeld.
        prop_assert_eq!(
            queue.offer(&surfaces, &registry, "owner", &editor, op, T0 + 1),
            Err(OfferRefusal::AlreadyHeld { request_id: req_id })
        );

        // Non-owner cannot deny before expiry.
        if delta < ttl {
            prop_assert_eq!(
                queue.deny(req_id, "not-owner", T0 + 1 + delta),
                Err(DecideError::NotOwner { owner: "owner".to_owned() })
            );
            prop_assert_eq!(queue.pending().len(), 1);
        }

        let expired = queue.expire((T0 + 1).saturating_add(delta));
        if delta >= ttl {
            prop_assert_eq!(expired, vec![req_id]);
            prop_assert!(queue.pending().is_empty());
            prop_assert_eq!(
                queue.deny(req_id, "owner", (T0 + 1).saturating_add(delta)),
                Err(DecideError::NotPending)
            );
            let agents = requesting_agents(queue.resolutions());
            prop_assert!(agents.contains(&AgentId([3_u8; 32]).to_hex()));
        } else {
            prop_assert!(expired.is_empty());
            prop_assert_eq!(queue.deny(req_id, "owner", T0 + 1 + delta), Ok(()));
            prop_assert_eq!(queue.deny(req_id, "owner", T0 + 1 + delta), Err(DecideError::NotPending));
        }
    }

    #[test]
    fn spend_charger_is_idempotent_and_ignores_refused_acts(
        creates in 1_usize..=5,
    ) {
        let (registry, mut surfaces) = setup_world()?;
        let participant = SurfaceActor::agent(AgentId([1_u8; 32]), "participant");
        let editor = SurfaceActor::agent(AgentId([3_u8; 32]), "archivist-editor");

        for i in 0..creates {
            let draft = ItemDraft {
                title: format!("task-{i}"),
                ..ItemDraft::default()
            };
            let _ = surfaces.create_item(&registry, &participant, BOARD, draft, T0 + 10 + i as u64);
        }
        // Add one refused act that must not be charged.
        let _ = surfaces.create_item(
            &registry,
            &editor,
            BOARD,
            ItemDraft {
                title: "denied".to_owned(),
                ..ItemDraft::default()
            },
            T0 + 99,
        );

        let spend = SurfaceSpend::from_audit(surfaces.events(), &[], SURFACE_ACT_CHARGE);
        let p_hex = AgentId([1_u8; 32]).to_hex();
        let e_hex = AgentId([3_u8; 32]).to_hex();
        prop_assert_eq!(spend.agent(&p_hex).tool_calls, creates as u64);
        prop_assert_eq!(spend.agent(&e_hex).tool_calls, 0);
        prop_assert_eq!(spend.role("participant").tool_calls, creates as u64);

        let mut ledgers = BTreeMap::new();
        ledgers.insert(
            p_hex,
            AgentQuotaLedger::open(
                [1_u8; 32],
                WORLD,
                "participant",
                QuotaClass {
                    budget: Quota {
                        frames: 0,
                        tool_calls: (creates as u64) + 10,
                        program_invocations: 0,
                    },
                    replenishment: None,
                },
                T0,
            ),
        );
        let mut charger = SpendCharger::new();
        let unpaid1 = charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, T0 + 100);
        prop_assert!(unpaid1.is_empty());
        prop_assert_eq!(charger.cursor(), surfaces.events().len());
        let unpaid2 = charger.charge(&surfaces, &[], &mut ledgers, SURFACE_ACT_CHARGE, T0 + 101);
        prop_assert!(unpaid2.is_empty());
    }

    #[test]
    fn storage_needs_valid_specs_and_ephemeral_flag(
        days in 1_u64..=3650,
        max_total in 1024_u64..=10_000_000,
        ratio in 1_u64..=100,
        required in any::<bool>(),
    ) {
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        }
        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }

        let max_obj = (max_total / ratio).max(1).min(max_total);
        let toml_src = format!(
            "[storage.needs.log_a]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"strict_chain\"\nmax_entry_bytes = 4096\nretention = \"days({days})\"\nrequired = {required}\n\n[storage.needs.blobs_a]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {max_total}\nmax_object_bytes = {max_obj}\naccess = \"private_world\"\n\n[storage.needs.scratch_a]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 8192\nrequired = false\n"
        );
        let parsed = match storage_needs_from_app_toml(&toml_src) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("valid toml failed: {err}"))),
        };
        prop_assert!(!parsed.is_empty());
        prop_assert!(!parsed.is_ephemeral_only());
        if let Some(log_need) = parsed.needs.get("log_a") {
            prop_assert_eq!(log_need.required, required);
            prop_assert_eq!(log_need.spec.kind(), NeedKind::DurableJournal);
            if let NeedSpec::DurableJournal { retention, .. } = log_need.spec {
                prop_assert_eq!(retention, Retention::Days(days));
            } else {
                prop_assert!(false, "expected DurableJournal");
            }
        } else {
            prop_assert!(false, "missing log_a");
        }

        let eph_only = "[storage.needs.tmp_buf]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n";
        let eph_parsed = match storage_needs_from_app_toml(eph_only) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("ephemeral toml failed: {err}"))),
        };
        prop_assert!(eph_parsed.is_ephemeral_only());
    }

    #[test]
    fn storage_needs_rejects_location_fields_bad_names_and_bounds(
        loc_idx in 0_usize..LOCATION_FIELDS.len(),
        total in 1_u64..=100_000,
        excess in 1_u64..=100_000,
    ) {
        let loc_field = LOCATION_FIELDS[loc_idx];
        let loc_toml = format!("[storage.needs.bad]\n{loc_field} = \"/tmp/x\"\n");
        prop_assert_eq!(
            storage_needs_from_app_toml(&loc_toml),
            Err(StorageNeedsError::LocationField {
                need: "bad".to_owned(),
                field: loc_field.to_owned(),
            })
        );

        let too_long = "a".repeat(MAX_NEED_NAME_BYTES + 1);
        let long_toml = format!("[storage.needs.{too_long}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1\n");
        prop_assert!(matches!(
            storage_needs_from_app_toml(&long_toml),
            Err(StorageNeedsError::InvalidName(_))
        ));

        let obj = total.saturating_add(excess);
        let blob_toml = format!(
            "[storage.needs.b]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {obj}\naccess = \"private_world\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&blob_toml),
            Err(StorageNeedsError::ObjectExceedsTotal { need: "b".to_owned() })
        );

        let scratch_toml = "[storage.needs.s]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\nsurvives_restart = true\n";
        prop_assert_eq!(
            storage_needs_from_app_toml(scratch_toml),
            Err(StorageNeedsError::ScratchSurvivesRestart { need: "s".to_owned() })
        );
    }
}
