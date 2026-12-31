//! Cross-module property-based tests for `cap_baseline`, `cap_agreement`,
//! and `world_manifest` (`Refs #20785`, `Refs #4403`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    SessionCapabilityAgreement, SilentNarrowingPolicy, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_baseline::{
    BaselineHistoryKind, BaselineStore, CapBaseline, ConnectVerdict, evaluate_connect,
};
use id_caps::cap_class::CAP_CLASS_TABLE_VERSION;
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, evaluate_requirements,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_manifest::{WorldManifest, WorldState, apply, plan, round_trip};
use proptest::prelude::*;

const CLASS_POOL: &[&str] = &[
    "read_world",
    "write_world",
    "network_outbound",
    "local_storage",
    "audio_input",
];

fn subset_from_mask(pool: &[&str], mask: u8) -> BTreeSet<String> {
    pool.iter()
        .enumerate()
        .filter(|(i, _)| (mask & (1_u8 << i)) != 0)
        .map(|(_, s)| (*s).to_owned())
        .collect()
}

fn make_agreement_for_caps(
    world_id: &str,
    release_digest: &str,
    caps: &[&str],
    seq: u64,
) -> SessionCapabilityAgreement {
    let exprs: Vec<CapExpr> = caps.iter().map(|c| CapExpr::atom(*c)).collect();
    let doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(exprs),
        optional: Vec::new(),
    };
    let offers = CapOfferSet::from_names(caps.iter().copied());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest,
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    SessionCapabilityAgreement::from_outcome(
        world_id,
        release_digest,
        "terminal-audit",
        &outcome,
        vec!["spec-z".to_owned(), "spec-a".to_owned()],
        Some([5_u8; 32]),
        seq,
    )
    .expect("satisfied agreement constructs")
}

proptest! {
    #[test]
    fn prop_cap_baseline_narrow_accept_revoke_and_key_integrity(
        world_id in "[a-z][a-z0-9-]{2,12}",
        base_mask in 1_u8..=31_u8,
        next_mask in 0_u8..=31_u8,
        deny_mask in 0_u8..=31_u8,
    ) {
        let base_set = subset_from_mask(CLASS_POOL, base_mask);
        let next_set = subset_from_mask(CLASS_POOL, next_mask);
        let denied_owned = subset_from_mask(CLASS_POOL, deny_mask);
        let denied_refs: BTreeSet<&str> = denied_owned.iter().map(String::as_str).collect();

        let mut baseline = CapBaseline::establish(
            &world_id,
            "rel-1",
            base_set.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T11:09:53Z",
        );
        prop_assert!(baseline.key_is_current());
        prop_assert_eq!(baseline.history.len(), 1);

        // narrow() succeeds iff next_set is a strict subset of base_set.
        let is_strict_subset = next_set.is_subset(&base_set) && next_set != base_set;
        let narrowed = baseline.narrow(
            "rel-2",
            next_set.clone(),
            CAP_CLASS_TABLE_VERSION,
            "2026-12-24T11:10:00Z",
        );
        prop_assert_eq!(narrowed, is_strict_subset);
        prop_assert!(baseline.key_is_current());

        // accept_minus_denied excludes every denied class from the resulting baseline.
        baseline.accept_minus_denied(
            "rel-3",
            base_set.clone(),
            &denied_refs,
            CAP_CLASS_TABLE_VERSION,
            "2026-12-24T11:11:00Z",
        );
        prop_assert!(baseline.key_is_current());
        for d in &denied_refs {
            prop_assert!(!baseline.message_set().contains(d));
        }

        // Revoking any present class removes it and returns true; revoking again returns false.
        if let Some(first) = baseline.message_set.first().cloned() {
            prop_assert!(baseline.revoke_class(&first, "2026-12-24T11:12:00Z"));
            prop_assert!(!baseline.message_set().contains(first.as_str()));
            prop_assert!(!baseline.revoke_class(&first, "2026-12-24T11:12:01Z"));
            prop_assert!(baseline.key_is_current());
        }
    }

    #[test]
    fn prop_evaluate_connect_short_circuit_proceed_and_fail_closed(
        base_mask in 1_u8..=31_u8,
        new_mask in 0_u8..=31_u8,
    ) {
        let base_set = subset_from_mask(CLASS_POOL, base_mask);
        let new_set = subset_from_mask(CLASS_POOL, new_mask);
        let new_refs: BTreeSet<&str> = new_set.iter().map(String::as_str).collect();

        // No baseline + computable set -> FirstConnect; uncomputable -> Hold.
        prop_assert!(matches!(
            evaluate_connect(None, "rel-1", Some(&new_refs)),
            ConnectVerdict::FirstConnect { .. }
        ), "expected FirstConnect");
        prop_assert!(matches!(
            evaluate_connect(None, "rel-1", None),
            ConnectVerdict::Hold(_)
        ));

        let baseline = CapBaseline::establish(
            "world-connect",
            "rel-1",
            base_set.clone(),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Pin,
            "2026-12-24T11:09:53Z",
        );

        // Same release + current table short-circuits even when message_set is None.
        prop_assert_eq!(
            evaluate_connect(Some(&baseline), "rel-1", None),
            ConnectVerdict::SameReleaseAndTable
        );

        // New release + None fails closed to Hold.
        prop_assert!(matches!(
            evaluate_connect(Some(&baseline), "rel-2", None),
            ConnectVerdict::Hold(_)
        ));

        // New release + computable set: covered -> Proceed, uncovered -> Hold.
        let verdict = evaluate_connect(Some(&baseline), "rel-2", Some(&new_refs));
        if new_set.is_subset(&base_set) {
            let expected_narrowed = new_set != base_set;
            prop_assert!(matches!(
                verdict,
                ConnectVerdict::Proceed { narrowed, .. } if narrowed == expected_narrowed
            ), "expected Proceed");
        } else {
            prop_assert!(matches!(verdict, ConnectVerdict::Hold(diff) if diff.triggers()));
        }
    }

    #[test]
    fn prop_session_agreement_integrity_peer_match_and_diff_symmetry(
        world_id in "[a-z][a-z0-9-]{2,12}",
        seq in 1_u64..100_000_u64,
        include_chat in any::<bool>(),
    ) {
        let mut caps = vec!["world.info", "records.read"];
        if include_chat {
            caps.push("chat.say");
        }
        let a1 = make_agreement_for_caps(&world_id, "sha256:rel-1", &caps, seq);
        let a2 = make_agreement_for_caps(&world_id, "sha256:rel-1", &caps, seq);

        prop_assert_eq!(a1.verify_integrity(), Ok(()));
        prop_assert_eq!(a1.matches_peer(&a2), Ok(()));
        prop_assert_eq!(a1.canonical_bytes(), a2.canonical_bytes());
        prop_assert_eq!(a1.compute_hash(), a2.compute_hash());

        let diff = diff_agreements(&a1, &a2, None);
        prop_assert!(diff.is_equivalent());
        prop_assert!(!diff.has_widening());
        prop_assert!(!diff.has_narrowing());

        let policy = SilentNarrowingPolicy::default();
        let decision = evaluate_approval_policy(
            &a1,
            &a2,
            None,
            None,
            Some(&PROVIDER_REGISTRY),
            &policy,
        );
        prop_assert!(decision.is_auto_approved());
    }

    #[test]
    fn prop_world_manifest_toml_roundtrip_and_plan_apply_idempotence(
        seed in any::<u64>(),
        grant_mask in 0_u8..=7_u8,
        sched_ms in 1_000_u64..10_000_000_u64,
    ) {
        let pool = ["chat.say", "records.read", "world.info"];
        let grants: Vec<String> = pool
            .iter()
            .enumerate()
            .filter(|(i, _)| (grant_mask & (1_u8 << i)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();
        let ceiling: Vec<String> = pool.iter().map(|c| (*c).to_owned()).collect();
        let mut schedules = BTreeMap::new();
        schedules.insert("heartbeat".to_owned(), sched_ms);

        let manifest = WorldManifest {
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let rt = round_trip(&manifest).expect("manifest TOML round-trips");
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let applied = apply(&steps, &mut state).expect("planned steps apply cleanly");
        prop_assert_eq!(applied, steps.len());

        // Second plan against reconciled state must be a no-op.
        let second_plan = plan(&manifest, &state);
        prop_assert!(second_plan.is_empty());
    }

    #[test]
    fn prop_xmod_manifest_grants_agreement_disclosure_and_baseline_store(
        world_id in "[a-z][a-z0-9-]{2,10}",
        seq in 1_u64..10_000_u64,
        include_chat in any::<bool>(),
    ) {
        let mut grant_names = vec!["world.info", "records.read"];
        if include_chat {
            grant_names.push("chat.say");
        }
        let manifest = WorldManifest {
            grants: Some(grant_names.iter().map(|s| (*s).to_owned()).collect()),
            ceiling: Some(vec![
                "chat.say".to_owned(),
                "records.read".to_owned(),
                "world.info".to_owned(),
            ]),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let _ = apply(&steps, &mut state).expect("manifest applies");

        let applied_refs: Vec<&str> = state.grants.iter().map(String::as_str).collect();
        let agreement_v1 = make_agreement_for_caps(&world_id, "sha256:rel-v1", &applied_refs, seq);
        let msg_v1: BTreeSet<String> = agreement_v1
            .disclosure_message_set(&PROVIDER_REGISTRY)
            .into_iter()
            .map(str::to_owned)
            .collect();

        // First connect with no stored baseline yields FirstConnect.
        prop_assert!(matches!(
            agreement_v1.evaluate_against_baseline(None, &PROVIDER_REGISTRY),
            ConnectVerdict::FirstConnect { .. }
        ), "expected FirstConnect");

        let mut store = BaselineStore::new();
        store.insert(CapBaseline::establish(
            &world_id,
            "sha256:rel-v1",
            msg_v1,
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-24T11:09:53Z",
        ));

        let stored = store.get(&world_id).expect("stored baseline exists");
        prop_assert_eq!(
            agreement_v1.evaluate_against_baseline(Some(stored), &PROVIDER_REGISTRY),
            ConnectVerdict::SameReleaseAndTable
        );

        // Reconnecting on a new release with identical or narrower grants proceeds without Hold.
        let agreement_v2 = make_agreement_for_caps(&world_id, "sha256:rel-v2", &["world.info"], seq + 1);
        let verdict_v2 = agreement_v2.evaluate_against_baseline(Some(stored), &PROVIDER_REGISTRY);
        prop_assert!(matches!(verdict_v2, ConnectVerdict::Proceed { .. }), "expected Proceed");
    }
}
