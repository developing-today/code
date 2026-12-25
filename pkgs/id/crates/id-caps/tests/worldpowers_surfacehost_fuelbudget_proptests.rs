//! Property-based tests for `world_powers`, `surface_host`, and `fuel_budget`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_grant(id: &str, parent: Option<&str>, payer: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: parent.map(str::to_owned),
        payer: payer.to_owned(),
        executor: Some("exec-1".to_owned()),
        effect_classes: BTreeSet::from(["kv.set".to_owned()]),
        expires_at_ms,
        revoked: false,
    }
}

proptest! {
    #[test]
    fn world_powers_lattice_and_names_round_trip(
        a_raw in 0_u16..=0x01ff,
        b_raw in 0_u16..=0x01ff,
    ) {
        let a = WorldPowers::from_bits(a_raw);
        let b = WorldPowers::from_bits(b_raw);
        prop_assert!(a.is_some() && b.is_some());
        if let (Some(pa), Some(pb)) = (a, b) {
            prop_assert_eq!(pa.bits(), a_raw);
            let names: Vec<&str> = pa.names().collect();
            prop_assert_eq!(WorldPowers::from_names(names), Some(pa));
            prop_assert_eq!(pa.union(pb), pb.union(pa));
            prop_assert_eq!(pa.intersect(pb), pb.intersect(pa));
            prop_assert_eq!(pa.union(pa), pa);
            prop_assert_eq!(pa.intersect(pa), pa);
            prop_assert!(pa.union(pb).contains(pa));
            prop_assert!(pa.contains(pa.intersect(pb)));
            let eff = WorldPowers::effective(WorldScopes::EMPTY, pa);
            prop_assert_eq!(eff, pa);
        }
    }

    #[test]
    fn world_powers_rejects_unrecognized_bits_and_maps_tags(
        high_bits in 1_u16..=0x007f,
        tag in "[a-z]{1,12}",
    ) {
        let invalid = high_bits << 9;
        prop_assert_eq!(WorldPowers::from_bits(invalid), None);
        let expected = if tag == MUTED_TAG {
            WorldPowers::MUTE
        } else {
            WorldPowers::TAG
        };
        prop_assert_eq!(power_to_change_tag(&tag), expected);
    }

    #[test]
    fn surface_host_serializes_lww_edits_and_abandonment(
        append_count in 1_u64..=6,
        abandon in any::<bool>(),
    ) {
        let mut registry = RoleRegistry::new("world-1");
        registry.install_starters("owner", 1_000);
        let actor_id = AgentId([9_u8; 32]);
        let _ = registry.grant("participant", actor_id, "owner", 1_000);
        let editor = SurfaceActor::agent(actor_id, "participant");
        let owner = SurfaceActor::owner("owner");

        let mut surfaces = WorkSurfaces::new("world-1");
        let def = DocumentDefinition {
            name: "notes".to_owned(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        };
        prop_assert!(surfaces.define_document(&owner, def, 1_000).is_ok());

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());
        if abandon {
            let out = host.edit_with_retry(&registry, &editor, "notes", 3, 1_001, |_, _| None);
            prop_assert_eq!(out, Ok(RetryOutcome::Abandoned { rejections: 0 }));
        } else {
            for step in 1..=append_count {
                let out = host.edit_with_retry(&registry, &editor, "notes", 3, 1_000 + step, |_, _| {
                    Some(EditOp::Append {
                        text: format!("line-{step}\n"),
                    })
                });
                prop_assert_eq!(
                    out,
                    Ok(RetryOutcome::Edited {
                        revision: step,
                        rejections: 0,
                    })
                );
            }
        }
    }

    #[test]
    fn fuel_ledger_conserves_units_across_split_reserve_and_settle(
        initial in 200_u64..=10_000,
        split_amt in 50_u64..=150,
        max_guest in 10_u64..=30,
        max_host in 5_u64..=15,
        used_guest in 0_u64..=10,
        used_host in 0_u64..=5,
        outcome_idx in 0_usize..=2,
    ) {
        let mut ledger = FuelLedger::new();
        let root = make_grant("root", None, "payer-a", 10_000);
        prop_assert_eq!(ledger.issue(root, initial), Ok(()));

        let child = make_grant("child", Some("root"), "payer-a", 5_000);
        prop_assert_eq!(ledger.split(child, split_amt, 1_000), Ok(()));

        let widening_child = make_grant("wide", Some("root"), "payer-a", 20_000);
        prop_assert_eq!(
            ledger.split(widening_child, 1, 1_000),
            Err(BudgetRefusal::Widening)
        );

        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "deadbeef".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-a".to_owned(),
            effect_classes: BTreeSet::from(["kv.set".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: used_guest,
            schedule_version: 1,
            expires_at_ms: 4_000,
        };
        prop_assert_eq!(ledger.reserve("inv-1", "child", &quote, 1_000), Ok(()));
        prop_assert_eq!(ledger.reserve("inv-1", "child", &quote, 1_000), Ok(()));

        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let meas = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: vec![],
        };
        let settled = ledger.settle("inv-1", &meas);
        prop_assert!(settled.is_ok());
        if let Ok(receipt) = settled {
            prop_assert_eq!(
                receipt.debited_guest + receipt.debited_host + receipt.released,
                max_guest + max_host
            );
            prop_assert_eq!(ledger.settle("inv-1", &meas), Ok(receipt));
        }
        if let (Some(root_bal), Some(child_bal)) = (ledger.balance("root"), ledger.balance("child")) {
            let total = root_bal.available
                + root_bal.reserved
                + root_bal.consumed
                + child_bal.available
                + child_bal.reserved
                + child_bal.consumed;
            prop_assert_eq!(total, initial);
            prop_assert_eq!(child_bal.reserved, 0);
        }
    }
}
