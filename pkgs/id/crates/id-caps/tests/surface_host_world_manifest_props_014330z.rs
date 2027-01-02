//! Property-based tests for `surface_host` and `world_manifest` (Run `014330z`).

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::{MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn setup_host_and_registry(agent_byte: u8) -> (SurfaceHost, RoleRegistry, SurfaceActor) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    let agent = AgentId([agent_byte; 32]);
    let _ = registry.grant("participant", agent, "owner", T0);

    let owner = SurfaceActor::owner("owner");
    let mut surfaces = WorkSurfaces::new(WORLD);
    let _ = surfaces.define_document(
        &owner,
        DocumentDefinition {
            name: "plan".to_owned(),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                "participant".to_owned(),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        },
        T0,
    );
    (
        SurfaceHost::new(surfaces),
        registry,
        SurfaceActor::agent(agent, "participant"),
    )
}

proptest! {
    #[test]
    fn retry_outcome_accessors_are_consistent(
        revision in any::<u64>(),
        rejections in any::<u32>(),
    ) {
        let edited = RetryOutcome::Edited { revision, rejections };
        prop_assert!(edited.is_edited());
        prop_assert!(!edited.is_abandoned());
        prop_assert_eq!(edited.revision(), Some(revision));
        prop_assert_eq!(edited.rejections(), rejections);
        prop_assert_eq!(edited.had_conflicts(), rejections > 0);

        let abandoned = RetryOutcome::Abandoned { rejections };
        prop_assert!(!abandoned.is_edited());
        prop_assert!(abandoned.is_abandoned());
        prop_assert_eq!(abandoned.revision(), None);
        prop_assert_eq!(abandoned.rejections(), rejections);
        prop_assert_eq!(abandoned.had_conflicts(), rejections > 0);
    }

    #[test]
    fn surface_host_edit_with_retry_abandon_and_append(
        agent_byte in 1u8..=250u8,
        payload in "[a-z0-9 _-]{1,32}",
    ) {
        let (host, registry, actor) = setup_host_and_registry(agent_byte);
        prop_assert!(host.serializes());

        let abandoned = host.edit_with_retry(&registry, &actor, "plan", 3, T0 + 1, |_, _| None);
        prop_assert_eq!(abandoned, Ok(RetryOutcome::Abandoned { rejections: 0 }));

        let edited = host.edit_with_retry(&registry, &actor, "plan", 3, T0 + 2, |_, _| {
            Some(EditOp::Append { text: payload.clone() })
        });
        prop_assert_eq!(
            edited,
            Ok(RetryOutcome::Edited {
                revision: 1,
                rejections: 0,
            })
        );

        let view = host.read(|s| s.document(&registry, &actor, "plan", T0 + 3));
        let Ok(doc) = view else {
            prop_assert!(false, "document read after edit must succeed");
            return Ok(());
        };
        prop_assert_eq!(doc.revision, 1);
        prop_assert_eq!(doc.content, payload);
    }

    #[test]
    fn world_manifest_toml_round_trip_and_plan_apply_idempotence(
        seed in proptest::option::of(0u64..1_000_000u64),
        grant_mask in 0u8..8u8,
        sched_count in 0usize..4usize,
    ) {
        let catalog = ["Screen", "time.tick", "chat.history"];
        let mut grants = Vec::new();
        for (bit, name) in catalog.iter().enumerate() {
            if (grant_mask & (1u8 << bit)) != 0 {
                grants.push((*name).to_owned());
            }
        }
        let mut schedules = BTreeMap::new();
        for i in 0..sched_count {
            schedules.insert(format!("job_{i}"), 1_700_000_000_000u64 + (i as u64) * 60_000);
        }

        let manifest = WorldManifest {
            module_hash: Some("a1b2c3d4".to_owned()),
            seed,
            grants: Some(grants),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };

        let rt = round_trip(&manifest);
        let Ok(rt_manifest) = rt else {
            prop_assert!(false, "valid manifest must round-trip through TOML");
            return Ok(());
        };
        prop_assert_eq!(&rt_manifest, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let applied = apply(&steps, &mut state);
        prop_assert!(applied.is_ok());

        let follow_up = plan(&manifest, &state);
        prop_assert!(follow_up.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    #[test]
    fn check_schedule_horizon_enforces_exact_boundary(
        now_ms in 0u64..(u64::MAX / 2),
        delta in 0u64..10_000u64,
        over_by in 1u64..10_000u64,
    ) {
        let horizon = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
        let within = vec![ApplyStep::ScheduleAt {
            id: "ok_job".to_owned(),
            at_ms: horizon.saturating_sub(delta),
        }];
        prop_assert!(check_schedule_horizon(&within, now_ms).is_ok());

        let beyond = vec![ApplyStep::ScheduleAt {
            id: "late_job".to_owned(),
            at_ms: horizon.saturating_add(over_by),
        }];
        prop_assert!(check_schedule_horizon(&beyond, now_ms).is_err());
    }
}

#[test]
fn fold_reported_ceiling_folds_default_and_preserves_empty() {
    let mut default_list: Vec<String> = default_ceiling_names().into_iter().collect();
    default_list.reverse();
    assert_eq!(fold_reported_ceiling(default_list), None);
    assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
}
