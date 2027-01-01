//! Cross-module property-based tests for `used_caps` and `shared_review`.
//!
//! Covers:
//! - `UsedCaps::new` analyzer-seal enforcement (`#25003`), invariant checks,
//!   `unreachable_refs` filtering, and deterministic `to_record_string` /
//!   `parse_record` round-trips.
//! - `UsedCaps::parse_record` fail-closed rejection of duplicate JSON keys,
//!   wrong versions, invalid scopes, and invalid certified states.
//! - `UsedCaps::partition_by_purity` / `pair_with_declared` disjointness,
//!   fail-closed `<unknown>` handling, and `PurityLevel` bounds.
//! - `SharedEditQueue` offer gating, TTL saturation, one-shot owner approval,
//!   denial, expiry, and serde round-trips.
//! - `surface_refusal_digests` threshold gating, `since` filtering, descending
//!   count ordering, and owner-facing rendering.
//! - `SurfaceSpend::from_audit` and `SpendCharger::charge` attribution,
//!   role aggregation, cursor idempotence, and unpaid-charge reporting.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedDecision, SharedEditQueue,
    SharedEditRequest, SharedEditResolution, SharedOp, SpendCharger, SurfaceSpend,
    requesting_agents, surface_delta, surface_refusal_digests,
};
use id_caps::used_caps::{UsedCaps, UsedCapsError};
use id_caps::work_surfaces::{
    BoardDefinition, ConflictModel, DocumentDefinition, ItemDraft, SurfaceActor, SurfaceId,
    WorkSurfaces,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION};
use proptest::prelude::*;

const WORLD: &str = "studio";
const OTHER_WORLD: &str = "other-world";
const BOARD: &str = "work";
const DOC: &str = "notes";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn catalog_names() -> Vec<&'static str> {
    PROVIDER_REGISTRY.entries().iter().map(|e| e.name).collect()
}

fn subset_from_mask(names: &[&'static str], mask: u16) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (idx, name) in names.iter().take(16).enumerate() {
        if ((mask >> idx) & 1) == 1 {
            out.insert((*name).to_owned());
        }
    }
    out
}

fn agent_id(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn agent_hex(byte: u8) -> String {
    agent_id(byte).to_hex()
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

fn setup_world() -> Option<(RoleRegistry, WorkSurfaces)> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    for (byte, role) in [
        (1_u8, "participant"),
        (2_u8, "participant"),
        (3_u8, "archivist-editor"),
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
    let mut surfaces = WorkSurfaces::new(WORLD);
    if surfaces
        .define_board(&owner_actor(), BoardDefinition::starter(BOARD), T0)
        .is_err()
    {
        return None;
    }
    if surfaces
        .define_document(
            &owner_actor(),
            DocumentDefinition {
                name: DOC.to_owned(),
                conflict_model: ConflictModel::AppendOnly,
                roles: BTreeMap::new(),
            },
            T0,
        )
        .is_err()
    {
        return None;
    }
    Some((registry, surfaces))
}

fn open_ledger(byte: u8, world: &str, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        world,
        role,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_used_caps_new_seals_certified_and_roundtrips_uncertified(
        used_mask in any::<u16>(),
        unreach_mask in any::<u16>(),
        include_unknown in any::<bool>(),
        partial in any::<bool>(),
        subject in "[a-z][a-z0-9/_-]{1,24}",
    ) {
        let names = catalog_names();
        prop_assert!(!names.is_empty());

        let mut used = subset_from_mask(&names, used_mask);
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let unreach = subset_from_mask(&names, unreach_mask);
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main.init".to_owned());

        // Public constructor always seals `certified = true`.
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            unreach.clone(),
        );
        prop_assert!(matches!(sealed, Err(UsedCapsError::InvalidRecord(_))));

        // Empty entry points are rejected.
        let no_entries = UsedCaps::new(
            used.clone(),
            false,
            BTreeSet::new(),
            partial,
            unreach.clone(),
        );
        prop_assert!(matches!(no_entries, Err(UsedCapsError::InvalidRecord(_))));

        // Unknown non-catalog name is rejected.
        let mut bad_used = used.clone();
        bad_used.insert("not.a.real.capability".to_owned());
        let bad_res = UsedCaps::new(
            bad_used,
            false,
            entry_points.clone(),
            partial,
            BTreeSet::new(),
        );
        prop_assert!(matches!(bad_res, Err(UsedCapsError::InvalidRecord(_))));

        // Valid uncertified construction succeeds, filters unreachable_refs, and round-trips.
        let record = match UsedCaps::new(
            used.clone(),
            false,
            entry_points.clone(),
            partial,
            unreach.clone(),
        ) {
            Ok(rec) => rec,
            Err(err) => {
                prop_assert!(false, "valid UsedCaps::new failed: {err:?}");
                return Ok(());
            }
        };
        prop_assert!(!record.certified());
        prop_assert_eq!(record.partial(), partial);
        prop_assert_eq!(record.used(), &used);
        prop_assert_eq!(record.entry_points(), &entry_points);
        prop_assert!(record.unreachable_refs().is_disjoint(record.used()));

        let encoded = record.to_record_string(&subject);
        let encoded_again = record.to_record_string(&subject);
        prop_assert_eq!(&encoded, &encoded_again);

        let parsed = UsedCaps::parse_record(&encoded);
        prop_assert_eq!(parsed, Ok((subject, record)));
    }

    #[test]
    fn prop_used_caps_parse_record_rejects_malformed_and_roundtrips_certified(
        used_mask in any::<u16>(),
        bad_version in (WANTS_VERSION + 1)..=(WANTS_VERSION + 50),
        subject in "[a-z][a-z0-9/_-]{1,20}",
    ) {
        let names = catalog_names();
        let used = subset_from_mask(&names, used_mask);
        let used_json = match serde_json::to_string(&used) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "failed to serialize used set: {err}");
                return Ok(());
            }
        };

        // Valid certified whole-world persisted record restores and
        // re-serializes to exactly the same fields and values. The
        // comparison is semantic (parsed `serde_json::Value`), not a raw
        // string comparison: key order is serializer-owned --
        // `to_record_string` builds a `serde_json::Map`, which emits
        // keys in sorted order, while `certified_json` above is written
        // in insertion order.
        let certified_json = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"{subject}","used":{used_json},"certified":true,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        let (parsed_subject, parsed_record) = match UsedCaps::parse_record(&certified_json) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "valid certified record rejected: {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(&parsed_subject, &subject);
        prop_assert!(parsed_record.certified());
        prop_assert!(!parsed_record.partial());
        let reserialized_value: serde_json::Value =
            match serde_json::from_str(&parsed_record.to_record_string(&subject)) {
                Ok(value) => value,
                Err(err) => {
                    prop_assert!(false, "re-serialized record is not valid JSON: {err}");
                    return Ok(());
                }
            };
        let certified_value: serde_json::Value = match serde_json::from_str(&certified_json) {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "certified record fixture is not valid JSON: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(reserialized_value, certified_value);

        // Duplicate JSON keys are rejected fail-closed.
        let dup_key_json = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"{subject}","used":{used_json},"certified":false,"certified":true,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&dup_key_json),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Certified + partial scope is rejected.
        let certified_partial = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"{subject}","used":{used_json},"certified":true,"entry_points":["main.init"],"scope":"partial"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&certified_partial),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Certified + <unknown> is rejected.
        let certified_unknown = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"{subject}","used":["{UNKNOWN_CAP_USAGE_KEY}"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&certified_unknown),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Wrong version is rejected.
        let wrong_version = format!(
            r#"{{"v":{bad_version},"subject":"{subject}","used":{used_json},"certified":false,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&wrong_version),
            Err(UsedCapsError::InvalidRecord(_))
        ));
    }

    #[test]
    fn prop_used_caps_purity_partition_and_pairing_invariants(
        used_mask in any::<u16>(),
        declared_mask in any::<u16>(),
        include_unknown in any::<bool>(),
    ) {
        let names = catalog_names();
        let mut used = subset_from_mask(&names, used_mask);
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let declared = subset_from_mask(&names, declared_mask);

        let mut entries = BTreeSet::new();
        entries.insert("main.init".to_owned());

        let uncertified = match UsedCaps::new(used.clone(), false, entries, false, BTreeSet::new()) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "UsedCaps::new failed: {err:?}");
                return Ok(());
            }
        };

        let part = uncertified.partition_by_purity();
        prop_assert!(!part.certified);
        prop_assert!(!part.certified_pure);
        prop_assert_eq!(part.derived_level, PurityLevel::UnscopedImpure);
        prop_assert!(part.used_pure.is_disjoint(&part.used_impure));

        let union: BTreeSet<String> = part
            .used_pure
            .union(&part.used_impure)
            .cloned()
            .collect();
        prop_assert_eq!(union, used);
        let impurity_keys: BTreeSet<String> = part.impurities.keys().cloned().collect();
        prop_assert_eq!(impurity_keys, part.used_impure.clone());
        if include_unknown {
            prop_assert!(part.used_impure.contains(UNKNOWN_CAP_USAGE_KEY));
        }

        let pairing = uncertified.pair_with_declared(&declared);
        prop_assert_eq!(pairing.unknown_use, include_unknown);
        prop_assert!(pairing.over_declared.is_none());
        prop_assert!(!pairing.under_declared.contains(UNKNOWN_CAP_USAGE_KEY));
        for cap in &pairing.under_declared {
            prop_assert!(uncertified.used().contains(cap));
            prop_assert!(!declared.contains(cap));
        }

        // Certified variant (without <unknown>) surfaces over_declared = declared - used.
        if !include_unknown {
            let used_json = match serde_json::to_string(uncertified.used()) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "json error: {err}");
                    return Ok(());
                }
            };
            let raw = format!(
                r#"{{"v":{WANTS_VERSION},"subject":"worlds/test","used":{used_json},"certified":true,"entry_points":["main.init"],"scope":"whole-world"}}"#
            );
            let (_, certified_rec) = match UsedCaps::parse_record(&raw) {
                Ok(pair) => pair,
                Err(err) => {
                    prop_assert!(false, "parse_record failed: {err:?}");
                    return Ok(());
                }
            };
            let cert_pair = certified_rec.pair_with_declared(&declared);
            let expected_over: BTreeSet<String> =
                declared.difference(certified_rec.used()).cloned().collect();
            prop_assert_eq!(cert_pair.over_declared, Some(expected_over));
            prop_assert_eq!(
                certified_rec.is_certified_pure(),
                certified_rec.used_impure().is_empty()
            );
        }
    }

    #[test]
    fn prop_shared_edit_queue_offer_gating_and_ttl_saturation(
        ttl_secs in any::<u64>(),
        title in "[a-zA-Z0-9 _-]{1,20}",
        near_max_offset in 0_u64..1000,
    ) {
        let Some((registry, mut surfaces)) = setup_world() else {
            prop_assert!(false, "setup_world failed");
            return Ok(());
        };
        let mut queue = SharedEditQueue::new(ttl_secs);
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft_item(&title),
        };

        // Owner actor is rejected as NotAnAgent.
        let err_owner = queue.offer(&surfaces, &registry, OWNER, &owner_actor(), op.clone(), T0);
        prop_assert_eq!(err_owner, Err(OfferRefusal::NotAnAgent));
        prop_assert_eq!(OfferRefusal::NotAnAgent.code(), "not_an_agent");

        // Observer role has queue_above_ceiling == false.
        let err_obs = queue.offer(
            &surfaces,
            &registry,
            OWNER,
            &actor_for(5, "observer"),
            op.clone(),
            T0,
        );
        prop_assert_eq!(err_obs, Err(OfferRefusal::QueueingOff));
        prop_assert_eq!(OfferRefusal::QueueingOff.code(), "queueing_off");

        // Archivist-editor without a preceding refusal gets NotACeilingRefusal.
        let archivist = actor_for(3, "archivist-editor");
        let err_no_refusal =
            queue.offer(&surfaces, &registry, OWNER, &archivist, op.clone(), T0);
        prop_assert_eq!(err_no_refusal, Err(OfferRefusal::NotACeilingRefusal));

        // Trigger a real not_permitted refusal on board create for archivist-editor.
        let refused = surfaces.create_item(&registry, &archivist, BOARD, draft_item(&title), T0 + 1);
        prop_assert!(refused.is_err());

        // Offer with near-u64::MAX timestamp saturates expires_at cleanly.
        let offer_at = u64::MAX - near_max_offset;
        let req_id = match queue.offer(&surfaces, &registry, OWNER, &archivist, op.clone(), offer_at) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "expected offer to succeed, got {err:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(req_id, 1);

        let pending = queue.pending();
        prop_assert_eq!(pending.len(), 1);
        prop_assert_eq!(pending[0].expires_at, offer_at.saturating_add(ttl_secs));

        // Re-offering the same refusal is rejected with AlreadyHeld.
        let dup = queue.offer(&surfaces, &registry, OWNER, &archivist, op, offer_at);
        prop_assert_eq!(dup, Err(OfferRefusal::AlreadyHeld { request_id: req_id }));
    }

    #[test]
    fn prop_shared_edit_queue_one_shot_decision_and_serde(
        ttl_secs in 10_u64..10_000,
        delay in 0_u64..20_000,
        approve_branch in any::<bool>(),
        title in "[a-zA-Z0-9_-]{1,18}",
    ) {
        let Some((registry, mut surfaces)) = setup_world() else {
            prop_assert!(false, "setup_world failed");
            return Ok(());
        };
        let mut queue = SharedEditQueue::new(ttl_secs);
        let archivist = actor_for(3, "archivist-editor");
        let op = SharedOp::Create {
            board: BOARD.to_owned(),
            draft: draft_item(&title),
        };

        prop_assert!(surfaces
            .create_item(&registry, &archivist, BOARD, draft_item(&title), T0 + 1)
            .is_err());
        let req_id = match queue.offer(&surfaces, &registry, OWNER, &archivist, op, T0 + 1) {
            Ok(id) => id,
            Err(err) => {
                prop_assert!(false, "offer failed: {err:?}");
                return Ok(());
            }
        };

        // Serde round-trip on pending SharedEditRequest.
        if let Some(req) = queue.pending().first() {
            let encoded = match serde_json::to_string(req) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "request serialize failed: {err}");
                    return Ok(());
                }
            };
            let decoded: Result<SharedEditRequest, _> = serde_json::from_str(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(parsed) = decoded {
                prop_assert_eq!(&parsed, *req);
            }
        }

        // Non-owner cannot decide before expiry.
        let wrong_owner = queue.deny(req_id, "not-the-owner", T0 + 2);
        prop_assert_eq!(
            wrong_owner,
            Err(DecideError::NotOwner {
                owner: OWNER.to_owned(),
            })
        );
        prop_assert_eq!(queue.pending().len(), 1);

        let decide_at = (T0 + 1).saturating_add(delay);
        let should_expire = delay >= ttl_secs;

        if approve_branch {
            let res = queue.approve(req_id, OWNER, &mut surfaces, &registry, decide_at);
            if should_expire {
                prop_assert_eq!(res, Err(DecideError::Expired));
                prop_assert_eq!(queue.resolutions().len(), 1);
                prop_assert_eq!(&queue.resolutions()[0].decision, &SharedDecision::Expired);
                prop_assert!(queue.resolutions()[0].by.is_none());
            } else {
                prop_assert!(matches!(res, Ok(Ok(_))));
                prop_assert_eq!(queue.resolutions().len(), 1);
                prop_assert!(matches!(
                    queue.resolutions()[0].decision,
                    SharedDecision::Approved { executed: true, .. }
                ), "expected Approved decision with executed: true");
                prop_assert!(queue.resolutions()[0].executed_index.is_some());

                // Role permissions are untouched: a second attempt by archivist is still refused.
                prop_assert!(surfaces
                    .create_item(&registry, &archivist, BOARD, draft_item("again"), decide_at + 1)
                    .is_err());
            }
        } else {
            let res = queue.deny(req_id, OWNER, decide_at);
            if should_expire {
                prop_assert_eq!(res, Err(DecideError::Expired));
                prop_assert_eq!(&queue.resolutions()[0].decision, &SharedDecision::Expired);
            } else {
                prop_assert_eq!(res, Ok(()));
                prop_assert_eq!(&queue.resolutions()[0].decision, &SharedDecision::Denied);
                prop_assert!(queue.resolutions()[0].executed_index.is_none());
            }
        }

        // Second decision on the same id is always NotPending.
        prop_assert_eq!(
            queue.deny(req_id, OWNER, decide_at + 1),
            Err(DecideError::NotPending)
        );
        prop_assert!(queue.pending().is_empty());

        // Serde round-trip on SharedEditResolution.
        let res_encoded = match serde_json::to_string(&queue.resolutions()[0]) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "resolution serialize failed: {err}");
                return Ok(());
            }
        };
        let res_decoded: Result<SharedEditResolution, _> = serde_json::from_str(&res_encoded);
        prop_assert!(res_decoded.is_ok());
        if let Ok(parsed) = res_decoded {
            prop_assert_eq!(&parsed, &queue.resolutions()[0]);
        }
    }

    #[test]
    fn prop_surface_refusal_digests_threshold_and_since_filtering(
        refusal_count in 1_u64..12,
        skip_first in 0_u64..6,
    ) {
        let Some((registry, mut surfaces)) = setup_world() else {
            prop_assert!(false, "setup_world failed");
            return Ok(());
        };
        let archivist = actor_for(3, "archivist-editor");

        for i in 0..refusal_count {
            let at = T0 + 10 + i;
            let _ = surfaces.create_item(
                &registry,
                &archivist,
                BOARD,
                draft_item("blocked"),
                at,
            );
        }

        // Starter archivist-editor has digest_every_refusals == 5.
        let since = T0 + 10 + skip_first;
        let expected_in_window = refusal_count.saturating_sub(skip_first);
        let digests = surface_refusal_digests(surfaces.events(), &registry, since);

        if expected_in_window >= 5 {
            prop_assert_eq!(digests.len(), 1);
            let d = &digests[0];
            prop_assert_eq!(d.count, expected_in_window);
            prop_assert!(d.first_at <= d.last_at);
            prop_assert!(d.first_at >= since);
            prop_assert!(d.fix.is_some());
            let line = d.render();
            prop_assert!(line.contains("archivist-editor"));
            prop_assert!(line.contains("a role edit fixes it"));
        } else {
            prop_assert!(digests.is_empty());
        }
    }

    #[test]
    fn prop_surface_spend_and_charger_idempotence_and_attribution(
        participant_acts in 1_u64..6,
        approved_acts in 0_u64..4,
        budget_calls in 0_u64..10,
    ) {
        let Some((registry, mut surfaces)) = setup_world() else {
            prop_assert!(false, "setup_world failed");
            return Ok(());
        };
        let participant = actor_for(1, "participant");
        let archivist = actor_for(3, "archivist-editor");
        let mut queue = SharedEditQueue::new(600);
        let mut t = T0 + 1;

        for _ in 0..participant_acts {
            let res = surfaces.create_item(&registry, &participant, BOARD, draft_item("p"), t);
            prop_assert!(res.is_ok());
            t += 1;
        }

        for _ in 0..approved_acts {
            let op = SharedOp::Create {
                board: BOARD.to_owned(),
                draft: draft_item("a"),
            };
            prop_assert!(surfaces
                .create_item(&registry, &archivist, BOARD, draft_item("a"), t)
                .is_err());
            let req_id = match queue.offer(&surfaces, &registry, OWNER, &archivist, op, t) {
                Ok(id) => id,
                Err(err) => {
                    prop_assert!(false, "offer failed: {err:?}");
                    return Ok(());
                }
            };
            let approved = queue.approve(req_id, OWNER, &mut surfaces, &registry, t + 1);
            prop_assert!(matches!(approved, Ok(Ok(_))));
            t += 2;
        }

        let spend = SurfaceSpend::from_audit(
            surfaces.events(),
            queue.resolutions(),
            SURFACE_ACT_CHARGE,
        );
        let p_hex = agent_hex(1);
        let a_hex = agent_hex(3);

        prop_assert_eq!(spend.agent(&p_hex).tool_calls, participant_acts);
        prop_assert_eq!(spend.agent(&a_hex).tool_calls, approved_acts);
        prop_assert_eq!(spend.role("participant").tool_calls, participant_acts);
        prop_assert_eq!(spend.role("archivist-editor").tool_calls, approved_acts);
        prop_assert_eq!(
            spend.charged.len(),
            usize::try_from(participant_acts + approved_acts).unwrap_or(0)
        );

        // SpendCharger charges once per event and reports unpaid charges cleanly.
        let mut ledgers = BTreeMap::new();
        ledgers.insert(p_hex.clone(), open_ledger(1, WORLD, "participant", budget_calls));
        // Put archivist's ledger in a different world so its charges report "no_ledger".
        ledgers.insert(
            a_hex.clone(),
            open_ledger(3, OTHER_WORLD, "archivist-editor", 100),
        );

        let mut charger = SpendCharger::new();
        let unpaid = charger.charge(
            &surfaces,
            queue.resolutions(),
            &mut ledgers,
            SURFACE_ACT_CHARGE,
            t + 5,
        );
        prop_assert_eq!(charger.cursor(), surfaces.events().len());

        let expected_p_unpaid = participant_acts.saturating_sub(budget_calls);
        let p_unpaid = u64::try_from(unpaid.iter().filter(|u| u.agent == p_hex).count())
            .unwrap_or(0);
        let a_unpaid = u64::try_from(unpaid.iter().filter(|u| u.agent == a_hex).count())
            .unwrap_or(0);
        prop_assert_eq!(p_unpaid, expected_p_unpaid);
        prop_assert_eq!(a_unpaid, approved_acts);
        prop_assert!(unpaid
            .iter()
            .filter(|u| u.agent == a_hex)
            .all(|u| u.reason == "no_ledger"));

        // Second call with no new events is a strict no-op.
        let unpaid_second = charger.charge(
            &surfaces,
            queue.resolutions(),
            &mut ledgers,
            SURFACE_ACT_CHARGE,
            t + 6,
        );
        prop_assert!(unpaid_second.is_empty());
        prop_assert_eq!(charger.cursor(), surfaces.events().len());
    }

    #[test]
    fn prop_xmod_used_caps_and_shared_review_delta_coherence(
        used_mask in any::<u16>(),
        extra_expires in 0_u64..3,
    ) {
        let names = catalog_names();
        let used = subset_from_mask(&names, used_mask);
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main.init".to_owned());

        let caps = match UsedCaps::new(used, false, entry_points, false, BTreeSet::new()) {
            Ok(c) => c,
            Err(err) => {
                prop_assert!(false, "UsedCaps::new failed: {err:?}");
                return Ok(());
            }
        };
        let rec_a = caps.to_record_string("worlds/studio");
        let rec_b = caps.to_record_string("worlds/studio");
        prop_assert_eq!(rec_a, rec_b);

        let Some((registry, mut surfaces)) = setup_world() else {
            prop_assert!(false, "setup_world failed");
            return Ok(());
        };
        let archivist = actor_for(3, "archivist-editor");
        let mut queue = SharedEditQueue::new(30);
        let mut t = T0 + 10;

        for _ in 0..extra_expires {
            let op = SharedOp::Create {
                board: BOARD.to_owned(),
                draft: draft_item("expiring"),
            };
            prop_assert!(surfaces
                .create_item(&registry, &archivist, BOARD, draft_item("expiring"), t)
                .is_err());
            prop_assert!(queue
                .offer(&surfaces, &registry, OWNER, &archivist, op, t)
                .is_ok());
            t += 1;
        }
        let expired_ids = queue.expire(t + 100);
        prop_assert_eq!(
            u64::try_from(expired_ids.len()).unwrap_or(0),
            extra_expires
        );

        let delta = surface_delta(&surfaces, Some(T0), t + 100);
        let board_refused = delta
            .surfaces
            .get(&SurfaceId::Board(BOARD.to_owned()))
            .map_or(0, |d| d.refused);
        prop_assert_eq!(board_refused, extra_expires);

        let req_agents = requesting_agents(queue.resolutions());
        if extra_expires > 0 {
            prop_assert!(req_agents.contains(&agent_hex(3)));
            prop_assert_eq!(req_agents.len(), 1);
        } else {
            prop_assert!(req_agents.is_empty());
        }
    }
}
