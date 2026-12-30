//! Cross-module property-based tests for `surface_host`, `library_attach`, and
//! `revocation_freshness` (`id-caps` Run 121, `074842z`, `Refs #20785`, `Refs #4403`).
//!
//! Covers:
//! - `surface_host::{RetryOutcome, SurfaceHost}` accessor invariants, serialized
//!   document edits, stale-decision refusals, abandon semantics, and `into_surfaces`.
//! - `library_attach::{LibraryVersion, AttachmentRegistry}` fail-closed semver
//!   parsing, authorization & intersection-only capability composition, tick-boundary
//!   snapshot isolation, inert state retention/revival, minor migration vs. flagged
//!   inert transitions, and major-upgrade park/adopt/drop owner enforcement.
//! - `revocation_freshness::{FreshnessContract, NamespaceContracts, decide}`
//!   `stricter_of` semilattice & conflict detection, serve-and-name non-refusal,
//!   temporal (`NeverConfirmed`, `ConfirmedInFuture`, `Stale`) checks, and
//!   frontier-over-temporal refusal precedence.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, InertReason, LibraryOffer, LibraryVersion,
    StateDecisionRefusal, VersionParseError,
};
use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

const WORLD_NAME: &str = "audit-studio";
const T0: u64 = 1_800_000_000;

fn cap_pool() -> [&'static str; 6] {
    [
        "records.read",
        "records.write",
        "http.fetch",
        "clock.read",
        "blobs.read",
        "blobs.write",
    ]
}

fn mask_to_caps(mask: u8) -> BTreeSet<String> {
    let pool = cap_pool();
    let mut set = BTreeSet::new();
    for (idx, name) in pool.iter().enumerate() {
        if mask & (1u8 << idx) != 0 {
            set.insert((*name).to_owned());
        }
    }
    set
}

fn setup_host_and_registry() -> (RoleRegistry, SurfaceHost, SurfaceActor) {
    let mut reg = RoleRegistry::new(WORLD_NAME);
    reg.install_starters("owner", T0);
    let agent = AgentId([7u8; 32]);
    let _ = reg.grant("participant", agent, "owner", T0);

    let owner = SurfaceActor::owner("owner");
    let mut surfaces = WorkSurfaces::new(WORLD_NAME);
    let _ = surfaces.define_document(
        &owner,
        DocumentDefinition {
            name: String::from("plan"),
            conflict_model: ConflictModel::LastWriterWins,
            roles: BTreeMap::from([(
                String::from("participant"),
                DocumentPermissions {
                    read: true,
                    edit: true,
                    review: true,
                },
            )]),
        },
        T0,
    );

    let editor = SurfaceActor::agent(agent, "participant");
    (reg, SurfaceHost::new(surfaces), editor)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    // 1. surface_host::RetryOutcome accessor invariants
    #[test]
    fn prop_retry_outcome_accessor_invariants(
        revision in any::<u64>(),
        rejections in any::<u32>(),
    ) {
        let edited = RetryOutcome::Edited {
            revision,
            rejections,
        };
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

    // 2. surface_host sequential edits, abandon semantics, stale refusal, and into_surfaces
    #[test]
    fn prop_surface_host_sequential_edits_and_stale_retry_convergence(
        edits in prop::collection::vec("[a-z0-9 _-]{1,24}", 1..=6),
        stale_text in "[a-z0-9]{1,16}",
    ) {
        let (reg, host, editor) = setup_host_and_registry();
        prop_assert!(host.serializes());

        // Abandoning before editing leaves revision unchanged at 0
        let abandoned = host.edit_with_retry(&reg, &editor, "plan", 3, T0, |_view, _stale| None);
        prop_assert_eq!(abandoned, Ok(RetryOutcome::Abandoned { rejections: 0 }));

        for (idx, body) in edits.iter().enumerate() {
            let expected_rev = (idx as u64) + 1;
            let body_clone = body.clone();
            let outcome = host.edit_with_retry(&reg, &editor, "plan", 3, T0 + expected_rev, move |_v, _s| {
                Some(EditOp::Replace {
                    text: body_clone.clone(),
                })
            });
            prop_assert_eq!(
                outcome,
                Ok(RetryOutcome::Edited {
                    revision: expected_rev,
                    rejections: 0,
                })
            );
        }

        let final_rev = edits.len() as u64;
        // Stale write against revision 0 must be refused with StaleDecision
        let surface_id = SurfaceId::Document(String::from("plan"));
        let stale_res = host.write(&editor, &surface_id, T0 + final_rev + 1, |s| {
            s.edit_document(
                &reg,
                &editor,
                "plan",
                EditOp::Replace { text: stale_text },
                0,
                T0 + final_rev + 1,
            )
        });
        prop_assert!(matches!(stale_res, Err(SurfaceError::StaleDecision(_))));

        // Final document view still holds the last accepted edit and revision
        let view_res = host.read(|s| s.document(&reg, &editor, "plan", T0 + final_rev + 2));
        let Ok(view) = view_res else {
            return Err(TestCaseError::fail("document read must succeed"));
        };
        prop_assert_eq!(view.revision, final_rev);
        if let Some(last_body) = edits.last() {
            prop_assert_eq!(&view.content, last_body);
        }

        // Restart recovery via into_surfaces preserves state and serializes again
        let recovered = SurfaceHost::new(host.into_surfaces());
        prop_assert!(recovered.serializes());
        let view_after = recovered.read(|s| s.document(&reg, &editor, "plan", T0 + final_rev + 3));
        let Ok(v2) = view_after else {
            return Err(TestCaseError::fail("read after restart must succeed"));
        };
        prop_assert_eq!(v2.revision, final_rev);
    }

    // 3. library_attach::LibraryVersion parse/display round-trip and malformed rejections
    #[test]
    fn prop_library_version_parse_display_roundtrip_and_rejections(
        major in any::<u64>(),
        minor in any::<u64>(),
        patch in any::<u64>(),
        extra in 0u64..100u64,
    ) {
        let full_str = format!("{major}.{minor}.{patch}");
        let expected = LibraryVersion {
            major,
            minor,
            patch,
        };
        prop_assert_eq!(LibraryVersion::parse(&full_str), Ok(expected));
        prop_assert_eq!(expected.to_string(), full_str);
        prop_assert_eq!(LibraryVersion::parse(&expected.to_string()), Ok(expected));

        let two_part = format!("{major}.{minor}");
        prop_assert_eq!(
            LibraryVersion::parse(&two_part),
            Ok(LibraryVersion {
                major,
                minor,
                patch: 0,
            })
        );

        let one_part = format!("{major}");
        prop_assert_eq!(
            LibraryVersion::parse(&one_part),
            Ok(LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            })
        );

        // Fail-closed malformed versions
        prop_assert_eq!(
            LibraryVersion::parse(""),
            Err(VersionParseError {
                text: String::new(),
            })
        );
        let four_part = format!("{major}.{minor}.{patch}.{extra}");
        prop_assert_eq!(
            LibraryVersion::parse(&four_part),
            Err(VersionParseError { text: four_part })
        );
        let prefixed = format!("v{major}.{minor}.{patch}");
        prop_assert_eq!(
            LibraryVersion::parse(&prefixed),
            Err(VersionParseError { text: prefixed })
        );
        let double_dot = format!("{major}..{patch}");
        prop_assert_eq!(
            LibraryVersion::parse(&double_dot),
            Err(VersionParseError { text: double_dot })
        );
    }

    // 4. library_attach authorization & intersection-only capability widening check
    #[test]
    fn prop_library_attach_authorization_and_intersection_only_widening(
        ceiling_mask in 0u8..64u8,
        held_mask in 0u8..64u8,
        req_mask in 0u8..64u8,
        use_class_author in any::<bool>(),
    ) {
        let ceiling = mask_to_caps(ceiling_mask);
        let held = mask_to_caps(held_mask);
        let reqs = mask_to_caps(req_mask);

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert(
            String::from("npc"),
            BTreeSet::from([String::from("class-author")]),
        );
        let mut reg = AttachmentRegistry::new(ceiling.clone(), attach_capable);
        reg.register_entity(EntityRecord {
            entity_id: String::from("e1"),
            class: String::from("npc"),
            owner: String::from("alice"),
            held_caps: held.clone(),
        });

        let offer = LibraryOffer {
            library_id: String::from("lib-a"),
            version: LibraryVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            requirements: reqs.clone(),
            declares_migration: false,
        };

        // Unknown entity fails closed
        prop_assert_eq!(
            reg.attach("alice", "missing-entity", offer.clone()),
            Err(AttachRefusal::UnknownEntity)
        );

        // Unauthorized actor fails closed
        prop_assert_eq!(
            reg.attach("mallory", "e1", offer.clone()),
            Err(AttachRefusal::NotAuthorized {
                actor: String::from("mallory"),
            })
        );

        let actor = if use_class_author { "class-author" } else { "alice" };
        let permitted: BTreeSet<String> = held.intersection(&ceiling).cloned().collect();
        let expected_widening: BTreeSet<String> = reqs.difference(&permitted).cloned().collect();

        let res = reg.attach(actor, "e1", offer);
        if expected_widening.is_empty() {
            prop_assert_eq!(res, Ok(()));
            // Not live until tick boundary
            prop_assert!(reg.attachment("e1", "lib-a").is_none());
            let snap = reg.begin_tick();
            prop_assert!(snap.is_attached("e1", "lib-a"));
        } else {
            prop_assert_eq!(
                res,
                Err(AttachRefusal::CapabilityWidening {
                    widening: expected_widening,
                })
            );
            let snap = reg.begin_tick();
            prop_assert!(!snap.is_attached("e1", "lib-a"));
        }
    }

    // 5. library_attach tick-boundary snapshot isolation, inert retention on detach, revival, owner drop
    #[test]
    fn prop_library_attach_tick_boundary_snapshot_isolation_and_detach_revival(
        major in 1u64..10u64,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: String::from("e1"),
            class: String::from("widget"),
            owner: String::from("alice"),
            held_caps: BTreeSet::new(),
        });

        let offer = LibraryOffer {
            library_id: String::from("lib-state"),
            version: LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };

        prop_assert_eq!(reg.attach("alice", "e1", offer.clone()), Ok(()));
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.is_attached("e1", "lib-state"));
        prop_assert_eq!(reg.put_state("e1", "lib-state", payload.clone()), Ok(()));
        prop_assert_eq!(reg.get_state("e1", "lib-state"), Some(payload.as_slice()));

        // Stage detach: prior snapshot snap1 remains isolated and attached
        prop_assert_eq!(reg.detach("alice", "e1", "lib-state"), Ok(()));
        prop_assert!(snap1.is_attached("e1", "lib-state"));

        // After tick boundary, detached and state kept inert (never silently dropped)
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.is_attached("e1", "lib-state"));
        prop_assert!(snap1.is_attached("e1", "lib-state"));
        prop_assert_eq!(reg.get_state("e1", "lib-state"), None);
        let inert = reg.inert_entries("e1", "lib-state", major);
        prop_assert_eq!(inert.len(), 1);
        prop_assert_eq!(inert[0].reason, InertReason::Detached);
        prop_assert!(!inert[0].flagged());
        prop_assert_eq!(&inert[0].bytes, &payload);

        // Non-owner cannot drop inert state
        prop_assert_eq!(
            reg.drop_inert("bob", "e1", "lib-state", major),
            Err(StateDecisionRefusal::NotOwner {
                actor: String::from("bob"),
            })
        );

        // Re-attaching the same major revives exact bytes into live state
        prop_assert_eq!(reg.attach("alice", "e1", offer), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.get_state("e1", "lib-state"), Some(payload.as_slice()));
        prop_assert!(reg.inert_entries("e1", "lib-state", major).is_empty());

        // Detach again and owner explicitly drops inert state
        prop_assert_eq!(reg.detach("alice", "e1", "lib-state"), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.drop_inert("alice", "e1", "lib-state", major), Ok(1));
        prop_assert!(reg.inert_entries("e1", "lib-state", major).is_empty());
    }

    // 6. library_attach minor upgrade (migrated vs flagged inert) & major upgrade park/adopt
    #[test]
    fn prop_library_attach_minor_migration_and_major_park_adopt_invariants(
        major in 1u64..10u64,
        minor in 0u64..20u64,
        minor_delta in 1u64..10u64,
        declares_migration in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: String::from("e1"),
            class: String::from("widget"),
            owner: String::from("alice"),
            held_caps: BTreeSet::new(),
        });

        let v1 = LibraryOffer {
            library_id: String::from("lib-upg"),
            version: LibraryVersion {
                major,
                minor,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };
        prop_assert_eq!(reg.attach("alice", "e1", v1), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.put_state("e1", "lib-upg", payload.clone()), Ok(()));

        // Minor upgrade
        let v1_minor = LibraryOffer {
            library_id: String::from("lib-upg"),
            version: LibraryVersion {
                major,
                minor: minor + minor_delta,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration,
        };
        prop_assert_eq!(reg.attach("alice", "e1", v1_minor), Ok(()));
        let _ = reg.begin_tick();

        if declares_migration {
            prop_assert_eq!(reg.get_state("e1", "lib-upg"), Some(payload.as_slice()));
            prop_assert!(reg.inert_entries("e1", "lib-upg", major).is_empty());

            // Major upgrade from live state parks under old major
            let v2 = LibraryOffer {
                library_id: String::from("lib-upg"),
                version: LibraryVersion {
                    major: major + 1,
                    minor: 0,
                    patch: 0,
                },
                requirements: BTreeSet::new(),
                declares_migration: false,
            };
            prop_assert_eq!(reg.attach("alice", "e1", v2), Ok(()));
            let _ = reg.begin_tick();
            prop_assert_eq!(reg.get_state("e1", "lib-upg"), None);
            let parked = reg.inert_entries("e1", "lib-upg", major);
            prop_assert_eq!(parked.len(), 1);
            prop_assert_eq!(parked[0].reason, InertReason::MajorParked);
            prop_assert!(!parked[0].flagged());

            // Non-owner cannot adopt; owner can adopt into new major live state
            prop_assert_eq!(
                reg.adopt_parked("mallory", "e1", "lib-upg", major),
                Err(StateDecisionRefusal::NotOwner {
                    actor: String::from("mallory"),
                })
            );
            prop_assert_eq!(reg.adopt_parked("alice", "e1", "lib-upg", major), Ok(()));
            prop_assert_eq!(reg.get_state("e1", "lib-upg"), Some(payload.as_slice()));
            // Adopting again fails because live state is already present
            prop_assert_eq!(
                reg.adopt_parked("alice", "e1", "lib-upg", major),
                Err(StateDecisionRefusal::LiveStatePresent)
            );
        } else {
            // No migration declared -> inert & flagged
            prop_assert_eq!(reg.get_state("e1", "lib-upg"), None);
            let inert = reg.inert_entries("e1", "lib-upg", major);
            prop_assert_eq!(inert.len(), 1);
            prop_assert_eq!(inert[0].reason, InertReason::MinorUpgradeNoMigration);
            prop_assert!(inert[0].flagged());
            prop_assert_eq!(&inert[0].bytes, &payload);
        }
    }

    // 7. revocation_freshness::FreshnessContract stricter_of lattice & conflict detection
    #[test]
    fn prop_freshness_contract_stricter_of_lattice_and_conflict(
        age_a in prop::option::of(0u64..10_000u64),
        age_b in prop::option::of(0u64..10_000u64),
        rev_a in 0u64..1_000u64,
        rev_b in 0u64..1_000u64,
        role_a in 0u64..1_000u64,
        role_b in 0u64..1_000u64,
    ) {
        let mut ca = FreshnessContract::at_least(Frontier::from_inputs(vec![
            (InputId::new("revocations"), InputFrontier::relation(rev_a)),
            (InputId::new("roles"), InputFrontier::relation(role_a)),
        ]));
        if let Some(a) = age_a {
            ca = ca.with_max_age(a);
        }
        let mut cb = FreshnessContract::at_least(Frontier::from_inputs(vec![
            (InputId::new("revocations"), InputFrontier::relation(rev_b)),
            (InputId::new("roles"), InputFrontier::relation(role_b)),
        ]));
        if let Some(b) = age_b {
            cb = cb.with_max_age(b);
        }

        // Commutativity & idempotence
        let ab = ca.stricter_of(&cb);
        let ba = cb.stricter_of(&ca);
        prop_assert_eq!(&ab, &ba);
        prop_assert_eq!(ca.stricter_of(&ca), Ok(ca.clone()));

        let Ok(joined) = ab else {
            return Err(TestCaseError::fail("compatible relation frontiers must join"));
        };
        let expected_age = match (age_a, age_b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        prop_assert_eq!(joined.max_age_secs(), expected_age);
        let expected_frontier = Frontier::from_inputs(vec![
            (InputId::new("revocations"), InputFrontier::relation(rev_a.max(rev_b))),
            (InputId::new("roles"), InputFrontier::relation(role_a.max(role_b))),
        ]);
        prop_assert_eq!(joined.required(), Some(&expected_frontier));

        // serve_and_name is identity element for stricter_of
        let sn = FreshnessContract::serve_and_name();
        prop_assert!(!sn.is_fail_closed());
        prop_assert_eq!(sn.label(), "serve-and-name");
        prop_assert_eq!(ca.stricter_of(&sn), Ok(ca.clone()));
        prop_assert_eq!(sn.stricter_of(&ca), Ok(ca));

        // Incompatible input kinds on the same InputId fail closed with ContractConflict
        let list_c = FreshnessContract::at_least(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::list(1, 0),
        )]));
        let rel_c = FreshnessContract::at_least(Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(1),
        )]));
        prop_assert_eq!(
            list_c.stricter_of(&rel_c),
            Err(ContractConflict {
                input: InputId::new("revocations"),
            })
        );
    }

    // 8. revocation_freshness::decide temporal checks & frontier-over-temporal precedence
    #[test]
    fn prop_revocation_freshness_decide_temporal_and_frontier_precedence(
        max_age in 0u64..1_000u64,
        confirmed_at in 1_000u64..10_000u64,
        now in 0u64..12_000u64,
        req_cp in 1u64..100u64,
        have_cp in 0u64..150u64,
    ) {
        let have_frontier = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(have_cp),
        )]);
        let req_frontier = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(req_cp),
        )]);

        // Serve-and-name never refuses even unconfirmed or future confirmed_at
        let sn = FreshnessContract::serve_and_name();
        let unconf = PolicyPosition::unconfirmed(have_frontier.clone());
        let d_sn_unconf = decide("ns", &sn, &unconf, now);
        prop_assert!(d_sn_unconf.is_served());
        let conf = PolicyPosition::confirmed(have_frontier.clone(), confirmed_at);
        let d_sn_conf = decide("ns", &sn, &conf, now);
        prop_assert!(d_sn_conf.is_served());

        // Max-age only contract
        let age_only = FreshnessContract::max_age(max_age);
        prop_assert_eq!(
            decide("ns", &age_only, &unconf, now),
            FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
        );
        let d_age = decide("ns", &age_only, &conf, now);
        if confirmed_at > now {
            prop_assert_eq!(
                d_age.clone(),
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture { confirmed_at, now })
            );
            if let Some(r) = d_age.refusal() {
                prop_assert!(r.is_temporal());
                prop_assert!(!r.is_frontier_mismatch());
            }
        } else if now - confirmed_at > max_age {
            prop_assert_eq!(
                d_age,
                FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: now - confirmed_at,
                    max_age_secs: max_age,
                })
            );
        } else {
            prop_assert!(d_age.is_served());
            if let Some(pos) = d_age.position() {
                prop_assert_eq!(pos.age_secs, Some(now - confirmed_at));
                prop_assert_eq!(pos.contract, "max-age");
            }
        }

        // Combined contract: frontier check runs BEFORE temporal staleness check
        let combined = FreshnessContract::at_least(req_frontier).with_max_age(max_age);
        prop_assert_eq!(combined.label(), "max-age+at-least");
        let d_comb = decide("ns", &combined, &unconf, now);
        if have_cp < req_cp {
            prop_assert_eq!(
                d_comb.clone(),
                FreshnessDecision::Refuse(FreshnessRefusal::Behind {
                    missing: Vec::new(),
                    lagging: vec![InputId::new("revocations")],
                })
            );
            if let Some(r) = d_comb.refusal() {
                prop_assert!(r.is_frontier_mismatch());
                prop_assert!(!r.is_temporal());
            }
        } else {
            // Frontier satisfied -> falls through to temporal NeverConfirmed refusal
            prop_assert_eq!(
                d_comb,
                FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
            );
        }
    }

    // 9. Cross-module bridge: fresh namespace read -> bounded library attach -> serialized host edit
    #[test]
    fn prop_cross_module_surface_attach_and_freshness_coordination(
        checkpoint in 10u64..500u64,
        age_offset in 0u64..30u64,
        edit_body in "[a-z0-9 _-]{1,20}",
    ) {
        // 1. NamespaceContracts admits a fresh confirmed policy view
        let mut contracts = NamespaceContracts::new();
        let req_frontier = Frontier::from_inputs(vec![(
            InputId::new("revocations"),
            InputFrontier::relation(checkpoint),
        )]);
        contracts.declare(
            "studio-ns",
            FreshnessContract::at_least(req_frontier.clone()).with_max_age(60),
        );
        prop_assert!(contracts.is_declared("studio-ns"));
        let pos = PolicyPosition::confirmed(req_frontier, T0);
        let decision = contracts.decide("studio-ns", &pos, T0 + age_offset);
        prop_assert!(decision.is_served());

        // 2. AttachmentRegistry admits a capability-bounded library at tick boundary
        let caps = BTreeSet::from([String::from("records.read")]);
        let mut attach_reg = AttachmentRegistry::new(caps.clone(), BTreeMap::new());
        attach_reg.register_entity(EntityRecord {
            entity_id: String::from("doc-entity"),
            class: String::from("doc"),
            owner: String::from("owner"),
            held_caps: caps.clone(),
        });
        let offer = LibraryOffer {
            library_id: String::from("lib-editor"),
            version: LibraryVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            requirements: caps,
            declares_migration: false,
        };
        prop_assert_eq!(attach_reg.attach("owner", "doc-entity", offer), Ok(()));
        let snap = attach_reg.begin_tick();
        prop_assert!(snap.is_attached("doc-entity", "lib-editor"));

        // 3. SurfaceHost serializes the document edit cleanly
        let (roles, host, editor) = setup_host_and_registry();
        let body_clone = edit_body.clone();
        let outcome = host.edit_with_retry(&roles, &editor, "plan", 2, T0 + age_offset, move |_v, _s| {
            Some(EditOp::Replace {
                text: body_clone.clone(),
            })
        });
        prop_assert_eq!(
            outcome,
            Ok(RetryOutcome::Edited {
                revision: 1,
                rejections: 0,
            })
        );
        let view = host.read(|s| s.document(&roles, &editor, "plan", T0 + age_offset + 1));
        let Ok(doc_view) = view else {
            return Err(TestCaseError::fail("document read must succeed"));
        };
        prop_assert_eq!(doc_view.content, edit_body);
    }
}
