#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for [`id_caps::session_synth::wire_serde`],
//! [`id_caps::creation_cap`], and [`id_caps::account_quota`].
//!
//! Run 85 (`195220z`) additive producer batch (`Refs #20785`, `Refs #4403`).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget, FuelRateRefusal};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, OptionalClause, ParamVal,
};
use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    Namespace, ObjectKind, SourceEvent,
};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::session_synth::wire_serde::{
    CapExprToml, CapOfferSetWire, CapRequirementsToml, ContractVersionWire, PlatformDeclarationWire,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-z0-9._/-]{0,16}".prop_map(ParamVal::Str),
        any::<i64>().prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-z0-9_-]{1,8}", 0..4).prop_map(ParamVal::StrList),
    ]
}

fn arb_atom_expr() -> impl Strategy<Value = CapExpr> {
    (
        arb_ident(),
        prop::collection::btree_map("[a-z][a-z0-9_]{0,8}", arb_param_val(), 0..3),
    )
        .prop_map(|(cap, params)| CapExpr::Atom { cap, params })
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    prop_oneof![
        arb_atom_expr(),
        prop::collection::vec(arb_atom_expr(), 1..4).prop_map(CapExpr::AllOf),
        prop::collection::vec(arb_atom_expr(), 1..4).prop_map(CapExpr::AnyOf),
        prop::collection::vec(arb_atom_expr(), 1..4).prop_map(CapExpr::Prefer),
    ]
}

fn arb_valid_namespace() -> impl Strategy<Value = Namespace> {
    prop::collection::vec("[A-Za-z0-9._:-]{1,10}", 1..4)
        .prop_map(|segs| segs.join("/"))
        .prop_filter_map("valid namespace", |s| Namespace::new(&s).ok())
}

fn arb_valid_kind() -> impl Strategy<Value = ObjectKind> {
    "[a-z][a-z0-9._-]{0,12}".prop_filter_map("valid object kind", |s| ObjectKind::new(&s).ok())
}

fn arb_nonzero_rights() -> impl Strategy<Value = CreationRights> {
    prop_oneof![
        Just(CreationRights::OBJECTS),
        Just(CreationRights::LINKS),
        Just(CreationRights::ALL),
    ]
}

fn arb_source_event() -> impl Strategy<Value = SourceEvent> {
    prop_oneof![
        ("[a-z]{3,8}://[a-z0-9.-]{3,16}", any::<[u8; 32]>())
            .prop_map(|(url, capture)| SourceEvent::Fetch { url, capture }),
        (arb_ident(), arb_ident()).prop_map(|(network, message_id)| SourceEvent::Bridge {
            network,
            message_id
        }),
    ]
}

proptest! {
    #[test]
    fn prop_wire_serde_cap_expr_and_requirements_json_roundtrip(
        required in arb_cap_expr(),
        opt_expr in arb_cap_expr(),
        opt_id in arb_ident(),
        degrade_note in prop::option::of("[a-zA-Z0-9 _.-]{1,24}"),
    ) {
        let wire_expr = CapExprToml::from_cap_expr(&required);
        prop_assert_eq!(wire_expr.to_cap_expr(), Ok(required.clone()));

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional: vec![OptionalClause {
                id: opt_id,
                expr: opt_expr,
                degrade_note,
            }],
        };
        let wire_doc = CapRequirementsToml::from_requirements_doc(&doc);
        let json_str = serde_json::to_string(&wire_doc).unwrap();
        let parsed: CapRequirementsToml = serde_json::from_str(&json_str).unwrap();
        prop_assert_eq!(parsed.to_requirements_doc(), Ok(doc));

        // Unknown field is rejected by #[serde(deny_unknown_fields)].
        let mut val: serde_json::Value = serde_json::from_str(&json_str).unwrap();
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<CapRequirementsToml>(val).is_err());

        // Malformed CapExprToml combinations are rejected.
        let both = CapExprToml {
            cap: Some("world.info".to_owned()),
            params: None,
            op: Some("all_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(both.to_cap_expr().is_err());

        let neither = CapExprToml {
            cap: None,
            params: None,
            op: None,
            items: None,
        };
        prop_assert!(neither.to_cap_expr().is_err());

        let unknown_op = CapExprToml {
            cap: None,
            params: None,
            op: Some("xor_of".to_owned()),
            items: Some(Vec::new()),
        };
        prop_assert!(unknown_op.to_cap_expr().is_err());
    }

    #[test]
    fn prop_wire_serde_platform_declaration_and_hex_validation(
        seed in any::<[u8; 32]>(),
        epoch in 1_u64..100_000,
        issued_at in 1_u64..2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let decl = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            issued_at,
        );
        let wire = PlatformDeclarationWire::from_declaration(&decl);
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded_wire: PlatformDeclarationWire = serde_json::from_str(&encoded).unwrap();
        let roundtripped = decoded_wire.to_declaration();
        prop_assert_eq!(roundtripped.as_ref(), Ok(&decl));
        if let Ok(rt) = roundtripped {
            prop_assert_eq!(rt.digest(), decl.digest());
        }

        // Malformed hex identity fails cleanly.
        let mut bad_hex = decoded_wire;
        bad_hex.identity_hex = "zzzz".to_owned();
        prop_assert!(bad_hex.to_declaration().is_err());
    }

    #[test]
    fn prop_wire_serde_offer_set_and_contract_version_roundtrip(
        caps in prop::collection::btree_map(
            arb_ident(),
            prop::collection::btree_map("[a-z][a-z0-9_]{0,8}", arb_param_val(), 0..3),
            0..4,
        ),
        major in any::<u32>(),
        minor in any::<u32>(),
    ) {
        let offer = CapOfferSet { caps };
        let wire = CapOfferSetWire::from_offer_set(&offer);
        let encoded = serde_json::to_string(&wire).unwrap();
        let decoded: CapOfferSetWire = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded.to_offer_set(), offer);

        let version = ContractVersion { major, minor };
        let v_wire = ContractVersionWire::from(version);
        let v_json = serde_json::to_string(&v_wire).unwrap();
        let v_decoded: ContractVersionWire = serde_json::from_str(&v_json).unwrap();
        prop_assert_eq!(ContractVersion::from(v_decoded), version);
    }

    #[test]
    fn prop_creation_cap_namespace_and_object_kind_validation(raw in ".*") {
        let expected_ns_ok = !raw.is_empty()
            && raw.len() <= MAX_NAMESPACE_LEN
            && raw
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':'))
            && !raw.split('/').any(str::is_empty);
        let ns_res = Namespace::new(&raw);
        prop_assert_eq!(ns_res.is_ok(), expected_ns_ok);
        if let Ok(ns) = ns_res {
            let j = serde_json::to_string(&ns).unwrap();
            let rt: Result<Namespace, _> = serde_json::from_str(&j);
            prop_assert_eq!(rt.ok(), Some(ns));
        }

        let expected_kind_ok = !raw.is_empty()
            && raw.len() <= MAX_KIND_LEN
            && raw
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
        let kind_res = ObjectKind::new(&raw);
        prop_assert_eq!(kind_res.is_ok(), expected_kind_ok);
        if let Ok(kind) = kind_res {
            let j = serde_json::to_string(&kind).unwrap();
            let rt: Result<ObjectKind, _> = serde_json::from_str(&j);
            prop_assert_eq!(rt.ok(), Some(kind));
        }
    }

    #[test]
    fn prop_creation_cap_issue_nonce_and_attenuation_monotonicity(
        holder in arb_ident(),
        namespace in arb_valid_namespace(),
        kind_a in arb_valid_kind(),
        kind_b in arb_valid_kind(),
        extra_kind in arb_valid_kind(),
        quota in 1_u64..10_000,
        expires_at in 100_u64..100_000,
        nonce_a in any::<u64>(),
        nonce_b in any::<u64>(),
    ) {
        prop_assume!(nonce_a != nonce_b);
        prop_assume!(extra_kind != kind_a && extra_kind != kind_b);

        let mut kinds = BTreeSet::new();
        kinds.insert(kind_a.clone());
        kinds.insert(kind_b);

        // Invalid issuances refused.
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::new(),
                namespace: namespace.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::EmptyHolder)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: holder.clone(),
                namespace: namespace.clone(),
                kinds: BTreeSet::new(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::NoKinds)
        );
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: holder.clone(),
                namespace: namespace.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::NONE,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::NoRights)
        );

        let cap_a = CreationCap::issue(CreationGrant {
            holder: holder.clone(),
            namespace: namespace.clone(),
            kinds: kinds.clone(),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce: nonce_a,
        })
        .unwrap();
        let cap_b = CreationCap::issue(CreationGrant {
            holder,
            namespace,
            kinds,
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce: nonce_b,
        })
        .unwrap();
        prop_assert_ne!(cap_a.grant, cap_b.grant);

        // Valid narrowing preserves grant, holder, and namespace.
        let mut narrow_kinds = BTreeSet::new();
        narrow_kinds.insert(kind_a);
        let child = cap_a
            .attenuate(&Attenuation {
                kinds: Some(narrow_kinds),
                rights: Some(CreationRights::OBJECTS),
                quota: Some(quota / 2),
                expires_at: Some(expires_at - 1),
            })
            .unwrap();
        prop_assert_eq!(child.grant, cap_a.grant);
        prop_assert_eq!(&child.holder, &cap_a.holder);
        prop_assert_eq!(&child.namespace, &cap_a.namespace);

        // Widening attempts are refused.
        prop_assert_eq!(
            child.attenuate(&Attenuation {
                quota: Some(child.quota.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LargerQuota {
                held: child.quota,
                requested: child.quota.saturating_add(1),
            })
        );
        prop_assert_eq!(
            child.attenuate(&Attenuation {
                expires_at: Some(child.expires_at.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LaterExpiry {
                held: child.expires_at,
                requested: child.expires_at.saturating_add(1),
            })
        );
        prop_assert_eq!(
            child.attenuate(&Attenuation {
                rights: Some(CreationRights::LINKS),
                ..Attenuation::default()
            }),
            Err(AttenuateError::RightsNotHeld {
                held: CreationRights::OBJECTS,
                requested: CreationRights::LINKS,
            })
        );
        let mut bad_kinds = BTreeSet::new();
        bad_kinds.insert(extra_kind.clone());
        prop_assert_eq!(
            child.attenuate(&Attenuation {
                kinds: Some(bad_kinds),
                ..Attenuation::default()
            }),
            Err(AttenuateError::KindNotHeld(extra_kind))
        );
    }

    #[test]
    fn prop_creation_ledger_shared_grant_quota_and_exhaustion_once(
        holder in arb_ident(),
        namespace in arb_valid_namespace(),
        kind in arb_valid_kind(),
        parent_quota in 1_u64..=8,
        child_quota_raw in 1_u64..=8,
        now in 1_u64..10_000,
        source in arb_source_event(),
    ) {
        let child_quota = child_quota_raw.min(parent_quota);
        let mut kinds = BTreeSet::new();
        kinds.insert(kind.clone());
        let parent = CreationCap::issue(CreationGrant {
            holder,
            namespace: namespace.clone(),
            kinds,
            rights: CreationRights::ALL,
            quota: parent_quota,
            expires_at: now.saturating_add(1_000),
            nonce: 42,
        })
        .unwrap();
        let child = parent
            .attenuate(&Attenuation {
                quota: Some(child_quota),
                ..Attenuation::default()
            })
            .unwrap();

        let req = CreationRequest {
            namespace,
            kind,
            act: CreationAct::Object,
            source,
        };
        let mut ledger = CreationLedger::new();
        let mut digests = BTreeSet::new();

        for seq in 1..=child_quota {
            let prov = ledger.authorize(&child, &req, now).unwrap();
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(prov.grant, parent.grant);
            prop_assert!(digests.insert(prov.digest()));
        }
        // Child is now exhausted.
        prop_assert!(matches!(
            ledger.authorize(&child, &req, now),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        // Repeated exhaustion on the same grant records at most one journal event.
        prop_assert!(matches!(
            ledger.authorize(&child, &req, now),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
        prop_assert_eq!(ledger.used(&parent.grant), child_quota);

        // Parent can only consume the remaining (parent_quota - child_quota) units.
        for seq in (child_quota + 1)..=parent_quota {
            let prov = ledger.authorize(&parent, &req, now).unwrap();
            prop_assert_eq!(prov.sequence, seq);
        }
        prop_assert!(matches!(
            ledger.authorize(&parent, &req, now),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        prop_assert_eq!(ledger.used(&parent.grant), parent_quota);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }

    #[test]
    fn prop_creation_ledger_denial_precedence(
        holder in arb_ident(),
        ns_held in arb_valid_namespace(),
        ns_other in arb_valid_namespace(),
        kind_held in arb_valid_kind(),
        kind_other in arb_valid_kind(),
        expires_at in 100_u64..10_000,
        source in arb_source_event(),
    ) {
        prop_assume!(ns_held != ns_other);
        prop_assume!(kind_held != kind_other);

        let mut kinds = BTreeSet::new();
        kinds.insert(kind_held.clone());
        let cap = CreationCap::issue(CreationGrant {
            holder,
            namespace: ns_held.clone(),
            kinds,
            rights: CreationRights::OBJECTS,
            quota: 0,
            expires_at,
            nonce: 7,
        })
        .unwrap();

        let mut ledger = CreationLedger::new();
        let bad_req = CreationRequest {
            namespace: ns_other.clone(),
            kind: kind_other.clone(),
            act: CreationAct::Link,
            source: source.clone(),
        };

        // 1. Expired takes precedence over all other failures.
        prop_assert!(matches!(
            ledger.authorize(&cap, &bad_req, expires_at),
            Err(CreationDenial::Expired { .. })
        ), "expected CreationDenial::Expired");
        // 2. WrongNamespace next.
        prop_assert!(matches!(
            ledger.authorize(&cap, &bad_req, expires_at - 1),
            Err(CreationDenial::WrongNamespace { .. })
        ), "expected CreationDenial::WrongNamespace");
        // 3. KindNotGranted next.
        let req_bad_kind = CreationRequest {
            namespace: ns_held.clone(),
            kind: kind_other,
            act: CreationAct::Link,
            source: source.clone(),
        };
        prop_assert!(matches!(
            ledger.authorize(&cap, &req_bad_kind, expires_at - 1),
            Err(CreationDenial::KindNotGranted(_))
        ));
        // 4. ActNotGranted next.
        let req_bad_act = CreationRequest {
            namespace: ns_held.clone(),
            kind: kind_held.clone(),
            act: CreationAct::Link,
            source: source.clone(),
        };
        prop_assert!(matches!(
            ledger.authorize(&cap, &req_bad_act, expires_at - 1),
            Err(CreationDenial::ActNotGranted(CreationAct::Link))
        ));
        // 5. QuotaExhausted last (quota == 0).
        let req_ok = CreationRequest {
            namespace: ns_held,
            kind: kind_held,
            act: CreationAct::Object,
            source,
        };
        prop_assert!(matches!(
            ledger.authorize(&cap, &req_ok, expires_at - 1),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        prop_assert_eq!(ledger.used(&cap.grant), 0);
    }

    #[test]
    fn prop_account_quotas_validation_and_fuel_refusal_math(
        max_worlds in 0_u32..4,
        max_storage_bytes in 0_u64..4,
        max_fuel_per_second in 0_u64..4,
        limit in 1_u64..100_000,
        charged_raw in 0_u64..100_000,
        requested in 0_u64..200_000,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);

        let charged = charged_raw.min(limit);
        let refusal = FuelRateRefusal {
            limit_per_second: limit,
            charged_in_window: charged,
            requested_fuel: requested,
        };
        prop_assert_eq!(refusal.remaining_in_window(), limit - charged);
        prop_assert_eq!(refusal.deficit(), requested.saturating_sub(limit - charged));
        prop_assert_eq!(refusal.exceeds_limit_alone(), requested > limit);
    }

    #[test]
    fn prop_fuel_rate_budget_window_rollover_clock_backstep_and_conservation(
        limit in 1_u64..10_000,
        steps in prop::collection::vec((0_u64..2_500, 0_u64..12_000), 1..20),
    ) {
        let anchor = Instant::now();
        let mut budget = FuelRateBudget::new(limit);
        let mut expected_total: u64 = 0;
        let mut expected_refusals: u64 = 0;

        for (offset_ms, fuel) in steps {
            let ts = anchor + Duration::from_millis(offset_ms);
            let predicted = budget.would_admit(ts, fuel);
            let before_window = budget.charged_in_window();
            let res = budget.try_charge(ts, fuel);

            prop_assert_eq!(res.is_ok(), predicted);
            prop_assert!(budget.charged_in_window() <= limit);

            match res {
                Ok(()) => {
                    expected_total = expected_total.saturating_add(fuel);
                }
                Err(refusal) => {
                    expected_refusals += 1;
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    if offset_ms == 0 {
                        prop_assert_eq!(budget.charged_in_window(), before_window);
                    }
                }
            }
            prop_assert_eq!(budget.total_charged(), expected_total);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
        }

        // A timestamp strictly earlier than an active window start never rolls over.
        if let Some(earlier) = anchor.checked_sub(Duration::from_secs(5)) {
            prop_assert_eq!(budget.time_until_rollover(earlier), FUEL_RATE_WINDOW);
        }
    }

    #[test]
    fn prop_cross_module_creation_cap_fuel_budget_and_wire_offer_admission(
        holder in arb_ident(),
        namespace in arb_valid_namespace(),
        kind in arb_valid_kind(),
        rights in arb_nonzero_rights(),
        quota in 1_u64..=5,
        fuel_limit in 10_u64..500,
        fuel_cost in 1_u64..150,
        attempts in 1_usize..=10,
        now_secs in 100_u64..10_000,
        source in arb_source_event(),
    ) {
        // Wire round-trip of the offered capability ceiling.
        let mut caps = BTreeMap::new();
        let mut params = BTreeMap::new();
        params.insert(
            "max_quota".to_owned(),
            ParamVal::Int(i64::try_from(quota).unwrap_or(0)),
        );
        caps.insert("creation.write".to_owned(), params);
        let offer_wire = CapOfferSetWire::from_offer_set(&CapOfferSet { caps });
        let offer_rt: CapOfferSetWire =
            serde_json::from_str(&serde_json::to_string(&offer_wire).unwrap()).unwrap();
        prop_assert!(offer_rt.to_offer_set().caps.contains_key("creation.write"));

        let mut kinds = BTreeSet::new();
        kinds.insert(kind.clone());
        let cap = CreationCap::issue(CreationGrant {
            holder,
            namespace: namespace.clone(),
            kinds,
            rights,
            quota,
            expires_at: now_secs.saturating_add(500),
            nonce: 99,
        })
        .unwrap();

        let act = if rights.contains(CreationRights::OBJECTS) {
            CreationAct::Object
        } else {
            CreationAct::Link
        };
        let req = CreationRequest {
            namespace,
            kind,
            act,
            source,
        };

        let quotas = AccountQuotas {
            max_worlds: 4,
            max_storage_bytes: 1_024,
            max_fuel_per_second: fuel_limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let mut creation_ledger = CreationLedger::new();
        let mut fuel_budget = quotas.fuel_budget();
        let t0 = Instant::now();
        let mut admitted: u64 = 0;

        for _ in 0..attempts {
            if fuel_budget.would_admit(t0, fuel_cost)
                && creation_ledger.authorize(&cap, &req, now_secs).is_ok()
            {
                prop_assert!(fuel_budget.try_charge(t0, fuel_cost).is_ok());
                admitted += 1;
            }
        }

        let max_by_fuel = fuel_limit / fuel_cost;
        let expected_admitted = (attempts as u64).min(quota).min(max_by_fuel);
        prop_assert_eq!(admitted, expected_admitted);
        prop_assert_eq!(creation_ledger.used(&cap.grant), expected_admitted);
        prop_assert!(fuel_budget.charged_in_window() <= fuel_limit);
    }
}
