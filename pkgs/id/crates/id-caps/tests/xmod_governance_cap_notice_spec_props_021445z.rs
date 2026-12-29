//! Cross-module property-based tests covering `governance`, `cap_notice`, and
//! `specialization` invariants in `id-caps`.
//!
//! Producer batch Run 115 (`021445z`), `Refs #20785`, `Refs #4403`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_notice::{
    CapNotice, GRANT_ON_USE_HONESTY_LINE, NoticeChoice, NoticeLine, apply_choice,
    honesty_line_for_policy, uncomputable_notice,
};
use id_caps::governance::GovernanceScopes;
use id_caps::http_fetch_url::HttpFetchSource;
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    validate_specializations,
};
use id_caps::world_caps::ProviderRegistry;
use proptest::prelude::*;
use serde_json::json;

const ALL_GOVERNANCE_NAMES: [(&str, GovernanceScopes); 9] = [
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

fn arb_valid_governance_scopes() -> impl Strategy<Value = GovernanceScopes> {
    let max_bits = GovernanceScopes::all_recognized().bits();
    (0u16..=max_bits).prop_filter_map("recognized governance bits", GovernanceScopes::from_bits)
}

fn arb_equivalence_mode() -> impl Strategy<Value = EquivalenceMode> {
    prop_oneof![
        Just(EquivalenceMode::IdenticalRules),
        Just(EquivalenceMode::PlatformDivergent),
    ]
}

fn arb_specialization_kind() -> impl Strategy<Value = SpecializationKind> {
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

fn arb_divergence_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn sample_entry(
    id: String,
    platform: String,
    kind: SpecializationKind,
    divergence: DivergenceSeverity,
    caps: Vec<String>,
) -> SpecializationEntry {
    SpecializationEntry {
        id,
        platform,
        kind,
        divergence,
        summary: "Platform enhancement summary".to_owned(),
        affects_other_platforms: false,
        other_platform_behavior: "Portable semantic/1 fallback".to_owned(),
        requires_capabilities: caps,
        params: BTreeMap::new(),
    }
}

proptest! {
    #[test]
    fn prop_governance_scopes_from_bits_and_boolean_algebra(
        raw in any::<u16>(),
        a in arb_valid_governance_scopes(),
        b in arb_valid_governance_scopes(),
        c in arb_valid_governance_scopes(),
    ) {
        let recognized = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw);
        if raw & !recognized == 0 {
            let scopes = parsed.ok_or_else(|| TestCaseError::fail("expected Some for valid bits"))?;
            prop_assert_eq!(scopes.bits(), raw);
        } else {
            prop_assert!(parsed.is_none());
        }

        // Boolean algebra laws: commutativity, associativity, idempotence.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));

        // No governance action implies another (including SUCCEED).
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.is_successor(), a.contains(GovernanceScopes::SUCCEED));
        prop_assert_eq!(a.is_moderator(), a.contains(GovernanceScopes::MODERATION));

        // JSON round-trip preserves raw bits.
        let encoded = serde_json::to_string(&a).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: GovernanceScopes =
            serde_json::from_str(&encoded).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, a);
    }

    #[test]
    fn prop_governance_scopes_attenuation_never_escalates(
        holder in arb_valid_governance_scopes(),
        requested in arb_valid_governance_scopes(),
    ) {
        let attenuated = holder.attenuate(requested);
        let should_succeed = holder.contains(GovernanceScopes::DELEGATE) && holder.contains(requested);
        if should_succeed {
            let res = attenuated.ok_or_else(|| TestCaseError::fail("expected Some attenuation"))?;
            prop_assert_eq!(res, requested);
            prop_assert!(holder.contains(res));
            if res.is_successor() {
                prop_assert!(holder.is_successor());
            }
        } else {
            prop_assert!(attenuated.is_none());
        }

        // Removing DELEGATE always prevents attenuation, even for EMPTY.
        let without_delegate_bits = holder.bits() & !GovernanceScopes::DELEGATE.bits();
        if let Some(no_del) = GovernanceScopes::from_bits(without_delegate_bits) {
            prop_assert!(no_del.attenuate(GovernanceScopes::EMPTY).is_none());
            prop_assert!(no_del.attenuate(requested).is_none());
        }
    }

    #[test]
    fn prop_governance_scopes_from_names_and_roles(
        mask in 0u16..512u16,
        unknown_name in "unknown_[a-z]{1,10}",
    ) {
        let mut forward_names = Vec::new();
        let mut expected = GovernanceScopes::EMPTY;
        for (idx, (name, scope)) in ALL_GOVERNANCE_NAMES.iter().enumerate() {
            if (mask & (1u16 << idx)) != 0 {
                forward_names.push(*name);
                expected = expected.union(*scope);
            }
        }
        let parsed = GovernanceScopes::from_names(forward_names.iter().copied());
        prop_assert_eq!(parsed, Some(expected));

        // Reversed order and duplicates produce identical GovernanceScopes.
        let mut dup_rev: Vec<&str> = forward_names.iter().rev().copied().collect();
        dup_rev.extend(forward_names.iter().copied());
        prop_assert_eq!(GovernanceScopes::from_names(dup_rev), Some(expected));

        // Any unknown name fails closed with None.
        let mut bad_names = forward_names;
        bad_names.push(unknown_name.as_str());
        prop_assert!(GovernanceScopes::from_names(bad_names).is_none());

        // Role presets: moderator is MODERATION (no SUCCEED/ADMIT/EXPEL/DELEGATE).
        let moderator = GovernanceScopes::from_role("moderator");
        prop_assert_eq!(moderator, Some(GovernanceScopes::MODERATION));
        if let Some(m) = moderator {
            prop_assert!(m.is_moderator());
            prop_assert!(!m.is_successor());
            prop_assert!(!m.contains(GovernanceScopes::ADMIT));
            prop_assert!(!m.contains(GovernanceScopes::EXPEL));
            prop_assert!(!m.contains(GovernanceScopes::DELEGATE));
        }
        prop_assert!(GovernanceScopes::from_role(&unknown_name).is_none());
    }

    #[test]
    fn prop_cap_notice_honesty_line_and_uncomputable_fail_closed(
        world_name in "[a-z0-9_-]{1,24}",
        other_policy in "[a-z_-]{1,20}",
        use_grant_on_use in any::<bool>(),
    ) {
        let policy = if use_grant_on_use {
            "grant-on-use"
        } else if other_policy == "grant-on-use" {
            "deny"
        } else {
            other_policy.as_str()
        };

        let expected_honesty = if use_grant_on_use {
            Some(GRANT_ON_USE_HONESTY_LINE)
        } else {
            None
        };
        prop_assert_eq!(honesty_line_for_policy(policy), expected_honesty);

        let notice = uncomputable_notice(&world_name, policy);
        prop_assert_eq!(notice.world_name.as_str(), world_name.as_str());
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.should_prompt());
        prop_assert_eq!(notice.client_side.len(), 1);
        prop_assert!(notice.server_side.is_empty());
        prop_assert!(notice.fetch_sources.is_empty());
        prop_assert!(notice.client_side[0].deniable);
        prop_assert!(notice.client_side[0].load_bearing);
        prop_assert_eq!(notice.grant_on_use, use_grant_on_use);
    }

    #[test]
    fn prop_cap_notice_apply_choice_invariants(
        c1_load_bearing in any::<bool>(),
        c2_load_bearing in any::<bool>(),
        deny_c1 in any::<bool>(),
        deny_c2 in any::<bool>(),
        deny_server in any::<bool>(),
    ) {
        let notice = CapNotice {
            world_name: "test-world".to_owned(),
            client_side: vec![
                NoticeLine {
                    class: "client.alpha".to_owned(),
                    message: "Alpha client capability".to_owned(),
                    deniable: true,
                    load_bearing: c1_load_bearing,
                },
                NoticeLine {
                    class: "client.beta".to_owned(),
                    message: "Beta client capability".to_owned(),
                    deniable: true,
                    load_bearing: c2_load_bearing,
                },
            ],
            server_side: vec![NoticeLine {
                class: "server.gamma".to_owned(),
                message: "Gamma server disclosure".to_owned(),
                deniable: false,
                load_bearing: true,
            }],
            fetch_sources: Vec::new(),
            grant_on_use: false,
            uncomputable: false,
        };

        let new_set: BTreeSet<String> = [
            "client.alpha".to_owned(),
            "client.beta".to_owned(),
            "server.gamma".to_owned(),
        ]
        .into_iter()
        .collect();

        let mut denied: BTreeSet<&str> = BTreeSet::new();
        if deny_c1 {
            denied.insert("client.alpha");
        }
        if deny_c2 {
            denied.insert("client.beta");
        }
        if deny_server {
            denied.insert("server.gamma");
        }

        // DontConnect never connects, never remembers, and never reports load_bearing_refusal.
        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_set, &denied);
        prop_assert!(!dont.connects);
        prop_assert!(dont.remembered.is_none());
        prop_assert!(!dont.load_bearing_refusal);

        let expect_lb_refusal = (deny_c1 && c1_load_bearing) || (deny_c2 && c2_load_bearing);

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_set, &denied);
        let rem = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_set, &denied);

        if expect_lb_refusal {
            prop_assert!(!once.connects);
            prop_assert!(once.load_bearing_refusal);
            prop_assert!(once.remembered.is_none());

            prop_assert!(!rem.connects);
            prop_assert!(rem.load_bearing_refusal);
            prop_assert!(rem.remembered.is_none());
        } else {
            prop_assert!(once.connects);
            prop_assert!(!once.load_bearing_refusal);
            prop_assert!(once.remembered.is_none());

            prop_assert!(rem.connects);
            prop_assert!(!rem.load_bearing_refusal);
            let remembered = rem
                .remembered
                .ok_or_else(|| TestCaseError::fail("ConnectAndRemember must return Some"))?;
            // Server-side classes are never deniable, so server.gamma stays remembered.
            prop_assert!(remembered.contains("server.gamma"));
            prop_assert_eq!(remembered.contains("client.alpha"), !deny_c1);
            prop_assert_eq!(remembered.contains("client.beta"), !deny_c2);
        }
    }

    #[test]
    fn prop_cap_notice_fetch_source_lines_order_and_format(
        entries in prop::collection::vec(("[a-z0-9.-]{3,20}", prop::option::of(1u64..86_400_000u64)), 0..6),
    ) {
        let sources: Vec<HttpFetchSource> = entries
            .iter()
            .map(|(host, ms)| HttpFetchSource {
                entry: host.clone(),
                capture_lifetime_ms: *ms,
            })
            .collect();
        let notice = CapNotice {
            world_name: "fetch-world".to_owned(),
            client_side: Vec::new(),
            server_side: Vec::new(),
            fetch_sources: sources,
            grant_on_use: false,
            uncomputable: false,
        };

        let lines = notice.fetch_source_lines();
        prop_assert_eq!(lines.len(), entries.len());
        prop_assert!(!notice.should_prompt());
        for (line, (host, ms)) in lines.iter().zip(entries.iter()) {
            match ms {
                Some(lifetime) => {
                    prop_assert!(line.starts_with(host.as_str()));
                    prop_assert!(
                        line.contains(&format!("{lifetime} ms")),
                        "expected lifetime in fetch source line"
                    );
                }
                None => prop_assert_eq!(line, host),
            }
        }
    }

    #[test]
    fn prop_specialization_enums_ordering_and_wire_roundtrip(
        eq_mode in arb_equivalence_mode(),
        kind in arb_specialization_kind(),
        sev_a in arb_divergence_severity(),
        sev_b in arb_divergence_severity(),
    ) {
        // EquivalenceMode wire round-trip and predicates.
        let eq_json = serde_json::to_string(&eq_mode).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&eq_json, &format!("\"{}\"", eq_mode.wire_name()));
        let eq_back: EquivalenceMode =
            serde_json::from_str(&eq_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(eq_back, eq_mode);
        prop_assert_ne!(eq_mode.is_identical_rules(), eq_mode.is_platform_divergent());

        // SpecializationKind wire round-trip.
        let kind_json = serde_json::to_string(&kind).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&kind_json, &format!("\"{}\"", kind.wire_name()));
        let kind_back: SpecializationKind =
            serde_json::from_str(&kind_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(kind_back, kind);

        // DivergenceSeverity ordinal strictly matches Ord and interstitial predicate.
        prop_assert_eq!(sev_a.cmp(&sev_b), sev_a.ordinal().cmp(&sev_b.ordinal()));
        prop_assert_eq!(sev_a.requires_blocking_interstitial(), sev_a.is_rules_divergent());
        prop_assert_eq!(sev_a.is_cosmetic(), sev_a.ordinal() == 0);
        let sev_json = serde_json::to_string(&sev_a).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&sev_json, &format!("\"{}\"", sev_a.wire_name()));
        let sev_back: DivergenceSeverity =
            serde_json::from_str(&sev_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(sev_back, sev_a);
    }

    #[test]
    fn prop_specialization_manifest_canonical_bytes_permutation_invariance(
        kind_a in arb_specialization_kind(),
        kind_b in arb_specialization_kind(),
        sev_a in arb_divergence_severity(),
        sev_b in arb_divergence_severity(),
    ) {
        let e1 = sample_entry(
            "spec-alpha".to_owned(),
            "roc-world".to_owned(),
            kind_a,
            sev_a,
            vec!["time.now".to_owned(), "chat.say".to_owned()],
        );
        let e2 = sample_entry(
            "spec-beta".to_owned(),
            "roc-web-wasm".to_owned(),
            kind_b,
            sev_b,
            vec!["world.info".to_owned()],
        );
        let e1_reordered = sample_entry(
            "spec-alpha".to_owned(),
            "roc-world".to_owned(),
            kind_a,
            sev_a,
            vec!["chat.say".to_owned(), "time.now".to_owned()],
        );

        let m_fwd = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![e1, e2.clone()],
        };
        let m_rev = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![e2, e1_reordered],
        };

        // Entry order and requires_capabilities order do not affect canonical bytes or digest.
        prop_assert_eq!(m_fwd.canonical_bytes(), m_rev.canonical_bytes());
        prop_assert_eq!(m_fwd.digest(), m_rev.digest());
        prop_assert_eq!(m_fwd.digest_hex(), m_rev.digest_hex());

        let hex = m_fwd.digest_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        // Domain prefix check ("id.specializations.v1").
        let domain = b"id.specializations.v1";
        let mut expected_prefix = u32::try_from(domain.len())
            .map_err(|e| TestCaseError::fail(e.to_string()))?
            .to_be_bytes()
            .to_vec();
        expected_prefix.extend_from_slice(domain);
        prop_assert!(m_fwd.canonical_bytes().starts_with(&expected_prefix));

        let expected_max = if sev_a >= sev_b { sev_a } else { sev_b };
        prop_assert_eq!(m_fwd.max_divergence(), Some(expected_max));
        prop_assert_eq!(
            m_fwd.has_blocking_divergence(),
            expected_max == DivergenceSeverity::RulesDivergent
        );
    }

    #[test]
    fn prop_specialization_validation_fail_closed_gates(
        bad_version in 2u32..500u32,
        bad_core in "semantic/[2-9]",
        dup_id in "[a-z]{3,10}",
    ) {
        let empty_registry = ProviderRegistry::new(&[]);
        let entry = sample_entry(
            dup_id.clone(),
            "roc-world".to_owned(),
            SpecializationKind::KittyGraphics,
            DivergenceSeverity::CosmeticOnly,
            Vec::new(),
        );

        let bad_ver_manifest = SpecializationManifest {
            schema_version: bad_version,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry.clone()],
        };
        prop_assert_eq!(
            validate_specializations(&bad_ver_manifest, None, &empty_registry),
            Err(SpecializationError::UnsupportedSchemaVersion(bad_version))
        );

        let bad_core_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: bad_core.clone(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry.clone()],
        };
        prop_assert_eq!(
            validate_specializations(&bad_core_manifest, None, &empty_registry),
            Err(SpecializationError::UnsupportedPortableCore(bad_core))
        );

        let empty_entries = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: Vec::new(),
        };
        prop_assert_eq!(
            validate_specializations(&empty_entries, None, &empty_registry),
            Err(SpecializationError::EmptyEntries)
        );

        let dup_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry.clone(), entry],
        };
        prop_assert_eq!(
            validate_specializations(&dup_manifest, None, &empty_registry),
            Err(SpecializationError::DuplicateEntryId(dup_id))
        );
    }

    #[test]
    fn prop_specialization_serde_deny_unknown_fields(
        kind in arb_specialization_kind(),
        sev in arb_divergence_severity(),
        unknown_key in "unexpected_[a-z]{1,10}",
    ) {
        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::PlatformDivergent,
            entries: vec![sample_entry(
                "spec-one".to_owned(),
                "roc-world".to_owned(),
                kind,
                sev,
                Vec::new(),
            )],
        };

        let mut val = serde_json::to_value(&manifest).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let roundtrip: SpecializationManifest =
            serde_json::from_value(val.clone()).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(roundtrip, manifest);

        // Injecting an unknown key on the manifest must fail.
        if let Some(map) = val.as_object_mut() {
            map.insert(unknown_key, json!("bad"));
        }
        let rejected: Result<SpecializationManifest, _> = serde_json::from_value(val);
        prop_assert!(rejected.is_err());
    }
}
