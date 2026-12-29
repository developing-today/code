//! Cross-module property-based invariants for `preflight_text`, `parcel`,
//! and `embed_coupling` (Run 127 — `135624z`; Refs #20785, Refs #4403).

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::composition_purity::{CapabilityProfile, profile_purity_level};
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer,
    account_key_valid, control_purpose, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex_key(nibble: char) -> String {
    std::iter::repeat_n(nibble, 64).collect()
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0_u8..=0b0111_1111_u8)
        .prop_map(|bits| WorldScopes::from_bits(bits).unwrap_or(WorldScopes::EMPTY))
}

fn arb_direction() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

fn make_parcel(
    id: &str,
    parent: Option<&str>,
    rooms: &[&str],
    policy: ParcelPolicy,
) -> ParcelRecord {
    ParcelRecord {
        id: id.to_owned(),
        parent: parent.map(ToOwned::to_owned),
        rooms: rooms.iter().map(|r| (*r).to_owned()).collect(),
        policy,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // 1. preflight_text: compatibility header, newline/control escaping, and blocking priority.
    #[test]
    fn preflight_text_compatibility_header_escaping_and_blocking_priority(
        raw_cap in "[a-zA-Z0-9._\n\t\r]{1,24}",
        advisory_cap in "[a-z]{3,10}",
        certified in any::<bool>(),
        offer_all in any::<bool>(),
    ) {
        let mut declared = DeclaredSide::default();
        declared.capabilities.insert(advisory_cap.clone());
        let mut scanned = ScannedSide {
            capabilities: BTreeSet::new(),
            certified,
        };
        scanned.capabilities.insert(raw_cap);

        let mut offered = OfferedSide::default();
        if offer_all {
            offered.capabilities = declared
                .capabilities
                .union(&scanned.capabilities)
                .cloned()
                .collect();
        }

        let report = preflight(&declared, &scanned, &offered);
        let text = render_compatibility(&report);

        let expected_header = if report.passes() {
            "Capability compatibility passed.\n"
        } else {
            "Capability compatibility blocked.\n"
        };
        prop_assert!(text.starts_with(expected_header));
        prop_assert!(text.lines().count() <= 130);

        // Blocking lines must appear before any "Advisory: capability" line.
        let mut seen_advisory = false;
        for line in text.lines().skip(1) {
            if line.starts_with("- Advisory: capability") {
                seen_advisory = true;
            } else if line != "- Additional details omitted." {
                prop_assert!(!seen_advisory, "blocking row appeared after advisory row: {line}");
            }
        }
    }

    // 2. preflight_text: render_refusal depth/line bounds and branch-order preservation.
    #[test]
    fn preflight_text_refusal_depth_line_bounds_and_branch_order(
        depth in 1_usize..=16,
        cap_a in "[a-z]{3,8}",
        cap_b in "[a-z]{3,8}",
    ) {
        prop_assume!(cap_a != cap_b);
        let mut tree = ShortfallNode::PreferNoneMatched {
            attempted: vec![
                ShortfallNode::Atom {
                    cap: cap_a.clone(),
                    param: None,
                    reason: ShortfallReason::NotOfferedByClient,
                    detail: String::new(),
                },
                ShortfallNode::Atom {
                    cap: cap_b.clone(),
                    param: None,
                    reason: ShortfallReason::DeniedByUser,
                    detail: String::new(),
                },
            ],
        };
        for _ in 0..depth {
            tree = ShortfallNode::AllOfFailed {
                children: vec![tree],
            };
        }

        let refusal = PreflightRefusal {
            world_id: "w".to_owned(),
            release_digest: "d".to_owned(),
            client_platform: "p".to_owned(),
            shortfall: Some(tree),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };

        let rendered = render_refusal(&refusal);
        prop_assert!(rendered.starts_with("Capability preflight blocked.\n"));
        prop_assert!(rendered.lines().count() <= 130);

        if depth >= 12 {
            prop_assert!(rendered.contains("- Additional details omitted.\n"));
        } else if let (Some(pos_a), Some(pos_b)) = (rendered.find(&cap_a), rendered.find(&cap_b)) {
            prop_assert!(pos_a < pos_b, "preferred branch order was not preserved");
        }
    }

    // 3. parcel: identifier, room, and account-key validators plus domain helpers.
    #[test]
    fn parcel_id_room_and_account_key_validators(
        valid_id in "[A-Za-z0-9._-]{1,64}",
        valid_room in "[A-Za-z0-9._-]{1,128}",
        hex_idx in 0_usize..16,
        world_id in "[a-z0-9_-]{1,16}",
    ) {
        prop_assert!(parcel_id_valid(&valid_id));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"a".repeat(65)));
        prop_assert!(!parcel_id_valid("bad/id"));

        prop_assert!(room_id_valid(&valid_room));
        prop_assert!(!room_id_valid(""));
        prop_assert!(!room_id_valid(&"r".repeat(129)));
        prop_assert!(!room_id_valid("bad room"));

        let hex_chars: [char; 16] = [
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
        ];
        let lower_key = hex_key(hex_chars[hex_idx]);
        prop_assert!(account_key_valid(&lower_key));
        prop_assert!(!account_key_valid(&lower_key[..63]));
        prop_assert!(!account_key_valid(&"A".repeat(64)));

        prop_assert_eq!(
            control_purpose(&world_id, &valid_id),
            format!("parcel:{world_id}:{valid_id}")
        );
        prop_assert_eq!(domain_ref(&valid_id), format!("parcel:{valid_id}"));
    }

    // 4. parcel: ParcelMap tree invariants and structural error rejections.
    #[test]
    fn parcel_map_tree_invariants_and_error_rejections(
        parent_id in "[a-z]{2,8}",
        child_id in "[a-z]{2,8}",
        r1 in "[a-z]{2,8}",
        r2 in "[a-z]{2,8}",
        r3 in "[a-z]{2,8}",
    ) {
        prop_assume!(parent_id != child_id);
        prop_assume!(r1 != r2 && r2 != r3 && r1 != r3);

        let parent = make_parcel(&parent_id, None, &[&r1, &r2], ParcelPolicy::default());
        let child = make_parcel(&child_id, Some(&parent_id), &[&r1], ParcelPolicy::default());
        let map = match ParcelMap::new(vec![parent.clone(), child.clone()]) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("valid map failed: {err}"))),
        };
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());

        let chain_r1: Vec<&str> = map.chain(&r1).iter().map(|p| p.id.as_str()).collect();
        let chain_r2: Vec<&str> = map.chain(&r2).iter().map(|p| p.id.as_str()).collect();
        prop_assert_eq!(chain_r1, vec![parent_id.as_str(), child_id.as_str()]);
        prop_assert_eq!(chain_r2, vec![parent_id.as_str()]);
        prop_assert!(map.chain(&r3).is_empty());

        // OutsideParent: child claims r3 which parent does not cover.
        let outside_child = make_parcel(&child_id, Some(&parent_id), &[&r3], ParcelPolicy::default());
        prop_assert!(matches!(
            ParcelMap::new(vec![parent.clone(), outside_child]),
            Err(ParcelError::OutsideParent { .. })
        ), "expected OutsideParent");

        // Overlap: two siblings under the same parent both claim r1.
        let sib_id = format!("{child_id}-sib");
        let sib = make_parcel(&sib_id, Some(&parent_id), &[&r1], ParcelPolicy::default());
        prop_assert!(matches!(
            ParcelMap::new(vec![parent, child, sib]),
            Err(ParcelError::Overlap { .. })
        ), "expected Overlap");

        // ParentCycle: a -> b -> a.
        let cyc_a = make_parcel(&parent_id, Some(&child_id), &[&r1], ParcelPolicy::default());
        let cyc_b = make_parcel(&child_id, Some(&parent_id), &[&r1], ParcelPolicy::default());
        prop_assert!(matches!(
            ParcelMap::new(vec![cyc_a, cyc_b]),
            Err(ParcelError::ParentCycle(_))
        ));
    }

    // 5. parcel: effective_at attenuation, widening void records, ban dominance, and min expiry.
    #[test]
    fn parcel_effective_at_attenuation_bans_and_min_expiry(
        world_scopes in arb_scopes(),
        parcel_scopes in arb_scopes(),
        actor_scopes in arb_scopes(),
        world_bans in any::<bool>(),
        parcel_bans in any::<bool>(),
        expiries in prop::collection::vec(10_u64..=10_000, 0..=4),
        now_ms in 0_u64..=12_000,
    ) {
        let actor_key = hex_key('a');
        let mut world_banned = BTreeSet::new();
        if world_bans {
            world_banned.insert(actor_key.clone());
        }
        let mut parcel_banned = BTreeSet::new();
        if parcel_bans {
            parcel_banned.insert(actor_key.clone());
        }

        let policy = ParcelPolicy {
            scopes: Some(parcel_scopes),
            script_caps: Some(BTreeSet::from(["cap.a".to_owned(), "cap.extra".to_owned()])),
            asset_classes: None,
            banned: parcel_banned,
        };
        let map = match ParcelMap::new(vec![make_parcel("p1", None, &["r1"], policy)]) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("map build failed: {err}"))),
        };
        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::from(["cap.a".to_owned()]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: expiries.clone(),
        };

        let eff = effective_at(&map, "r1", &world, &actor);

        // Script caps strictly narrow; `cap.extra` is dropped and recorded in `void`.
        prop_assert_eq!(&eff.script_caps, &BTreeSet::from(["cap.a".to_owned()]));
        prop_assert!(eff.void.iter().any(|w| w.domain == "parcel:p1" && w.script_caps.contains("cap.extra")));

        // Ban dominance (outermost domain wins) and strict scope narrowing.
        if world_bans {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else if parcel_bans {
            prop_assert_eq!(eff.banned_by.as_deref(), Some("parcel:p1"));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, now_ms));
        } else {
            prop_assert!(eff.banned_by.is_none());
            let expected_scopes = world_scopes.intersect(parcel_scopes).intersect(actor_scopes);
            prop_assert_eq!(eff.scopes, expected_scopes);
            let min_exp = expiries.iter().copied().min();
            prop_assert_eq!(eff.expires_at_ms, min_exp);
            let expected_allows = min_exp.is_none_or(|at| now_ms < at);
            prop_assert_eq!(eff.allows(expected_scopes, now_ms), expected_allows);
        }

        // Invalid actor key fails closed to WorldScopes::EMPTY.
        let bad_actor = ActorGrant {
            key: "not-a-valid-key".to_owned(),
            scopes: WorldScopes::ALL,
            expiries_ms: Vec::new(),
        };
        let bad_eff = effective_at(&map, "r1", &world, &bad_actor);
        prop_assert_eq!(bad_eff.scopes, WorldScopes::EMPTY);
    }

    // 6. embed_coupling: ViewportOnly vs DataCoupled escalation and disclosure shape.
    #[test]
    fn embed_coupling_viewport_vs_data_coupled_and_disclosure_shape(
        chan_name in "[a-z]{2,10}",
        dir in arb_direction(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::new());
        let child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["http.fetch".to_owned()]),
        );
        let waived = BTreeSet::new();

        let vp = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert!(vp.admitted());
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert_eq!(vp.host_reducer_level, profile_purity_level(&host, &PROVIDER_REGISTRY));
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate");
        prop_assert!(vp.exfiltration_warnings.is_empty());

        let coupled = evaluate_embed(
            &host,
            &child,
            &[EmbedChannel::new(&chan_name, dir)],
            &waived,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(coupled.admitted());
        prop_assert_eq!(coupled.kind, EmbedKind::DataCoupled);
        prop_assert_eq!(coupled.host_reducer_level, coupled.envelope_level);
        prop_assert!(matches!(coupled.disclosure, EmbedDisclosure::Union { .. }), "expected Union");
    }

    // 7. embed_coupling: exfiltration warning fires iff host data reaches egress-capable child.
    #[test]
    fn embed_coupling_exfiltration_warning_on_host_data_plus_egress(
        chan_name in "[a-z]{2,10}",
        dir in arb_direction(),
        child_has_egress in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::new());
        let child_names = if child_has_egress {
            BTreeSet::from(["http.fetch".to_owned()])
        } else {
            BTreeSet::new()
        };
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let eval = evaluate_embed(
            &host,
            &child,
            &[EmbedChannel::new(&chan_name, dir)],
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );

        let expect_warn = child_has_egress && dir.carries_host_data();
        prop_assert_eq!(!eval.exfiltration_warnings.is_empty(), expect_warn);
        if expect_warn {
            prop_assert_eq!(&eval.exfiltration_warnings[0].channel, &chan_name);
            prop_assert!(eval.exfiltration_warnings[0].egress_capabilities.contains("http.fetch"));
        }
    }

    // 8. embed_coupling: fail-closed unannotated waiver & unwaivable uncertified scan.
    #[test]
    fn embed_coupling_fail_closed_unannotated_waiver_and_uncertified_refusal(
        suffix in "[a-z]{3,10}",
        waive_it in any::<bool>(),
        host_certified in any::<bool>(),
        child_certified in any::<bool>(),
    ) {
        let unknown_cap = format!("zz.unannotated.{suffix}");
        let mut host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::new());
        host.certified = host_certified;
        let mut child = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from([unknown_cap.clone()]),
        );
        child.certified = child_certified;

        prop_assert!(unannotated_names(&child, &PROVIDER_REGISTRY).contains(&unknown_cap));

        let waived = if waive_it {
            BTreeSet::from([unknown_cap.clone()])
        } else {
            BTreeSet::new()
        };
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);

        prop_assert!(eval.unannotated.contains(&unknown_cap));
        // Waiver never lowers the fail-closed top purity level.
        prop_assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);

        let expected_admitted = waive_it && host_certified && child_certified;
        prop_assert_eq!(eval.admitted(), expected_admitted);

        if !host_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "host".to_owned(),
            }), "expected UncertifiedScan");
        }
        if !child_certified {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UncertifiedScan {
                side: "child".to_owned(),
            }), "expected UncertifiedScan");
        }
        if !waive_it {
            prop_assert!(eval.refusals.contains(&EmbedRefusal::UnannotatedProviders {
                names: BTreeSet::from([unknown_cap]),
            }), "expected UnannotatedProviders");
        }
    }

    // 9. Cross-module bridge: parcel cap narrowing -> embed_coupling child purity -> preflight_text.
    #[test]
    fn xmod_parcel_embed_and_preflight_text_bridge(
        allow_fetch_in_parcel in any::<bool>(),
        offer_fetch in any::<bool>(),
    ) {
        let parcel_caps = if allow_fetch_in_parcel {
            BTreeSet::from(["http.fetch".to_owned()])
        } else {
            BTreeSet::new()
        };
        let policy = ParcelPolicy {
            scopes: Some(WorldScopes::GUEST),
            script_caps: Some(parcel_caps.clone()),
            asset_classes: None,
            banned: BTreeSet::new(),
        };
        let map = match ParcelMap::new(vec![make_parcel("zone", None, &["room1"], policy)]) {
            Ok(m) => m,
            Err(err) => return Err(TestCaseError::fail(format!("parcel map failed: {err}"))),
        };
        let world = WorldLayer {
            scopes: WorldScopes::ALL,
            script_caps: BTreeSet::from(["http.fetch".to_owned()]),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: hex_key('b'),
            scopes: WorldScopes::GUEST,
            expiries_ms: Vec::new(),
        };

        let eff = effective_at(&map, "room1", &world, &actor);
        let host_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::new());
        let world_child_profile =
            CapabilityProfile::from_names(&PROVIDER_REGISTRY, &world.script_caps);
        let parcel_child_profile =
            CapabilityProfile::from_names(&PROVIDER_REGISTRY, &eff.script_caps);

        let eval_world = evaluate_embed(
            &host_profile,
            &world_child_profile,
            &[EmbedChannel::new("props", CouplingDirection::HostToChild)],
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );
        let eval_parcel = evaluate_embed(
            &host_profile,
            &parcel_child_profile,
            &[EmbedChannel::new("props", CouplingDirection::HostToChild)],
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );

        // Parcel narrowing can never raise the embedded child's purity level.
        prop_assert!(eval_parcel.child_level <= eval_world.child_level);
        if !allow_fetch_in_parcel {
            prop_assert!(eval_parcel.exfiltration_warnings.is_empty());
        }

        // Preflight text header matches preflight pass/fail verdict for the parcel's effective caps.
        let declared = DeclaredSide {
            capabilities: eff.script_caps.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: eff.script_caps,
            certified: true,
        };
        let offered = OfferedSide {
            capabilities: if offer_fetch {
                BTreeSet::from(["http.fetch".to_owned()])
            } else {
                BTreeSet::new()
            },
            components: BTreeSet::new(),
        };
        let report = preflight(&declared, &scanned, &offered);
        let rendered = render_compatibility(&report);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }
    }
}
