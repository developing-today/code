//! Property-based tests for `metering_schedule`, `agent_majority`, and `library_gate`.
//!
//! Producer run: `2026-12-25T15:45:08Z` (`2026-12-25T09:45:08-06:00`, model: `Gemini`).
//! Refs #20785, #4403.

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    EVENT_PROFILE_SET, EVENT_VISITOR_ACT, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, Entrant,
    ItemOp, ParticipantKind, PresenceRoster, ProfileStore, VisitorAct, VisitorError, Visitors,
    WorldProfile, starter_visitor_role, visitor_summary,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::metering_schedule::{
    Calibration, CalibrationCase, FunctionClass, FunctionMeter, HostUnits, MeterLimits,
    MeterRefusal, MeteringError, MeteringSchedule, ScheduleHistory, WorkDimension, WorkSample,
    route,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{EVENT_CLAIM_EXPIRE, SurfaceActor, SurfaceEvent, SurfaceId};
use id_caps::world_agents::AgentPresence;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const CATALOG_CAPS: [&str; 4] = ["RocCap", "records.read", "time.now", "chat.say"];
const WORLD: &str = "studio";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn subset_from_mask(mask: u8) -> BTreeSet<String> {
    CATALOG_CAPS
        .iter()
        .enumerate()
        .filter(|(bit, _)| (mask & (1_u8 << bit)) != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect()
}

fn make_record(
    requirements: Vec<PlatformRequirement>,
    declared_only: bool,
    outcome: ResolutionOutcome,
) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "chess-room".to_owned(),
        library_name: "greeter".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:9f2".to_owned(),
        source: ImportSource::Registry,
        declared_only,
        closure: Vec::new(),
        transitive_requirements: requirements,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/platform-v1".to_owned(),
            catalog_version: "2026-11".to_owned(),
        }),
        outcome,
    }
}

fn make_registry() -> RoleRegistry {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    let _ = registry.upsert(starter_visitor_role(), OWNER, T0);
    let mut chat_visitor = starter_visitor_role();
    chat_visitor.name = "chat_visitor".to_owned();
    chat_visitor.ceiling = WorldScopes::JOIN.union(WorldScopes::CHAT);
    let _ = registry.upsert(chat_visitor, OWNER, T0);
    let mut contributor = starter_visitor_role();
    contributor.name = "contributor".to_owned();
    contributor.ceiling = WorldScopes::GUEST;
    let _ = registry.upsert(contributor, OWNER, T0);
    let _ = registry.grant("participant", AgentId([1_u8; 32]), OWNER, T0);
    let _ = registry.grant("participant", AgentId([2_u8; 32]), OWNER, T0);
    registry
}

proptest! {
    /// Property 1: `MeteringSchedule::price` uses exact ceiling division in milli-units,
    /// refuses unlisted providers or non-zero unlisted dimensions, ignores zero unlisted work,
    /// and refuses arithmetic overflow without wrapping.
    #[test]
    fn metering_schedule_rounding_linearity_and_overflow_refusal(
        version in 1_u32..=10_000,
        rows_rate in 0_u64..=50_000,
        bytes_rate in 0_u64..=50_000,
        rows_amt in 0_u64..=10_000,
        bytes_amt in 0_u64..=10_000,
        unlisted_amt in 1_u64..=1_000,
    ) {
        let schedule = MeteringSchedule::new(version)
            .with_rate("graph", WorkDimension::RowsVisited, rows_rate)
            .with_rate("graph", WorkDimension::BytesHashed, bytes_rate);

        let sample = WorkSample::new(
            "graph",
            [
                (WorkDimension::RowsVisited, rows_amt),
                (WorkDimension::BytesHashed, bytes_amt),
            ],
        );
        let priced = schedule.price(&sample);
        let expected_milli = rows_rate * rows_amt + bytes_rate * bytes_amt;
        let expected_units = expected_milli.div_ceil(1_000);
        prop_assert!(priced.is_ok());
        if let Ok(p) = priced {
            prop_assert_eq!(p.version, version);
            prop_assert_eq!(p.units, HostUnits(expected_units));
        }

        // Zero work in an unlisted dimension does not alter cost or trigger refusal.
        let with_zero_unlisted = WorkSample::new(
            "graph",
            [
                (WorkDimension::RowsVisited, rows_amt),
                (WorkDimension::BytesHashed, bytes_amt),
                (WorkDimension::FramesDecoded, 0),
            ],
        );
        prop_assert_eq!(schedule.price(&with_zero_unlisted), priced);

        // Non-zero work in an unlisted dimension is refused, never priced at zero.
        let bad_dim = WorkSample::new("graph", [(WorkDimension::FramesDecoded, unlisted_amt)]);
        prop_assert_eq!(
            schedule.price(&bad_dim),
            Err(MeteringError::UnknownDimension {
                provider: "graph".to_owned(),
                dimension: "frames_decoded",
            })
        );

        // Unknown provider is refused even with empty work.
        let bad_prov = WorkSample::new("unknown_provider", []);
        prop_assert_eq!(
            schedule.price(&bad_prov),
            Err(MeteringError::UnknownProvider("unknown_provider".to_owned()))
        );

        // Arithmetic overflow is refused rather than wrapped.
        let max_sched = MeteringSchedule::new(version)
            .with_rate("heavy", WorkDimension::BytesRead, u64::MAX);
        let ovf_sample = WorkSample::new("heavy", [(WorkDimension::BytesRead, 2)]);
        prop_assert_eq!(max_sched.price(&ovf_sample), Err(MeteringError::Overflow));
    }

    /// Property 2: `ScheduleHistory` enforces strictly increasing schedule versions and
    /// reprices historical samples strictly under their recorded version.
    #[test]
    fn schedule_history_strict_monotonicity_and_versioned_repricing(
        v1 in 1_u32..=1_000,
        delta_v in 1_u32..=1_000,
        r1 in 1_u64..=5_000,
        r2 in 1_u64..=5_000,
        amt in 1_u64..=1_000,
    ) {
        let v2 = v1 + delta_v;
        let mut history = ScheduleHistory::new();
        prop_assert_eq!(
            history.price(&WorkSample::new("graph", [])),
            Err(MeteringError::UnknownVersion(0))
        );

        let s1 = MeteringSchedule::new(v1).with_rate("graph", WorkDimension::RowsVisited, r1);
        let s2 = MeteringSchedule::new(v2).with_rate("graph", WorkDimension::RowsVisited, r2);
        prop_assert!(history.publish(s1.clone()).is_ok());
        prop_assert!(history.publish(s2.clone()).is_ok());

        // Equal or older versions are refused.
        prop_assert_eq!(
            history.publish(MeteringSchedule::new(v2)),
            Err(MeteringError::VersionNotNewer { got: v2, last: v2 })
        );
        prop_assert_eq!(
            history.publish(MeteringSchedule::new(v1)),
            Err(MeteringError::VersionNotNewer { got: v1, last: v2 })
        );

        let sample = WorkSample::new("graph", [(WorkDimension::RowsVisited, amt)]);
        prop_assert_eq!(history.price(&sample), s2.price(&sample));
        prop_assert_eq!(history.reprice(v1, &sample), s1.price(&sample));
        prop_assert_eq!(
            history.reprice(v2 + 1, &sample),
            Err(MeteringError::UnknownVersion(v2 + 1))
        );
    }

    /// Property 3: `FunctionMeter` enforces both burst bucket and per-tick ceiling invariants,
    /// refills monotonically capped at `burst`, and `route` partitions records losslessly by class.
    #[test]
    fn function_meter_burst_tick_ceiling_refill_and_route_partition(
        burst in 1_u64..=300,
        refill_per_tick in 0_u64..=150,
        tick_ceiling in 1_u64..=300,
        class_idx in 0_usize..3,
        charge_a in 1_u64..=120,
        charge_b in 1_u64..=120,
        tick_gap in 0_u64..=10,
    ) {
        let class = match class_idx {
            0 => FunctionClass::Guest,
            1 => FunctionClass::Provider,
            _ => FunctionClass::Maintenance,
        };
        let mut meter = FunctionMeter::new();
        meter.set(
            "fn_alpha",
            class,
            MeterLimits {
                burst,
                refill_per_tick,
                tick_ceiling,
            },
            0,
        );
        // 1_000 milli-units per row => 1 HostUnit per row.
        let sched = MeteringSchedule::new(1).with_rate("graph", WorkDimension::RowsVisited, 1_000);
        let mut records = Vec::new();

        // Charge A at tick 1.
        let avail_before_a = meter.available("fn_alpha", 1);
        prop_assert_eq!(avail_before_a, Some(burst));
        let p_a = sched.price(&WorkSample::new("graph", [(WorkDimension::RowsVisited, charge_a)]));
        prop_assert!(p_a.is_ok());
        if let Ok(priced_a) = p_a {
            let rec_a = meter.charge("fn_alpha", priced_a, 1);
            prop_assert_eq!(rec_a.class, class);
            if charge_a > tick_ceiling {
                prop_assert_eq!(rec_a.refused, Some(MeterRefusal::TickCeiling));
                prop_assert_eq!(meter.available("fn_alpha", 1), Some(burst));
            } else if charge_a > burst {
                prop_assert_eq!(rec_a.refused, Some(MeterRefusal::Burst));
                prop_assert_eq!(meter.available("fn_alpha", 1), Some(burst));
            } else {
                prop_assert_eq!(rec_a.refused, None);
                prop_assert_eq!(meter.available("fn_alpha", 1), Some(burst - charge_a));
            }
            records.push(rec_a);
        }

        // Advance to tick2 = 1 + tick_gap; available must never exceed burst.
        let tick2 = 1 + tick_gap;
        let avail_t2 = meter.available("fn_alpha", tick2);
        prop_assert!(avail_t2.is_some());
        if let Some(a2) = avail_t2 {
            prop_assert!(a2 <= burst);
        }

        let p_b = sched.price(&WorkSample::new("graph", [(WorkDimension::RowsVisited, charge_b)]));
        prop_assert!(p_b.is_ok());
        if let Ok(priced_b) = p_b {
            let rec_b = meter.charge("fn_alpha", priced_b, tick2);
            prop_assert_eq!(rec_b.class, class);
            records.push(rec_b);
            let unmetered = meter.charge("fn_unregistered", priced_b, tick2);
            prop_assert_eq!(unmetered.refused, Some(MeterRefusal::Unmetered));
            records.push(unmetered);
        }

        let routed = route(records.clone());
        let total_routed: usize = routed.values().map(Vec::len).sum();
        prop_assert_eq!(total_routed, records.len());
        for (sink_class, sink_records) in &routed {
            for rec in sink_records {
                prop_assert_eq!(rec.class, *sink_class);
            }
        }
    }

    /// Property 4: `Calibration::check` flags drift if and only if `|actual - expected| > tolerance`.
    #[test]
    fn calibration_check_exact_drift_threshold_and_direction(
        rate in 1_u64..=10_000,
        amount in 1_u64..=1_000,
        expected in 0_u64..=20_000,
        tolerance in 0_u32..=20_000,
    ) {
        let sched = MeteringSchedule::new(1).with_rate("graph", WorkDimension::RowsVisited, rate);
        let actual = (rate * amount).div_ceil(1_000);
        let cal = Calibration {
            tolerance_bps: tolerance,
            cases: vec![CalibrationCase {
                name: "graph_rows".to_owned(),
                sample: WorkSample::new("graph", [(WorkDimension::RowsVisited, amount)]),
                expected: HostUnits(expected),
            }],
        };

        let drifts = cal.check(&sched);
        let diff = actual.abs_diff(expected);
        let within =
            u128::from(diff) * 10_000 <= u128::from(expected) * u128::from(tolerance);
        if within {
            prop_assert!(drifts.is_empty());
        } else {
            prop_assert_eq!(drifts.len(), 1);
            prop_assert_eq!(drifts[0].expected, HostUnits(expected));
            prop_assert_eq!(&drifts[0].actual, &Ok(HostUnits(actual)));
        }
    }

    /// Property 5: `ProfileStore::set` is strictly owner-only, rejects zero summary cadence,
    /// bumps version monotonically on valid owner updates, and round-trips through JSON.
    #[test]
    fn agent_majority_profile_store_owner_only_and_version_monotonicity(
        cadence in 1_u64..=86_400,
        presence_emphasis in any::<bool>(),
        agent_majority in any::<bool>(),
        impostor in "[a-z]{1,12}",
    ) {
        prop_assume!(impostor != OWNER);
        let registry = make_registry();
        let mut store = ProfileStore::new(WORLD, OWNER);
        prop_assert_eq!(store.version(), 0);

        let mut profile = if agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };
        profile.visitor_defaults.summary_cadence_secs = cadence;
        profile.visitor_defaults.presence_emphasis = presence_emphasis;

        // Non-owner is refused, version stays 0, audit records the attempt.
        prop_assert_eq!(
            store.set(&registry, &impostor, profile.clone(), T0),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(store.events().len(), 1);
        prop_assert_eq!(store.events()[0].kind.as_str(), EVENT_PROFILE_SET);

        // Zero cadence is refused even by owner.
        let mut bad = profile.clone();
        bad.visitor_defaults.summary_cadence_secs = 0;
        prop_assert_eq!(
            store.set(&registry, OWNER, bad, T0 + 1),
            Err(VisitorError::BadProfile)
        );
        prop_assert_eq!(store.version(), 0);

        // Valid owner update increments version and JSON round-trips.
        prop_assert_eq!(store.set(&registry, OWNER, profile.clone(), T0 + 2), Ok(1));
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &profile);

        let raw = store.to_json();
        let decoded: Result<WorldProfile, _> = serde_json::from_value(raw["profile"].clone());
        prop_assert_eq!(decoded.ok(), Some(profile));
    }

    /// Property 6: `Visitors` enforces agent-key exclusion, role-ceiling scoping,
    /// owner-only override refusal, and no silent override of agent-held items.
    #[test]
    fn agent_majority_visitor_ceiling_and_no_agent_override_invariants(
        human_byte in 10_u8..=250,
        role_idx in 0_usize..3,
        act_idx in 0_usize..6,
        item_id in 1_u64..=500,
    ) {
        let registry = make_registry();
        let mut visitors = Visitors::new(WORLD, OWNER);
        let human_key = [human_byte; 32];

        // Agent key [1; 32] cannot be granted a human visitor role.
        prop_assert_eq!(
            visitors.grant(&registry, OWNER, [1_u8; 32], "visitor", T0),
            Err(VisitorError::AgentAsHuman)
        );
        prop_assert_eq!(visitors.events().last().map(|e| e.kind.as_str()), Some(EVENT_VISITOR_GRANT));

        // Ceilings as installed by `make_registry`: the starter visitor
        // role is JOIN|CHAT (agent_majority.rs `starter_visitor_role`;
        // production test: "The starter visitor observes and chats").
        let (role_name, ceiling) = match role_idx {
            0 => ("visitor", WorldScopes::JOIN.union(WorldScopes::CHAT)),
            1 => ("chat_visitor", WorldScopes::JOIN.union(WorldScopes::CHAT)),
            _ => ("contributor", WorldScopes::GUEST),
        };
        prop_assert_eq!(visitors.grant(&registry, OWNER, human_key, role_name, T0 + 1), Ok(()));
        prop_assert!(visitors.is_visitor(&human_key));

        let agent_holder = SurfaceActor::Agent {
            agent: "01".repeat(32),
            role: "participant".to_owned(),
        };
        let act = match act_idx {
            0 => VisitorAct::Observe {
                surface: SurfaceId::Board("sprint".to_owned()),
            },
            1 => VisitorAct::PostChat,
            2 => VisitorAct::Item {
                board: "sprint".to_owned(),
                item: item_id,
                op: ItemOp::Claim,
                holder: None,
            },
            3 => VisitorAct::Item {
                board: "sprint".to_owned(),
                item: item_id,
                op: ItemOp::Move,
                holder: Some(agent_holder.clone()),
            },
            4 => VisitorAct::Review {
                document: "spec".to_owned(),
            },
            _ => VisitorAct::Override {
                board: "sprint".to_owned(),
                item: item_id,
            },
        };

        let events_before = visitors.events().len();
        let res = visitors.act(&registry, &human_key, &act, T0 + 2);
        prop_assert_eq!(visitors.events().len(), events_before + 1);
        prop_assert_eq!(visitors.events().last().map(|e| e.kind.as_str()), Some(EVENT_VISITOR_ACT));

        match act.needed_scope() {
            None => prop_assert_eq!(res, Err(VisitorError::OwnerOnly)),
            Some(needed) => {
                if !ceiling.implied().contains(needed) {
                    prop_assert_eq!(res, Err(VisitorError::OutsideCeiling { needed }));
                } else if matches!(
                    act,
                    VisitorAct::Item {
                        holder: Some(SurfaceActor::Agent { .. }),
                        ..
                    }
                ) {
                    prop_assert_eq!(
                        res,
                        Err(VisitorError::AgentWorkHeld {
                            holder: agent_holder,
                        })
                    );
                } else {
                    prop_assert_eq!(res, Ok(()));
                }
            }
        }

        // Revocation removes grant and audits.
        prop_assert_eq!(visitors.revoke(OWNER, &human_key, T0 + 3), Ok(()));
        prop_assert!(!visitors.is_visitor(&human_key));
        prop_assert_eq!(visitors.events().last().map(|e| e.kind.as_str()), Some(EVENT_VISITOR_REVOKE));
    }

    /// Property 7: `PresenceRoster` enforces honest agent labelling, refuses agent keys posing
    /// as humans and ownerless agents, and places humans before agents when emphasized.
    #[test]
    fn agent_majority_presence_roster_honesty_and_ordering(
        human_count in 0_usize..=4,
        agent_count in 0_usize..=4,
        agent_majority in any::<bool>(),
        presence_emphasis in any::<bool>(),
    ) {
        let registry = make_registry();
        let mut roster = PresenceRoster::new(WORLD);

        // Agent key with grant cannot enter as a human.
        let masquerade = Entrant::Human {
            key: [1_u8; 32],
            name: "pretender".to_owned(),
            role: "visitor".to_owned(),
        };
        prop_assert_eq!(
            roster.enter(&registry, masquerade, T0),
            Err(VisitorError::AgentAsHuman)
        );

        // Agent without owner name is refused.
        let ownerless = Entrant::Agent(AgentPresence {
            agent_key: [30_u8; 32],
            agent_label: "bot-orphan".to_owned(),
            owner: "   ".to_owned(),
            role: "participant".to_owned(),
        });
        prop_assert_eq!(
            roster.enter(&registry, ownerless, T0 + 1),
            Err(VisitorError::MissingOwner)
        );

        for i in 0..human_count {
            let key = [100_u8 + (i as u8); 32];
            let res = roster.enter(
                &registry,
                Entrant::Human {
                    key,
                    name: format!("z_human_{i}"),
                    role: "visitor".to_owned(),
                },
                T0 + 10 + (i as u64),
            );
            prop_assert_eq!(res, Ok(()));
        }

        for i in 0..agent_count {
            let key = [200_u8 + (i as u8); 32];
            let res = roster.enter(
                &registry,
                Entrant::Agent(AgentPresence {
                    agent_key: key,
                    agent_label: format!("a_bot_{i}"),
                    owner: format!("owner_{}", i % 2),
                    role: "participant".to_owned(),
                }),
                T0 + 20 + (i as u64),
            );
            prop_assert_eq!(res, Ok(()));
        }

        let mut profile = if agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };
        profile.visitor_defaults.presence_emphasis = presence_emphasis;

        let view = roster.view(&profile);
        prop_assert_eq!(view.humans, human_count);
        prop_assert_eq!(view.agents, agent_count);
        prop_assert_eq!(view.lines.len(), human_count + agent_count);

        for line in &view.lines {
            match line.kind {
                ParticipantKind::Human => prop_assert!(line.owner.is_none()),
                ParticipantKind::Agent => {
                    prop_assert!(line.owner.is_some());
                    prop_assert!(line.display.contains("agent of "));
                }
            }
        }

        if agent_majority && presence_emphasis && human_count > 0 && agent_count > 0 {
            let first_agent_pos = view
                .lines
                .iter()
                .position(|l| l.kind == ParticipantKind::Agent);
            let last_human_pos = view
                .lines
                .iter()
                .rposition(|l| l.kind == ParticipantKind::Human);
            prop_assert!(last_human_pos < first_agent_pos);
        }
    }

    /// Property 8: `visitor_summary` filters strictly by `(since, through]`, counts executed
    /// vs refused events separately, and records stalled items only for executed claim expiries.
    #[test]
    fn agent_majority_visitor_summary_window_and_stalled_counting(
        since_opt in prop::option::of(0_u64..=50),
        through in 0_u64..=100,
        events_spec in prop::collection::vec((0_u64..=100, any::<bool>(), any::<bool>(), 1_u64..=20), 0..16),
    ) {
        let audit: Vec<SurfaceEvent> = events_spec
            .iter()
            .enumerate()
            .map(|(idx, &(at, is_exec, is_expire, item))| SurfaceEvent {
                kind: if is_expire {
                    EVENT_CLAIM_EXPIRE.to_owned()
                } else {
                    "surface.item.move".to_owned()
                },
                world: WORLD.to_owned(),
                surface: SurfaceId::Board("sprint".to_owned()),
                item: Some(item),
                actor: format!("actor_{idx}"),
                outcome: if is_exec {
                    "executed".to_owned()
                } else {
                    "refused:denied".to_owned()
                },
                at,
            })
            .collect();

        let summary = visitor_summary(&audit, since_opt, through);
        let in_window: Vec<&SurfaceEvent> = audit
            .iter()
            .filter(|e| since_opt.is_none_or(|s| e.at > s) && e.at <= through)
            .collect();

        prop_assert_eq!(summary.is_quiet(), in_window.is_empty());
        if let Some(delta) = summary.surfaces.get(&SurfaceId::Board("sprint".to_owned())) {
            let expected_exec = in_window.iter().filter(|e| e.outcome == "executed").count() as u64;
            let expected_refused = in_window.iter().filter(|e| e.outcome != "executed").count() as u64;
            let actual_exec: u64 = delta.executed.values().sum();
            prop_assert_eq!(actual_exec, expected_exec);
            prop_assert_eq!(delta.refused, expected_refused);

            let expected_stalled: BTreeSet<u64> = in_window
                .iter()
                .filter(|e| e.outcome == "executed" && e.kind == EVENT_CLAIM_EXPIRE)
                .filter_map(|e| e.item)
                .collect();
            prop_assert_eq!(&delta.stalled_items, &expected_stalled);
        }
    }

    /// Property 9: `check_import` accepts iff all three subset checks and declaration matching
    /// hold, and on refusal reports exact exhaustive excess sets under `IMPORT_REQUIREMENT_UNMET`.
    #[test]
    fn library_gate_subset_completeness_and_exhaustiveness(
        declared_mask in 0_u8..16,
        platform_mask in 0_u8..16,
        requested_mask in 0_u8..16,
        discovered_mask in 0_u8..16,
    ) {
        let declared = subset_from_mask(declared_mask);
        let platform = subset_from_mask(platform_mask);
        let requested = subset_from_mask(requested_mask);
        let discovered = subset_from_mask(discovered_mask);

        let reqs: Vec<PlatformRequirement> = declared
            .iter()
            .map(|name| PlatformRequirement {
                name: name.clone(),
                version_pin: None,
            })
            .collect();
        let rec = make_record(reqs, false, ResolutionOutcome::Resolved);
        let gate_inputs = GateInputs {
            platform_surface: platform.clone(),
            world_requested: requested.clone(),
            discovered_used: discovered.clone(),
            discovered_used_certified: true,
            require_checked: false,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate_inputs);
        let missing_platform: BTreeSet<String> = declared.difference(&platform).cloned().collect();
        let missing_requested: BTreeSet<String> = declared
            .union(&discovered)
            .filter(|name| !requested.contains(*name))
            .cloned()
            .collect();
        let undeclared_used: BTreeSet<String> = discovered.difference(&declared).cloned().collect();

        let should_accept =
            missing_platform.is_empty() && missing_requested.is_empty() && undeclared_used.is_empty();

        if should_accept {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            prop_assert!(verdict.diagnostic.is_some());
            if let Some(diag) = &verdict.diagnostic {
                prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            }
            if let GateOutcome::Refused(failures) = &verdict.outcome {
                let excess_for = |sr: GateSubreason| -> BTreeSet<String> {
                    failures
                        .iter()
                        .find(|f| f.subreason == sr)
                        .map(|f| f.excess.iter().map(|e| e.name.clone()).collect())
                        .unwrap_or_default()
                };
                prop_assert_eq!(excess_for(GateSubreason::NotOnPlatform), missing_platform);
                prop_assert_eq!(excess_for(GateSubreason::NotRequested), missing_requested);
                prop_assert_eq!(excess_for(GateSubreason::DeclarationMismatch), undeclared_used);
            } else {
                prop_assert!(false, "expected GateOutcome::Refused");
            }
        }
    }

    /// Property 10: `check_import` fails closed on unverified provenance, uncertified used sets,
    /// mismatched version pins, and upstream resolution refusals.
    #[test]
    fn library_gate_fail_closed_provenance_certification_and_version_pin(
        declared_only in any::<bool>(),
        require_checked in any::<bool>(),
        discovered_used_certified in any::<bool>(),
        bad_pin in 2_u32..=100,
        use_bad_pin in any::<bool>(),
    ) {
        let pin = if use_bad_pin { Some(bad_pin) } else { Some(1) };
        let rec = make_record(
            vec![PlatformRequirement {
                name: "time.now".to_owned(),
                version_pin: pin,
            }],
            declared_only,
            ResolutionOutcome::Resolved,
        );
        let gate_inputs = GateInputs {
            platform_surface: BTreeSet::from(["time.now".to_owned()]),
            world_requested: BTreeSet::from(["time.now".to_owned()]),
            discovered_used: BTreeSet::from(["time.now".to_owned()]),
            discovered_used_certified,
            require_checked,
        };

        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &gate_inputs);
        let expect_unverified = require_checked && declared_only;
        let expect_uncertified = !discovered_used_certified;
        let expect_version_mismatch = use_bad_pin;

        if !expect_unverified && !expect_uncertified && !expect_version_mismatch {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
        } else if let GateOutcome::Refused(failures) = &verdict.outcome {
            let has = |sr: GateSubreason| failures.iter().any(|f| f.subreason == sr);
            prop_assert_eq!(has(GateSubreason::UnverifiedProvenance), expect_unverified);
            prop_assert_eq!(has(GateSubreason::UncertifiedUsedSet), expect_uncertified);
            prop_assert_eq!(has(GateSubreason::VersionMismatch), expect_version_mismatch);
        } else {
            prop_assert!(false, "expected GateOutcome::Refused");
        }

        // Upstream resolution refusal is always surfaced as ResolutionRefused.
        let refused_rec = make_record(
            Vec::new(),
            false,
            ResolutionOutcome::Refused(ResolutionRefusal::UnknownManifest {
                hash: "blake3:missing".to_owned(),
            }),
        );
        let res_verdict = check_import(&refused_rec, &PROVIDER_REGISTRY, &gate_inputs);
        prop_assert!(matches!(res_verdict.outcome, GateOutcome::ResolutionRefused(_)));
    }
}
