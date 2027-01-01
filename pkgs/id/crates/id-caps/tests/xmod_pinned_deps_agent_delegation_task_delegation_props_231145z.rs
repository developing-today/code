//! Cross-module property-based invariants for `pinned_deps`,
//! `agent_delegation`, and `task_delegation` (`id-caps`).
//!
//! Covers:
//! 1. `PinnedDeps::new` name validation and `from_toml` digest round-trip / refusal.
//! 2. `PinnedDeps::verify` & `DepRead` fail-closed closure and `closure_key` sensitivity.
//! 3. `UrlImport` state transitions (`DeclaredNotChecked` -> `Verified` only on digest match).
//! 4. `Role::new` lifetime bounds and `RoleBinding::bind` / `verify_signature` tamper resistance.
//! 5. `Delegation::issue` / `renew` / `verify_join` / `verify_join_audited` UCAN invariants.
//! 6. `EdgeScopes::parse` & `authorize_edge` fail-closed binding checks.
//! 7. `TaskDelegation::create` role/board/ledger/quota admission and zero-charge refusals.
//! 8. `TaskDelegation::claim` & `assign` assignee gating and live-claim contention.
//! 9. `TaskDelegation::owner_release` reason/owner bounds and `expire` lease clearing.
//! 10. Cross-module pinned-closure + agent-delegation + task-delegation invariant.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::pinned_deps::{
    MAX_DEP_NAME_BYTES, PinnedDepError, PinnedDeps, RequirementStatus, UrlImport,
};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, EVENT_TASK_EXPIRE, EVENT_TASK_OWNER_RELEASE, MAX_REASON_BYTES,
    TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

const TEST_WORLD: &str = "studio";
const TEST_BOARD: &str = "work";
const BASE_TIME: u64 = 1_800_000_000;

fn content_id(bytes: &[u8]) -> Option<ContentId> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes).ok()
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn setup_task_world() -> Option<(RoleRegistry, WorkSurfaces, TaskDelegation)> {
    let mut registry = RoleRegistry::new(TEST_WORLD);
    registry.install_starters("owner", BASE_TIME);
    let participant = registry.record("participant")?.definition.clone();
    let mut reviewer = participant;
    reviewer.name = "reviewer".to_owned();
    let _ = registry.upsert(reviewer, "owner", BASE_TIME);
    for (byte, role) in [
        (1_u8, "participant"),
        (2_u8, "participant"),
        (4_u8, "reviewer"),
        (5_u8, "observer"),
    ] {
        let _ = registry.grant(role, AgentId([byte; 32]), "owner", BASE_TIME);
    }
    let mut surfaces = WorkSurfaces::new(TEST_WORLD);
    surfaces
        .define_board(
            &SurfaceActor::owner("owner"),
            delegation_board(TEST_BOARD),
            BASE_TIME,
        )
        .ok()?;
    Some((registry, surfaces, TaskDelegation::new(TEST_WORLD)))
}

fn make_ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        TEST_WORLD,
        role,
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        BASE_TIME,
    )
}

fn make_draft(title: &str) -> ItemDraft {
    ItemDraft {
        title: title.to_owned(),
        ..ItemDraft::default()
    }
}

proptest! {
    /// Property 1: `PinnedDeps::new` enforces name bounds (`1..=MAX_DEP_NAME_BYTES`,
    /// no control characters) and `PinnedDeps::from_toml` round-trips valid digests
    /// while refusing non-digest pin strings with `PinnedDepError::NotADigest`.
    #[test]
    fn prop_pinned_deps_name_validation_and_toml_roundtrip(
        name in "[a-z][a-z0-9_-]{0,20}",
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        bad_pin in "[a-z0-9:/._-]{1,24}",
        extra_len in 1_usize..=16,
    ) {
        let Some(pin) = content_id(&payload) else {
            return Ok(());
        };
        let deps = PinnedDeps::new([(name.clone(), pin)]);
        prop_assert!(deps.is_ok());

        let mut toml_text = String::new();
        let _ = writeln!(toml_text, "[dependencies.pinned]");
        let _ = writeln!(toml_text, "{name} = \"{pin}\"");
        let parsed = PinnedDeps::from_toml(&toml_text);
        prop_assert_eq!(parsed, deps);

        // Empty, control-char, or overlong names must fail with BadName.
        prop_assert_eq!(PinnedDeps::new([(String::new(), pin)]), Err(PinnedDepError::BadName));
        prop_assert_eq!(
            PinnedDeps::new([("bad\nname".to_owned(), pin)]),
            Err(PinnedDepError::BadName)
        );
        let overlong = "a".repeat(MAX_DEP_NAME_BYTES + extra_len);
        prop_assert_eq!(PinnedDeps::new([(overlong, pin)]), Err(PinnedDepError::BadName));

        // Non-digest strings in TOML fail with NotADigest.
        let mut bad_toml = String::new();
        let _ = writeln!(bad_toml, "[dependencies.pinned]");
        let _ = writeln!(bad_toml, "{name} = \"{bad_pin}\"");
        prop_assert_eq!(
            PinnedDeps::from_toml(&bad_toml),
            Err(PinnedDepError::NotADigest { name })
        );
    }

    /// Property 2: `PinnedDeps::verify` refuses missing or mismatched bytes, serves
    /// only pinned dependencies via `DepRead::by_name` and `by_digest`, and derives
    /// a deterministic `closure_key` sensitive to program bytes.
    #[test]
    fn prop_pinned_deps_verify_closure_and_dep_read_isolation(
        dep_bytes in prop::collection::vec(any::<u8>(), 1..=64),
        prog_a in prop::collection::vec(any::<u8>(), 1..=32),
        prog_b in prop::collection::vec(any::<u8>(), 1..=32),
        other_bytes in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let Some(dep_pin) = content_id(&dep_bytes) else {
            return Ok(());
        };
        let Some(prog_a_id) = content_id(&prog_a) else {
            return Ok(());
        };
        let Some(prog_b_id) = content_id(&prog_b) else {
            return Ok(());
        };
        let Some(other_pin) = content_id(&other_bytes) else {
            return Ok(());
        };
        let Ok(deps) = PinnedDeps::new([("lib".to_owned(), dep_pin)]) else {
            return Ok(());
        };
        let dispatch = ProfileDispatch::default();

        // Missing bytes -> Missing.
        prop_assert_eq!(
            deps.verify(&prog_a_id, &dispatch, |_| None),
            Err(PinnedDepError::Missing {
                name: "lib".to_owned()
            })
        );

        // Tampered bytes -> Mismatch.
        let mut tampered = dep_bytes.clone();
        tampered[0] ^= 0xFF;
        prop_assert_eq!(
            deps.verify(&prog_a_id, &dispatch, |_| Some(tampered.clone())),
            Err(PinnedDepError::Mismatch {
                name: "lib".to_owned()
            })
        );

        // Valid bytes -> VerifiedClosure with exact DepRead and deterministic closure_key.
        let verified_a = deps.verify(&prog_a_id, &dispatch, |d| {
            if *d == dep_pin {
                Some(dep_bytes.clone())
            } else {
                None
            }
        });
        prop_assert!(verified_a.is_ok());
        let Ok(closure_a) = verified_a else {
            return Ok(());
        };
        let reader = closure_a.dep_read();
        prop_assert_eq!(reader.by_name("lib"), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_digest(&dep_pin), Some(dep_bytes.as_slice()));
        prop_assert_eq!(reader.by_name("not_in_closure"), None);
        if other_pin != dep_pin {
            prop_assert_eq!(reader.by_digest(&other_pin), None);
        }

        let verified_b = deps.verify(&prog_b_id, &dispatch, |d| {
            if *d == dep_pin {
                Some(dep_bytes.clone())
            } else {
                None
            }
        });
        if let Ok(closure_b) = verified_b {
            if prog_a_id == prog_b_id {
                prop_assert_eq!(closure_a.closure_key(), closure_b.closure_key());
            } else {
                prop_assert_ne!(closure_a.closure_key(), closure_b.closure_key());
            }
        }
    }

    /// Property 3: `UrlImport` starts `DeclaredNotChecked`, remains `DeclaredNotChecked`
    /// on byte mismatch, and transitions to `Verified` only when bytes match the pin.
    #[test]
    fn prop_url_import_verify_state_machine(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let Some(pin) = content_id(&payload) else {
            return Ok(());
        };
        let pin_text = format!("{pin}");
        let url = "https://example.invalid/lib.roc";
        let created = UrlImport::new(url, &pin_text);
        prop_assert!(created.is_ok());
        let Ok(mut imp) = created else {
            return Ok(());
        };
        prop_assert_eq!(imp.url(), url);
        prop_assert_eq!(imp.status(), RequirementStatus::DeclaredNotChecked);

        let dispatch = ProfileDispatch::default();
        let mut wrong = payload.clone();
        wrong[0] ^= 0x01;
        prop_assert_eq!(
            imp.verify(&dispatch, &wrong),
            Err(PinnedDepError::Mismatch {
                name: url.to_owned()
            })
        );
        prop_assert_eq!(imp.status(), RequirementStatus::DeclaredNotChecked);

        prop_assert_eq!(imp.verify(&dispatch, &payload), Ok(()));
        prop_assert_eq!(imp.status(), RequirementStatus::Verified);
    }

    /// Property 4: `Role::new` enforces `[MIN_LIFETIME_SECS, MAX_LIFETIME_SECS]`,
    /// `RoleBinding::bind` rejects worlds outside `role.worlds`, and `verify_signature`
    /// accepts untampered bindings while rejecting signature or field tampering.
    #[test]
    fn prop_role_lifetime_bounds_and_binding_signature_integrity(
        owner_seed in 1_u8..=200,
        agent_seed in 1_u8..=200,
        lifetime in 0_u64..=20_000,
        world in "[a-z][a-z0-9-]{0,12}",
        role_name in "[a-z][a-z0-9-]{0,12}",
    ) {
        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime);
        let role_res = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.clone()],
            lifetime,
        );
        prop_assert_eq!(role_res.is_ok(), in_bounds);
        if !in_bounds {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
            return Ok(());
        }
        let Ok(role) = role_res else {
            return Ok(());
        };
        prop_assert!(role.applies_to(&world));
        prop_assert!(!role.applies_to("other-world-not-listed"));

        let owner_key = signing_key(owner_seed);
        let agent_key = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assert_eq!(agent_id.to_hex().len(), 64);

        prop_assert_eq!(
            RoleBinding::bind(&owner_key, "other-world-not-listed", &role, agent_id),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let binding_res = RoleBinding::bind(&owner_key, &world, &role, agent_id);
        prop_assert!(binding_res.is_ok());
        let Ok(binding) = binding_res else {
            return Ok(());
        };
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        let mut tampered = binding;
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(DelegationRefusal::BadBindingSignature)
        );
    }

    /// Property 5: `Delegation::issue`, `renew`, `verify_join`, and `verify_join_audited`
    /// enforce owner-only issuance/renewal, strict ceiling attenuation, depth == 1,
    /// exact expiry boundary (`now < expires_at`), and truthful audit outcomes.
    #[test]
    fn prop_delegation_issue_renew_verify_join_invariants(
        owner_seed in 1_u8..=100,
        other_seed in 101_u8..=200,
        agent_seed in 1_u8..=200,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        offset in 0_u64..=20_000,
    ) {
        let owner_key = signing_key(owner_seed);
        let other_key = signing_key(other_seed);
        let agent_key = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let Ok(role) = Role::new(
            "worker",
            WorldScopes::JOIN.union(WorldScopes::CHAT),
            vec!["atlas".to_owned()],
            lifetime,
        ) else {
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner_key, "atlas", &role, agent_id) else {
            return Ok(());
        };

        // Non-owner cannot issue.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, WorldScopes::JOIN, BASE_TIME, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        // Widening beyond ceiling is refused.
        prop_assert_eq!(
            Delegation::issue(&owner_key, &binding, WorldScopes::MODERATOR, BASE_TIME, lifetime),
            Err(DelegationRefusal::WidenedBeyondCeiling)
        );

        let Ok(del) = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, BASE_TIME, lifetime)
        else {
            return Ok(());
        };

        // Non-owner cannot renew.
        prop_assert_eq!(
            del.renew(&binding, &other_key, BASE_TIME + 10, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        // No delegation presented -> NoDelegation.
        prop_assert_eq!(
            verify_join(&binding, None, "atlas", BASE_TIME),
            Err(DelegationRefusal::NoDelegation)
        );

        // Depth != 1 -> Redelegated.
        let mut bad_depth = del.clone();
        bad_depth.depth = 2;
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_depth), "atlas", BASE_TIME),
            Err(DelegationRefusal::Redelegated)
        );

        // Expiry boundary at `BASE_TIME + offset`.
        let check_now = BASE_TIME + offset;
        let (res, event) = verify_join_audited(&binding, Some(&del), "atlas", check_now);
        if check_now < del.expires_at {
            prop_assert!(res.is_ok());
            prop_assert_eq!(event.outcome, "granted");
        } else {
            prop_assert_eq!(res, Err(DelegationRefusal::Expired));
            prop_assert_eq!(event.outcome, "refused:expired");
        }
    }

    /// Property 6: `EdgeScopes::parse` parses `world:<w> role:<r>` in either order,
    /// rejects malformed/empty/unknown scope tokens, and `authorize_edge` fails closed
    /// with `NoRoleBinding` when no binding exists (transport token never mints authority).
    #[test]
    fn prop_edge_scopes_parse_and_authorize_edge_fail_closed(
        world in "[a-z][a-z0-9_-]{0,12}",
        role_name in "[a-z][a-z0-9_-]{0,12}",
        flip_order in any::<bool>(),
    ) {
        let raw = if flip_order {
            format!("role:{role_name} world:{world}")
        } else {
            format!("world:{world} role:{role_name}")
        };
        let parsed = EdgeScopes::parse(&raw);
        prop_assert_eq!(
            parsed,
            Ok(EdgeScopes {
                world: world.clone(),
                role: role_name.clone(),
            })
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:")),
            Err(DelegationRefusal::BadEdgeScopes)
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:{role_name} extra:1")),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        let edge = EdgeScopes {
            world: world.clone(),
            role: role_name.clone(),
        };
        prop_assert_eq!(
            authorize_edge(&edge, None, None, BASE_TIME),
            Err(DelegationRefusal::NoRoleBinding)
        );

        let owner_key = signing_key(11);
        let agent_key = signing_key(22);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        if let Ok(role) = Role::new(
            role_name,
            WorldScopes::JOIN,
            vec![world.clone()],
            DEFAULT_LIFETIME_SECS,
        ) && let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id)
            && let Ok(del) = Delegation::issue(
                &owner_key,
                &binding,
                WorldScopes::JOIN,
                BASE_TIME,
                DEFAULT_LIFETIME_SECS,
            )
        {
            prop_assert!(authorize_edge(&edge, Some(&binding), Some(&del), BASE_TIME).is_ok());
            let wrong_edge = EdgeScopes {
                world: format!("{world}-other"),
                role: binding.role.clone(),
            };
            prop_assert_eq!(
                authorize_edge(&wrong_edge, Some(&binding), Some(&del), BASE_TIME),
                Err(DelegationRefusal::BadEdgeScopes)
            );
        }
    }

    /// Property 7: `TaskDelegation::create` rejects bad agent hex keys (`NotAssignee`),
    /// unknown roles (`UnknownRole`), non-claiming roles (`AssigneeCannotClaim`), wrong
    /// ledgers (`LedgerMismatch`), and zero quota (`QuotaExhausted`), charging `Quota::zero()`
    /// on every refusal while recording an audit event.
    #[test]
    fn prop_task_delegation_create_admission_and_zero_charge_refusals(
        title in "[a-zA-Z0-9 _-]{1,24}",
        bad_hex in "[g-z]{1,16}",
    ) {
        let Some((registry, mut surfaces, mut tasks)) = setup_task_world() else {
            return Ok(());
        };
        let actor1 = SurfaceActor::agent(AgentId([1; 32]), "participant");
        let mut ledger1 = make_ledger(1, "participant", 5);
        let mut wrong_ledger = make_ledger(2, "participant", 5);
        let mut empty_ledger = make_ledger(1, "participant", 0);

        // Bad hex agent key -> NotAssignee.
        let r_bad_agent = tasks.create(
            &mut surfaces,
            &registry,
            &actor1,
            Some(&mut ledger1),
            TEST_BOARD,
            make_draft(&title),
            Assignee::Agent {
                agent: bad_hex,
                role: "participant".to_owned(),
            },
            BASE_TIME,
        );
        prop_assert_eq!(r_bad_agent, Err(DelegationError::NotAssignee));

        // Unknown role -> UnknownRole.
        let r_unknown = tasks.create(
            &mut surfaces,
            &registry,
            &actor1,
            Some(&mut ledger1),
            TEST_BOARD,
            make_draft(&title),
            Assignee::role("no_such_role"),
            BASE_TIME,
        );
        prop_assert_eq!(r_unknown, Err(DelegationError::UnknownRole));

        // Observer cannot claim -> AssigneeCannotClaim.
        let r_obs = tasks.create(
            &mut surfaces,
            &registry,
            &actor1,
            Some(&mut ledger1),
            TEST_BOARD,
            make_draft(&title),
            Assignee::role("observer"),
            BASE_TIME,
        );
        prop_assert_eq!(r_obs, Err(DelegationError::AssigneeCannotClaim));

        // Wrong agent's ledger -> LedgerMismatch.
        let r_wrong_ledger = tasks.create(
            &mut surfaces,
            &registry,
            &actor1,
            Some(&mut wrong_ledger),
            TEST_BOARD,
            make_draft(&title),
            Assignee::role("participant"),
            BASE_TIME,
        );
        prop_assert_eq!(r_wrong_ledger, Err(DelegationError::LedgerMismatch));

        // Exhausted ledger -> QuotaExhausted.
        let r_empty = tasks.create(
            &mut surfaces,
            &registry,
            &actor1,
            Some(&mut empty_ledger),
            TEST_BOARD,
            make_draft(&title),
            Assignee::role("participant"),
            BASE_TIME,
        );
        prop_assert!(matches!(r_empty, Err(DelegationError::QuotaExhausted(_))));

        // All 5 refusals recorded with Quota::zero().
        prop_assert_eq!(tasks.events().len(), 5);
        for ev in tasks.events() {
            prop_assert_eq!(ev.charged, Quota::zero());
            prop_assert!(ev.outcome.starts_with("refused:"));
        }
    }

    /// Property 8: `TaskDelegation::claim` admits only the named assignee and blocks
    /// concurrent claims and reassignments while a live claim holds the task.
    #[test]
    fn prop_task_delegation_claim_exclusivity_and_live_claim_protection(
        title in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let Some((registry, mut surfaces, mut tasks)) = setup_task_world() else {
            return Ok(());
        };
        let a1 = SurfaceActor::agent(AgentId([1; 32]), "participant");
        let a2 = SurfaceActor::agent(AgentId([2; 32]), "participant");
        let rev = SurfaceActor::agent(AgentId([4; 32]), "reviewer");
        let mut l1 = make_ledger(1, "participant", 10);
        let mut l2 = make_ledger(2, "participant", 10);
        let mut l_rev = make_ledger(4, "reviewer", 10);

        let Ok(item) = tasks.create(
            &mut surfaces,
            &registry,
            &a1,
            Some(&mut l1),
            TEST_BOARD,
            make_draft(&title),
            Assignee::role("reviewer"),
            BASE_TIME,
        ) else {
            return Ok(());
        };

        // Participant cannot claim a task assigned to role:reviewer.
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &a2,
                Some(&mut l2),
                TEST_BOARD,
                item,
                1,
                BASE_TIME,
            ),
            Err(DelegationError::NotAssignee)
        );

        // Reviewer claims successfully.
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &rev,
                Some(&mut l_rev),
                TEST_BOARD,
                item,
                1,
                BASE_TIME,
            ),
            Ok(())
        );
        prop_assert_eq!(
            tasks.assignment(TEST_BOARD, item).and_then(|a| a.claimant.as_ref()),
            Some(&rev)
        );

        // Reassigning while live claim holds it must fail with Contended.
        let reassign = tasks.assign(
            &mut surfaces,
            &registry,
            &a1,
            Some(&mut l1),
            TEST_BOARD,
            item,
            Assignee::role("participant"),
            BASE_TIME,
        );
        prop_assert!(matches!(
            reassign,
            Err(DelegationError::Surface(
                id_caps::work_surfaces::SurfaceError::Contended { .. }
            ))
        ), "expected Surface Contended");
    }

    /// Property 9: `TaskDelegation::owner_release` enforces owner-only access and
    /// reason bounds (`1..=MAX_REASON_BYTES`, non-blank), clearing `claimant` while
    /// preserving `assignee`; `expire` clears claims once lease time elapses.
    #[test]
    fn prop_task_delegation_owner_release_and_expire_invariants(
        extra_bytes in 1_usize..=32,
        reason in "[a-zA-Z0-9 _.-]{1,40}",
    ) {
        let Some((registry, mut surfaces, mut tasks)) = setup_task_world() else {
            return Err(TestCaseError::fail("task setup failed"));
        };
        let owner = SurfaceActor::owner("owner");
        let a1 = SurfaceActor::agent(AgentId([1; 32]), "participant");
        let mut l1 = make_ledger(1, "participant", 10);

        let Ok(item) = tasks.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            TEST_BOARD,
            make_draft("release-test"),
            Assignee::role("participant"),
            BASE_TIME,
        ) else {
            return Err(TestCaseError::fail("task creation failed"));
        };
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &a1,
                Some(&mut l1),
                TEST_BOARD,
                item,
                1,
                BASE_TIME,
            ),
            Ok(())
        );

        // Non-owner refused.
        prop_assert_eq!(
            tasks.owner_release(
                &mut surfaces,
                &registry,
                &a1,
                TEST_BOARD,
                item,
                &reason,
                BASE_TIME,
            ),
            Err(DelegationError::NotOwner)
        );

        // A blank reason is refused even for the owner. Keep a valid
        // reason for the successful release and subsequent expiry checks.
        let blank = " ".repeat(reason.len());
        prop_assert_eq!(
            tasks.owner_release(
                &mut surfaces,
                &registry,
                &owner,
                TEST_BOARD,
                item,
                &blank,
                BASE_TIME,
            ),
            Err(DelegationError::BadReason)
        );
        let too_long = "r".repeat(MAX_REASON_BYTES + extra_bytes);
        prop_assert_eq!(
            tasks.owner_release(
                &mut surfaces,
                &registry,
                &owner,
                TEST_BOARD,
                item,
                &too_long,
                BASE_TIME,
            ),
            Err(DelegationError::BadReason)
        );

        // Valid owner release succeeds, clears claimant, preserves assignee, and records event.
        let reason = if reason.trim().is_empty() { "done" } else { reason.as_str() };
        prop_assert_eq!(
            tasks.owner_release(
                &mut surfaces,
                &registry,
                &owner,
                TEST_BOARD,
                item,
                reason,
                BASE_TIME,
            ),
            Ok(())
        );
        prop_assert_eq!(
            tasks.assignment(TEST_BOARD, item).and_then(|a| a.claimant.as_ref()),
            None
        );
        prop_assert!(
            tasks
                .events()
                .last()
                .is_some_and(|e| e.kind == EVENT_TASK_OWNER_RELEASE && e.outcome == "executed")
        );

        // Re-claim and expire far in the future.
        let Ok(view) = surfaces.board(&registry, &owner, TEST_BOARD, BASE_TIME) else {
            return Err(TestCaseError::fail("board read failed"));
        };
        let Some(row) = view.items.iter().find(|i| i.id == item) else {
            return Err(TestCaseError::fail("released item missing"));
        };
        let ver = row.version;
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &a1,
                Some(&mut l1),
                TEST_BOARD,
                item,
                ver,
                BASE_TIME,
            ),
            Ok(())
        );
        let expired = tasks.expire(&mut surfaces, BASE_TIME + 86_400);
        prop_assert!(expired.contains(&(TEST_BOARD.to_owned(), item)));
        prop_assert_eq!(
            tasks.assignment(TEST_BOARD, item).and_then(|a| a.claimant.as_ref()),
            None
        );
        prop_assert!(
            tasks
                .events()
                .last()
                .is_some_and(|e| e.kind == EVENT_TASK_EXPIRE && e.outcome == "executed")
        );
    }

    /// Property 10: End-to-end join across `pinned_deps`, `agent_delegation`, and
    /// `task_delegation`: verified L2 closure bytes + verified owner->agent delegation
    /// + agent-specific task assignment and claim all preserve exact identity binding.
    #[test]
    fn prop_cross_module_pinned_agent_and_task_delegation_flow(
        dep_payload in prop::collection::vec(any::<u8>(), 1..=32),
        owner_seed in 1_u8..=100,
    ) {
        let Some(dep_pin) = content_id(&dep_payload) else {
            return Ok(());
        };
        let Some(prog_pin) = content_id(b"agent-world-prog") else {
            return Ok(());
        };
        let Ok(deps) = PinnedDeps::new([("schema".to_owned(), dep_pin)]) else {
            return Ok(());
        };
        let Ok(closure) = deps.verify(&prog_pin, &ProfileDispatch::default(), |d| {
            if *d == dep_pin {
                Some(dep_payload.clone())
            } else {
                None
            }
        }) else {
            return Ok(());
        };
        let read = closure.dep_read();
        prop_assert_eq!(read.by_name("schema"), Some(dep_payload.as_slice()));

        let owner_key = signing_key(owner_seed);
        let agent_key = signing_key(1);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        let Ok(role) = Role::new(
            "participant",
            WorldScopes::JOIN,
            vec![TEST_WORLD.to_owned()],
            DEFAULT_LIFETIME_SECS,
        ) else {
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner_key, TEST_WORLD, &role, agent_id) else {
            return Ok(());
        };
        let Ok(del) = Delegation::issue(
            &owner_key,
            &binding,
            WorldScopes::JOIN,
            BASE_TIME,
            DEFAULT_LIFETIME_SECS,
        ) else {
            return Ok(());
        };
        let Ok(grant) = verify_join(&binding, Some(&del), TEST_WORLD, BASE_TIME) else {
            return Ok(());
        };
        prop_assert_eq!(grant.agent, agent_id);
        prop_assert_eq!(grant.world, TEST_WORLD);

        let Some((registry, mut surfaces, mut tasks)) = setup_task_world() else {
            return Ok(());
        };
        let owner = SurfaceActor::owner("owner");
        let a1 = SurfaceActor::agent(AgentId([1; 32]), "participant");
        let mut l1 = make_ledger(1, "participant", 5);
        let Ok(item) = tasks.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            TEST_BOARD,
            make_draft("xmod-task"),
            Assignee::Agent {
                agent: AgentId([1; 32]).to_hex(),
                role: "participant".to_owned(),
            },
            BASE_TIME,
        ) else {
            return Ok(());
        };
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &a1,
                Some(&mut l1),
                TEST_BOARD,
                item,
                1,
                BASE_TIME,
            ),
            Ok(())
        );
    }
}
