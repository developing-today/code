//! Cross-module property-based tests for `creation_cap`, `fuel_budget`, and `specialization`.
//!
//! Run 52 (`20261224-085532z`), Refs #20785, Refs #4403.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, Namespace, ObjectKind, SourceEvent,
};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest,
};
use proptest::prelude::*;

fn arb_rights() -> impl Strategy<Value = CreationRights> {
    prop_oneof![
        Just(CreationRights::OBJECTS),
        Just(CreationRights::LINKS),
        Just(CreationRights::ALL),
    ]
}

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_spec_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::RawHttpHeaders),
        Just(SpecializationKind::HttpCookies),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::KittyKeyboard),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::GeminiClientCert),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

proptest! {
    #[test]
    fn prop_creation_cap_attenuation_monotone_and_ledger_quota_conservation(
        quota in 1u64..=12u64,
        narrow_quota in 0u64..=12u64,
        expires_at in 100u64..=10_000u64,
        narrow_expires in 50u64..=10_000u64,
        rights in arb_rights(),
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("world.garden").expect("valid namespace");
        let k_note = ObjectKind::new("note").expect("valid kind");
        let k_edge = ObjectKind::new("edge").expect("valid kind");
        let mut kinds = BTreeSet::new();
        kinds.insert(k_note.clone());
        kinds.insert(k_edge.clone());

        let cap = CreationCap::issue(CreationGrant {
            holder: "app-producer".to_owned(),
            namespace: ns.clone(),
            kinds,
            rights,
            quota,
            expires_at,
            nonce,
        })
        .expect("valid grant issues");

        // Widening quota or expiry must be refused.
        let wide_quota = Attenuation {
            quota: Some(quota.saturating_add(1)),
            ..Attenuation::default()
        };
        prop_assert!(cap.attenuate(&wide_quota).is_err());

        let wide_exp = Attenuation {
            expires_at: Some(expires_at.saturating_add(1)),
            ..Attenuation::default()
        };
        prop_assert!(cap.attenuate(&wide_exp).is_err());

        // Strict narrowing succeeds.
        let eff_quota = narrow_quota.min(quota);
        let eff_exp = narrow_expires.min(expires_at);
        let narrowed = cap
            .attenuate(&Attenuation {
                kinds: Some(BTreeSet::from([k_note.clone()])),
                rights: Some(rights),
                quota: Some(eff_quota),
                expires_at: Some(eff_exp),
            })
            .expect("valid narrowing succeeds");

        prop_assert_eq!(narrowed.grant, cap.grant);
        prop_assert_eq!(narrowed.quota, eff_quota);
        prop_assert_eq!(narrowed.expires_at, eff_exp);

        // Authorizing through CreationLedger enforces quota and emits deterministic provenance.
        let act = if rights.contains(CreationRights::OBJECTS) {
            CreationAct::Object
        } else {
            CreationAct::Link
        };
        let req = CreationRequest {
            namespace: ns,
            kind: k_note,
            act,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "msg-1".to_owned(),
            },
        };
        let mut ledger = CreationLedger::new();
        let now = eff_exp.saturating_sub(1);
        for step in 0..eff_quota {
            let prov = ledger
                .authorize(&narrowed, &req, now)
                .expect("within quota authorizes");
            prop_assert_eq!(prov.digest(), prov.digest());
            prop_assert_eq!(ledger.used(&narrowed.grant), step + 1);
        }
        // Next request exceeds quota and records an exhaustion event.
        let denied = ledger.authorize(&narrowed, &req, now);
        prop_assert!(matches!(denied, Err(CreationDenial::QuotaExhausted { .. })), "expected Err");
        prop_assert_eq!(ledger.used(&narrowed.grant), eff_quota);
        prop_assert!(!ledger.exhaustion_events().is_empty());
    }

    #[test]
    fn prop_fuel_ledger_split_reserve_settle_conservation(
        issued in 100u64..=10_000u64,
        split_amt in 1u64..=100u64,
        max_guest in 0u64..=40u64,
        max_host in 0u64..=40u64,
        raw_trap in 0u64..=40u64,
        raw_used_guest in 0u64..=40u64,
        raw_used_host in 0u64..=40u64,
        outcome in arb_outcome(),
    ) {
        let split_clamped = split_amt.min(issued);
        let mut ledger = FuelLedger::new();
        let effects = BTreeSet::from(["world.records".to_owned(), "chat.write".to_owned()]);
        let root_grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: None,
            effect_classes: effects.clone(),
            expires_at_ms: 100_000,
            revoked: false,
        };
        ledger.issue(root_grant, issued).expect("root issue succeeds");

        let child_grant = BudgetGrant {
            grant_id: "g-child".to_owned(),
            parent: Some("g-root".to_owned()),
            payer: "acct-1".to_owned(),
            executor: Some("exec-a".to_owned()),
            effect_classes: BTreeSet::from(["world.records".to_owned()]),
            expires_at_ms: 50_000,
            revoked: false,
        };
        ledger
            .split(child_grant, split_clamped, 1_000)
            .expect("valid child split succeeds");

        let rb = ledger.balance("g-root").expect("root exists");
        let cb = ledger.balance("g-child").expect("child exists");
        prop_assert_eq!(rb.available + cb.available, issued);

        let reserve_total = max_guest + max_host;
        if reserve_total <= cb.available {
            let trap_guest_charge = raw_trap.min(max_guest);
            let quote = FuelQuote {
                quote_id: "q-1".to_owned(),
                app_digest: "deadbeef".to_owned(),
                executor: "exec-a".to_owned(),
                payer: "acct-1".to_owned(),
                effect_classes: BTreeSet::from(["world.records".to_owned()]),
                max_guest_units: max_guest,
                max_host_units: max_host,
                trap_guest_charge,
                schedule_version: 1,
                expires_at_ms: 40_000,
            };
            ledger
                .reserve("inv-1", "g-child", &quote, 2_000)
                .expect("reserve succeeds");
            // Idempotent replay of identical reserve succeeds without double-reserving.
            ledger
                .reserve("inv-1", "g-child", &quote, 2_000)
                .expect("idempotent reserve succeeds");

            let cb_mid = ledger.balance("g-child").expect("child exists");
            prop_assert_eq!(cb_mid.available + cb_mid.reserved + cb_mid.consumed, split_clamped);
            prop_assert_eq!(cb_mid.reserved, reserve_total);

            let measurement = Measurement {
                outcome,
                guest_units: raw_used_guest.min(max_guest),
                host_units: raw_used_host.min(max_host),
                effect_receipts: vec!["rcpt-1".to_owned()],
            };
            let receipt1 = ledger
                .settle("inv-1", &measurement)
                .expect("settle succeeds");
            let receipt2 = ledger
                .settle("inv-1", &measurement)
                .expect("idempotent settle succeeds");
            prop_assert_eq!(&receipt1, &receipt2);
            prop_assert_eq!(
                receipt1.debited_guest + receipt1.debited_host + receipt1.released,
                reserve_total
            );

            let cb_after = ledger.balance("g-child").expect("child exists");
            prop_assert_eq!(cb_after.reserved, 0);
            prop_assert_eq!(cb_after.available + cb_after.consumed, split_clamped);
            prop_assert_eq!(rb.available + cb_after.available + cb_after.consumed, issued);
        }
    }

    #[test]
    fn prop_fuel_ledger_revocation_blocks_new_reserves(
        issued in 10u64..=1_000u64,
        guest_units in 1u64..=10u64,
    ) {
        let mut ledger = FuelLedger::new();
        let grant = BudgetGrant {
            grant_id: "g-rev".to_owned(),
            parent: None,
            payer: "acct-2".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["chat.write".to_owned()]),
            expires_at_ms: 90_000,
            revoked: false,
        };
        ledger.issue(grant, issued).expect("issue succeeds");
        ledger.revoke("g-rev").expect("revoke succeeds");

        let quote = FuelQuote {
            quote_id: "q-rev".to_owned(),
            app_digest: "cafebabe".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-2".to_owned(),
            effect_classes: BTreeSet::from(["chat.write".to_owned()]),
            max_guest_units: guest_units,
            max_host_units: 0,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: 80_000,
        };
        let err = ledger.reserve("inv-rev", "g-rev", &quote, 1_000);
        prop_assert!(matches!(err, Err(BudgetRefusal::Revoked(_))));
        let bal = ledger.balance("g-rev").expect("grant still tracked");
        prop_assert_eq!(bal.available, issued);
        prop_assert_eq!(bal.reserved, 0);
    }

    #[test]
    fn prop_specialization_manifest_canonical_digest_permutation_invariant(
        specs in prop::collection::vec((arb_spec_kind(), arb_severity(), any::<bool>()), 1..=6),
        mode in prop_oneof![
            Just(EquivalenceMode::IdenticalRules),
            Just(EquivalenceMode::PlatformDivergent),
        ],
    ) {
        let entries: Vec<SpecializationEntry> = specs
            .into_iter()
            .enumerate()
            .map(|(i, (kind, divergence, affects))| {
                prop_assert_eq!(
                    divergence.requires_blocking_interstitial(),
                    divergence == DivergenceSeverity::RulesDivergent
                );
                prop_assert!(divergence.ordinal() <= 3);
                Ok(SpecializationEntry {
                    id: format!("spec-{i:02}"),
                    platform: if i % 2 == 0 {
                        "roc-web-wasm".to_owned()
                    } else {
                        "roc-cli-terminal".to_owned()
                    },
                    kind,
                    divergence,
                    summary: format!("Summary for spec {i}"),
                    affects_other_platforms: affects,
                    other_platform_behavior: "Fallback portable behavior".to_owned(),
                    requires_capabilities: Vec::new(),
                    params: BTreeMap::new(),
                })
            })
            .collect::<Result<Vec<_>, TestCaseError>>()?;

        let mut reversed = entries.clone();
        reversed.reverse();

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries,
        };
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: mode,
            entries: reversed,
        };

        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());
        prop_assert_eq!(m1.digest_hex().len(), 64);
    }

    #[test]
    fn prop_xmod_creation_fuel_specialization_combined_gate(
        cap_quota in 0u64..=3u64,
        fuel_avail in 0u64..=50u64,
        fuel_needed in 1u64..=50u64,
        severity in arb_severity(),
    ) {
        let ns = Namespace::new("world.sandbox").expect("valid namespace");
        let kind = ObjectKind::new("tile").expect("valid kind");
        let cap = CreationCap::issue(CreationGrant {
            holder: "app-xmod".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind.clone()]),
            rights: CreationRights::OBJECTS,
            quota: cap_quota,
            expires_at: 10_000,
            nonce: 7,
        })
        .expect("cap issues");

        let mut c_ledger = CreationLedger::new();
        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Fetch {
                url: "https://example.invalid/feed".to_owned(),
                capture: [1u8; 32],
            },
        };
        let cap_ok = c_ledger.authorize(&cap, &req, 500).is_ok();

        let mut f_ledger = FuelLedger::new();
        f_ledger
            .issue(
                BudgetGrant {
                    grant_id: "g-xmod".to_owned(),
                    parent: None,
                    payer: "acct-x".to_owned(),
                    executor: Some("exec-x".to_owned()),
                    effect_classes: BTreeSet::from(["world.records".to_owned()]),
                    expires_at_ms: 10_000,
                    revoked: false,
                },
                fuel_avail,
            )
            .expect("fuel issues");
        let quote = FuelQuote {
            quote_id: "q-xmod".to_owned(),
            app_digest: "01234567".to_owned(),
            executor: "exec-x".to_owned(),
            payer: "acct-x".to_owned(),
            effect_classes: BTreeSet::from(["world.records".to_owned()]),
            max_guest_units: fuel_needed,
            max_host_units: 0,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };
        let fuel_ok = f_ledger.reserve("inv-x", "g-xmod", &quote, 500).is_ok();
        let spec_unblocked = !severity.requires_blocking_interstitial();

        let combined_ok = cap_ok && fuel_ok && spec_unblocked;
        let expected_ok =
            cap_quota >= 1 && fuel_avail >= fuel_needed && severity != DivergenceSeverity::RulesDivergent;
        prop_assert_eq!(combined_ok, expected_ok);
    }
}
