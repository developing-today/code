//! Property-based tests for `shared_review`, `library_attach`, and `preflight`.
//!
//! Producer batch `20261223-134736z` (Refs #4403, Refs #25105).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, LibraryOffer, LibraryVersion,
};
use id_caps::preflight::{DeclaredSide, DisagreementKind, OfferedSide, ScannedSide, preflight};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{DecideError, OfferRefusal, SharedEditQueue, SharedOp};
use id_caps::work_surfaces::{BoardDefinition, ItemDraft, SurfaceActor, WorkSurfaces};
use proptest::prelude::*;

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn library_attach_version_roundtrip_and_authority_boundaries(
        major in 0u64..100,
        minor in 0u64..100,
        patch in 0u64..100,
        authorized_actor in any::<bool>(),
    ) {
        let formatted = format!("{major}.{minor}.{patch}");
        let parsed = LibraryVersion::parse(&formatted).map_err(|err| TestCaseError::fail(format!("expected: valid semver parses, got {err:?}")))?;
        prop_assert_eq!(parsed.to_string(), formatted);
        prop_assert!(LibraryVersion::parse("not-a-version").is_err());

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), caps(&["author-a"]));
        let mut reg = AttachmentRegistry::new(caps(&["chat.say", "records.read"]), attach_capable);
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: caps(&["chat.say", "records.read"]),
        });

        let offer = LibraryOffer {
            library_id: "lib-1".to_owned(),
            version: parsed,
            requirements: caps(&["chat.say"]),
            declares_migration: false,
        };
        let actor = if authorized_actor { "author-a" } else { "stranger" };
        let res = reg.attach(actor, "ent-1", offer);
        if authorized_actor {
            prop_assert!(res.is_ok());
            let snap = reg.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "lib-1"));
            prop_assert_eq!(
                reg.detach("stranger", "ent-1", "lib-1"),
                Err(DetachRefusal::NotAuthorized {
                    actor: "stranger".to_owned(),
                })
            );
            prop_assert!(reg.detach("owner-1", "ent-1", "lib-1").is_ok());
            let snap2 = reg.begin_tick();
            prop_assert!(!snap2.is_attached("ent-1", "lib-1"));
        } else {
            prop_assert_eq!(
                res,
                Err(AttachRefusal::NotAuthorized {
                    actor: "stranger".to_owned(),
                })
            );
        }
    }

    #[test]
    fn shared_review_queue_rejects_non_agents_and_enforces_owner_only_deny(
        ttl in 10u64..3600,
        now in 1_000u64..100_000,
    ) {
        let mut reg = RoleRegistry::new("studio");
        reg.install_starters("owner", now);
        let _ = reg.grant("observer", AgentId([5; 32]), "owner", now);

        let mut surfaces = WorkSurfaces::new("studio");
        let _ = surfaces.define_board(&SurfaceActor::owner("owner"), BoardDefinition::starter("work"), now);

        let mut queue = SharedEditQueue::new(ttl);
        let op = SharedOp::Create {
            board: "work".to_owned(),
            draft: ItemDraft {
                title: "t".to_owned(),
                description: "b".to_owned(),
                ..Default::default()
            },
        };

        // Human owner cannot offer into the agent review queue.
        prop_assert_eq!(
            queue.offer(&surfaces, &reg, "owner", &SurfaceActor::owner("owner"), op.clone(), now),
            Err(OfferRefusal::NotAnAgent)
        );

        // Observer role has queue_above_ceiling == false.
        let obs_actor = SurfaceActor::agent(AgentId([5; 32]), "observer");
        prop_assert_eq!(
            queue.offer(&surfaces, &reg, "owner", &obs_actor, op, now),
            Err(OfferRefusal::QueueingOff)
        );

        // Denying a nonexistent request fails cleanly.
        prop_assert_eq!(
            queue.deny(999, "owner", now),
            Err(DecideError::NotPending)
        );
    }

    #[test]
    fn preflight_uncertified_scan_blocks_and_matched_sets_pass(
        use_chat in any::<bool>(),
        use_time in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let mut cap_set = BTreeSet::new();
        if use_chat {
            cap_set.insert("chat.say".to_owned());
        }
        if use_time {
            cap_set.insert("time.now".to_owned());
        }

        let declared = DeclaredSide {
            capabilities: cap_set.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: cap_set.clone(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: cap_set,
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        if certified {
            prop_assert!(report.passes());
            prop_assert_eq!(report.blocking().count(), 0);
        } else {
            prop_assert!(!report.passes());
            prop_assert!(
                report
                    .blocking()
                    .any(|d| d.kind == DisagreementKind::ScanUncertified)
            );
        }
    }
}
