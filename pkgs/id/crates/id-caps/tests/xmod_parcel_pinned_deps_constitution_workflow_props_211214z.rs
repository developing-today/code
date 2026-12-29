//! Cross-module property-based tests for [`id_caps::parcel`],
//! [`id_caps::pinned_deps`], and [`id_caps::constitution_workflow`] (Run 110 — `211214z`).
//!
//! Covers parcel tree nesting/partition invariants, monotonic scope attenuation,
//! ban dominance and minimum-expiry composition, Level-2 pinned dependency TOML
//! parsing, BLAKE3 early-cutoff closure keys, `UrlImport` verification fail-closed
//! transitions, constitutional appeal authority boundaries and level escalation,
//! and opt-in `PreApprovalQueue` distinct-reviewer quorums.

use std::collections::{BTreeSet, HashMap};

use id_caps::constitution::{Charter, MAX_APPEAL_LEVELS, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, ParcelError, ParcelMap, ParcelPolicy,
    ParcelRecord, WORLD_DOMAIN, WorldLayer, account_key_valid, domain_ref, effective_at,
    parcel_id_valid, room_id_valid,
};
use id_caps::pinned_deps::{PinnedDepError, PinnedDeps, RequirementStatus, UrlImport};
use id_caps::world_scopes::WorldScopes;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use proptest::prelude::*;

fn content_id(bytes: &[u8]) -> Result<ContentId, TestCaseError> {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .map_err(|_| TestCaseError::fail("RawBlake3_256 ContentId derivation must succeed"))
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,15}"
}

fn arb_hex_key() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_valid_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized world scope bits", WorldScopes::from_bits)
}

fn arb_dep_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    /// 1. Parcel id, room id, and lowercase hex account-key validators enforce exact bounds.
    #[test]
    fn prop_parcel_id_room_id_and_account_key_validators(
        pid in arb_id(),
        rid in arb_id(),
        key in arb_hex_key(),
    ) {
        prop_assert!(parcel_id_valid(&pid));
        prop_assert!(room_id_valid(&rid));
        prop_assert!(account_key_valid(&key));

        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));
        let bad_pid = format!("{pid}/bad");
        prop_assert!(!parcel_id_valid(&bad_pid));

        prop_assert!(!room_id_valid(""));
        prop_assert!(!room_id_valid(&"r".repeat(MAX_ROOM_ID_BYTES + 1)));
        let bad_rid = format!("{rid} space");
        prop_assert!(!room_id_valid(&bad_rid));

        prop_assert!(!account_key_valid(&key[..63]));
        let upper = key.to_ascii_uppercase();
        if upper != key {
            prop_assert!(!account_key_valid(&upper));
        }
    }

    /// 2. `ParcelMap::new` enforces tree nesting, sibling partition, and acyclicity.
    #[test]
    fn prop_parcel_map_tree_invariants_and_rejection_paths(
        parent_id in arb_id(),
        child_suffix in "[a-z0-9]{1,6}",
        room_a in arb_id(),
        room_b_suffix in "[a-z0-9]{1,6}",
    ) {
        let child_id = format!("{parent_id}-{child_suffix}");
        let sibling_id = format!("{parent_id}-sib-{child_suffix}");
        let room_b = format!("{room_a}-{room_b_suffix}");

        let parent = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone(), room_b.clone()]),
            policy: ParcelPolicy::default(),
        };
        let child = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };

        let Ok(map) = ParcelMap::new(vec![parent.clone(), child.clone()]) else {
            return Err(TestCaseError::fail("valid nested parcel tree must build"));
        };
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());

        let chain_a: Vec<&str> = map.chain(&room_a).into_iter().map(|r| r.id.as_str()).collect();
        let chain_b: Vec<&str> = map.chain(&room_b).into_iter().map(|r| r.id.as_str()).collect();
        prop_assert_eq!(chain_a, vec![parent_id.as_str(), child_id.as_str()]);
        prop_assert_eq!(chain_b, vec![parent_id.as_str()]);
        prop_assert!(map.chain("unparcelled-room").is_empty());

        // Sibling overlap is refused.
        let overlap_sib = ParcelRecord {
            id: sibling_id,
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![parent.clone(), child, overlap_sib]),
            Err(ParcelError::Overlap { .. })
        ), "expected Overlap");

        // Outside parent is refused.
        let outside_child = ParcelRecord {
            id: format!("{parent_id}-out"),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from(["outside-room".to_owned()]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![parent, outside_child]),
            Err(ParcelError::OutsideParent { .. })
        ), "expected OutsideParent");

        // Self-cycle is refused.
        let cyclic = ParcelRecord {
            id: parent_id.clone(),
            parent: Some(parent_id),
            rooms: BTreeSet::from([room_a]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![cyclic]),
            Err(ParcelError::ParentCycle(_))
        ));
    }

    /// 3. `effective_at` monotonically narrows scopes, records void widenings, and takes min expiry.
    #[test]
    fn prop_parcel_effective_attenuation_widening_void_and_expiry_min(
        world_scopes in arb_valid_scopes(),
        outer_scopes in arb_valid_scopes(),
        inner_scopes in arb_valid_scopes(),
        actor_scopes in arb_valid_scopes(),
        actor_key in arb_hex_key(),
        exp1 in 10u64..=10_000_000,
        exp2 in 10u64..=10_000_000,
    ) {
        let outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(outer_scopes),
                ..ParcelPolicy::default()
            },
        };
        let inner = ParcelRecord {
            id: "inner".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(inner_scopes),
                ..ParcelPolicy::default()
            },
        };
        let Ok(map) = ParcelMap::new(vec![outer, inner]) else {
            return Err(TestCaseError::fail("nested outer/inner must build"));
        };
        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::from(["cap.a".to_owned()]),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: vec![exp1, exp2],
        };

        let eff = effective_at(&map, "r1", &world, &actor);
        let expected_scopes = world_scopes
            .intersect(outer_scopes)
            .intersect(inner_scopes)
            .intersect(actor_scopes);
        let min_exp = exp1.min(exp2);

        prop_assert_eq!(eff.scopes, expected_scopes);
        prop_assert_eq!(eff.expires_at_ms, Some(min_exp));
        prop_assert!(eff.banned_by.is_none());

        // Widening bits in outer beyond world are recorded in void.
        let outer_widen = outer_scopes.bits() & !world_scopes.bits();
        if outer_widen != 0 {
            prop_assert!(eff.void.iter().any(|w| w.domain == domain_ref("outer") && w.scopes.bits() == outer_widen));
        }

        prop_assert_eq!(eff.allows(expected_scopes, min_exp - 1), true);
        prop_assert_eq!(eff.allows(expected_scopes, min_exp), false);
    }

    /// 4. Bans dominate across world/outer/inner layers and invalid actor keys fail closed.
    #[test]
    fn prop_parcel_bans_dominate_and_invalid_key_fails_closed(
        actor_key in arb_hex_key(),
        ban_world in prop::bool::ANY,
        ban_outer in prop::bool::ANY,
        ban_inner in prop::bool::ANY,
    ) {
        let mut outer_banned = BTreeSet::new();
        if ban_outer {
            outer_banned.insert(actor_key.clone());
        }
        let mut inner_banned = BTreeSet::new();
        if ban_inner {
            inner_banned.insert(actor_key.clone());
        }
        let outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                banned: outer_banned,
                ..ParcelPolicy::default()
            },
        };
        let inner = ParcelRecord {
            id: "inner".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["r1".to_owned()]),
            policy: ParcelPolicy {
                banned: inner_banned,
                ..ParcelPolicy::default()
            },
        };
        let Ok(map) = ParcelMap::new(vec![outer, inner]) else {
            return Err(TestCaseError::fail("valid map"));
        };
        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::ALL,
            script_caps: BTreeSet::new(),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::ALL,
            expiries_ms: Vec::new(),
        };

        let eff = effective_at(&map, "r1", &world, &actor);
        let expected_banner = if ban_world {
            Some(WORLD_DOMAIN.to_owned())
        } else if ban_outer {
            Some(domain_ref("outer"))
        } else if ban_inner {
            Some(domain_ref("inner"))
        } else {
            None
        };
        prop_assert_eq!(eff.banned_by.clone(), expected_banner);
        if eff.banned_by.is_some() {
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, 0));
        }

        // Invalid actor key always fails closed to empty scopes.
        let bad_actor = ActorGrant {
            key: "not-a-hex-key".to_owned(),
            scopes: WorldScopes::ALL,
            expiries_ms: Vec::new(),
        };
        let bad_eff = effective_at(&map, "r1", &world, &bad_actor);
        prop_assert_eq!(bad_eff.scopes, WorldScopes::EMPTY);
    }

    /// 5. `PinnedDeps::from_toml` parses full content ids and `DepRead` isolates verified bytes.
    #[test]
    fn prop_pinned_deps_toml_roundtrip_and_closure_isolation(
        dep_a in arb_dep_name(),
        dep_b_suffix in "[a-z0-9]{1,6}",
        bytes_a in prop::collection::vec(any::<u8>(), 1..64),
        bytes_b in prop::collection::vec(any::<u8>(), 1..64),
        program_bytes in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let dep_b = format!("{dep_a}-{dep_b_suffix}");
        let cid_a = content_id(&bytes_a)?;
        let cid_b = content_id(&bytes_b)?;
        let program_cid = content_id(&program_bytes)?;
        let other_cid = content_id(b"unpinned-ambient-blob")?;

        let manifest = format!(
            "[dependencies.pinned]\n{dep_a} = \"{cid_a}\"\n{dep_b} = \"{cid_b}\"\n"
        );
        let Ok(deps) = PinnedDeps::from_toml(&manifest) else {
            return Err(TestCaseError::fail("valid pinned TOML must parse"));
        };
        prop_assert_eq!(deps.pins().len(), 2);

        let mut store = HashMap::new();
        store.insert(cid_a, bytes_a.clone());
        store.insert(cid_b, bytes_b.clone());

        let dispatch = ProfileDispatch::default();
        let Ok(closure) = deps.verify(&program_cid, &dispatch, |d| store.get(d).cloned()) else {
            return Err(TestCaseError::fail("matching store must verify"));
        };
        let reader = closure.dep_read();
        prop_assert_eq!(reader.by_name(&dep_a), Some(bytes_a.as_slice()));
        prop_assert_eq!(reader.by_name(&dep_b), Some(bytes_b.as_slice()));
        prop_assert_eq!(reader.by_digest(&cid_a), Some(bytes_a.as_slice()));
        prop_assert_eq!(reader.by_name("unknown-dep"), None);
        if other_cid != cid_a && other_cid != cid_b {
            prop_assert_eq!(reader.by_digest(&other_cid), None);
        }
    }

    /// 6. `VerifiedClosure::closure_key` is deterministic, sensitive to program changes, and refuses tampering.
    #[test]
    fn prop_pinned_deps_closure_key_determinism_and_tamper_refusal(
        dep_name in arb_dep_name(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        prog_a in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let cid = content_id(&payload)?;
        let prog_cid_a = content_id(&prog_a)?;
        let mut prog_b = prog_a;
        prog_b[0] ^= 0xff;
        let prog_cid_b = content_id(&prog_b)?;

        let Ok(deps) = PinnedDeps::new([(dep_name.clone(), cid)]) else {
            return Err(TestCaseError::fail("valid PinnedDeps"));
        };
        let dispatch = ProfileDispatch::default();

        let Ok(c1) = deps.verify(&prog_cid_a, &dispatch, |_| Some(payload.clone())) else {
            return Err(TestCaseError::fail("verify c1"));
        };
        let Ok(c2) = deps.verify(&prog_cid_a, &dispatch, |_| Some(payload.clone())) else {
            return Err(TestCaseError::fail("verify c2"));
        };
        let Ok(c3) = deps.verify(&prog_cid_b, &dispatch, |_| Some(payload.clone())) else {
            return Err(TestCaseError::fail("verify c3"));
        };
        prop_assert_eq!(c1.closure_key(), c2.closure_key());
        prop_assert_ne!(c1.closure_key(), c3.closure_key());

        // Missing bytes -> Missing error.
        prop_assert_eq!(
            deps.verify(&prog_cid_a, &dispatch, |_| None),
            Err(PinnedDepError::Missing {
                name: dep_name.clone()
            })
        );

        // Tampered bytes -> Mismatch error.
        let mut tampered = payload;
        tampered[0] ^= 0x01;
        prop_assert_eq!(
            deps.verify(&prog_cid_a, &dispatch, |_| Some(tampered.clone())),
            Err(PinnedDepError::Mismatch {
                name: dep_name.clone()
            })
        );

        // Non-digest TOML pin -> NotADigest.
        let bad_toml = format!("[dependencies.pinned]\n{dep_name} = \"not-a-digest\"\n");
        prop_assert_eq!(
            PinnedDeps::from_toml(&bad_toml),
            Err(PinnedDepError::NotADigest { name: dep_name })
        );
    }

    /// 7. `UrlImport` stays `DeclaredNotChecked` on mismatch and transitions to `Verified` on match.
    #[test]
    fn prop_url_import_lifecycle_and_mismatch_fail_closed(
        slug in arb_dep_name(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let cid = content_id(&payload)?;
        let pin_text = format!("{cid}");
        let url = format!("https://example.org/{slug}.tar.br");
        let Ok(mut import) = UrlImport::new(&url, &pin_text) else {
            return Err(TestCaseError::fail("valid UrlImport"));
        };
        prop_assert_eq!(import.url(), url.as_str());
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        let dispatch = ProfileDispatch::default();
        let mut bad = payload.clone();
        bad[0] ^= 0x80;
        prop_assert_eq!(
            import.verify(&dispatch, &bad),
            Err(PinnedDepError::Mismatch { name: url })
        );
        prop_assert_eq!(import.status(), RequirementStatus::DeclaredNotChecked);

        prop_assert_eq!(import.verify(&dispatch, &payload), Ok(()));
        prop_assert_eq!(import.status(), RequirementStatus::Verified);
    }

    /// 8. `Appeal` enforces authority boundaries, window bounds, and level escalation.
    #[test]
    fn prop_appeal_authority_split_window_and_escalation_levels(
        appeal_levels in 1u8..=MAX_APPEAL_LEVELS,
        decided_at_ms in 10u64..=1_000_000_000,
        reverse_at in 0u8..=MAX_APPEAL_LEVELS,
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = appeal_levels;
        let deadline = decided_at_ms.saturating_add(charter.appeal_window_ms);

        // Non-community powers are never appealable.
        prop_assert_eq!(
            Appeal::file(&charter, AppealedDecision { power: Power::RunWorld, decided_at_ms }, decided_at_ms),
            Err(AppealError::HostDecision)
        );
        prop_assert_eq!(
            Appeal::file(&charter, AppealedDecision { power: Power::RevokeParticipant, decided_at_ms }, decided_at_ms),
            Err(AppealError::AdminDecision)
        );
        prop_assert_eq!(
            Appeal::file(&charter, AppealedDecision { power: Power::Attribution, decided_at_ms }, decided_at_ms),
            Err(AppealError::InvariantDecision)
        );

        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };
        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at_ms - 1),
            Err(AppealError::OutsideWindow)
        );
        prop_assert_eq!(
            Appeal::file(&charter, decision, deadline + 1),
            Err(AppealError::OutsideWindow)
        );

        let Ok(mut appeal) = Appeal::file(&charter, decision, deadline) else {
            return Err(TestCaseError::fail("appeal at exact deadline must file"));
        };
        prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
        prop_assert_eq!(appeal.decision(), decision);
        prop_assert_eq!(appeal.filed_at_ms(), deadline);

        let mut current = 1u8;
        loop {
            let do_reverse = reverse_at == current;
            let Ok(next) = appeal.decide(&charter, do_reverse) else {
                return Err(TestCaseError::fail("open appeal decide must succeed"));
            };
            if do_reverse {
                prop_assert_eq!(next, AppealStatus::Reversed);
                break;
            }
            if current >= appeal_levels {
                prop_assert_eq!(next, AppealStatus::Upheld);
                break;
            }
            current += 1;
            prop_assert_eq!(next, AppealStatus::Open { level: current });
        }

        prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
    }

    /// 9. `PreApprovalQueue` bypasses when disabled, deduplicates reviewers, and terminates on reject.
    #[test]
    fn prop_pre_approval_queue_bypass_distinct_reviewers_and_terminal_reject(
        sub_id in 1u64..=100_000,
        required in 1u8..=5,
        reviewer_prefix in arb_dep_name(),
    ) {
        // Pre-approval disabled -> PublishedDirectly.
        let off_charter = Charter::default();
        let mut q_off = PreApprovalQueue::new();
        prop_assert_eq!(q_off.submit(&off_charter, sub_id), Ok(QueueState::PublishedDirectly));
        prop_assert!(q_off.is_published(sub_id));
        prop_assert_eq!(
            q_off.approve(&off_charter, sub_id, &reviewer_prefix),
            Err(QueueError::NotQueued)
        );

        // Pre-approval enabled -> requires distinct reviewers.
        let mut on_charter = Charter::default();
        on_charter.pre_approval = true;
        on_charter.pre_approval_reviewers = required;
        let mut q_on = PreApprovalQueue::new();
        prop_assert_eq!(
            q_on.submit(&on_charter, sub_id),
            Ok(QueueState::Queued {
                approvals: 0,
                required,
            })
        );
        prop_assert_eq!(
            q_on.submit(&on_charter, sub_id),
            Err(QueueError::DuplicateSubmission)
        );
        prop_assert_eq!(
            q_on.approve(&on_charter, sub_id, ""),
            Err(QueueError::EmptyReviewer)
        );

        for idx in 1..=required {
            let rev = format!("{reviewer_prefix}-{idx}");
            let Ok(st) = q_on.approve(&on_charter, sub_id, &rev) else {
                return Err(TestCaseError::fail("approve must succeed"));
            };
            if idx < required {
                prop_assert_eq!(
                    st,
                    QueueState::Queued {
                        approvals: idx,
                        required,
                    }
                );
                // Duplicate approval from same reviewer does not advance count.
                prop_assert_eq!(
                    q_on.approve(&on_charter, sub_id, &rev),
                    Ok(QueueState::Queued {
                        approvals: idx,
                        required,
                    })
                );
            } else {
                prop_assert_eq!(st, QueueState::Published);
                prop_assert!(q_on.is_published(sub_id));
            }
        }

        // Separate submission rejected terminally.
        let rej_id = sub_id + 1;
        prop_assert!(q_on.submit(&on_charter, rej_id).is_ok());
        prop_assert_eq!(q_on.reject(rej_id, &reviewer_prefix), Ok(QueueState::Rejected));
        prop_assert!(!q_on.is_published(rej_id));
        prop_assert_eq!(
            q_on.approve(&on_charter, rej_id, &reviewer_prefix),
            Err(QueueError::NotQueued)
        );
    }

    /// 10. Cross-module bridge: `ParcelMap` + verified `PinnedDeps` + `PreApprovalQueue` & `Appeal`.
    #[test]
    fn prop_cross_module_parcel_pinned_deps_and_constitution_governance(
        parcel_id in arb_id(),
        room_id in arb_id(),
        actor_key in arb_hex_key(),
        dep_bytes in prop::collection::vec(any::<u8>(), 1..32),
        sub_id in 1u64..=50_000,
        now_ms in 1_000u64..=10_000_000,
    ) {
        let dep_cid = content_id(&dep_bytes)?;
        let prog_cid = content_id(parcel_id.as_bytes())?;
        let Ok(deps) = PinnedDeps::new([("core".to_owned(), dep_cid)]) else {
            return Err(TestCaseError::fail("valid PinnedDeps"));
        };
        let Ok(closure) = deps.verify(&prog_cid, &ProfileDispatch::default(), |_| Some(dep_bytes.clone())) else {
            return Err(TestCaseError::fail("verified closure"));
        };
        let reader = closure.dep_read();
        prop_assert_eq!(reader.by_name("core"), Some(dep_bytes.as_slice()));

        let parcel = ParcelRecord {
            id: parcel_id,
            parent: None,
            rooms: BTreeSet::from([room_id.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN.union(WorldScopes::CHAT)),
                script_caps: Some(BTreeSet::from(["dep.read".to_owned()])),
                ..ParcelPolicy::default()
            },
        };
        let Ok(map) = ParcelMap::new(vec![parcel]) else {
            return Err(TestCaseError::fail("valid ParcelMap"));
        };
        let world = WorldLayer {
            scopes: WorldScopes::ALL,
            script_caps: BTreeSet::from(["dep.read".to_owned(), "net.fetch".to_owned()]),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::JOIN,
            expiries_ms: vec![now_ms + 5_000],
        };
        let eff = effective_at(&map, &room_id, &world, &actor);
        prop_assert!(eff.allows(WorldScopes::JOIN, now_ms));
        prop_assert!(eff.script_caps.contains("dep.read"));
        prop_assert!(!eff.script_caps.contains("net.fetch"));

        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = 1;
        let mut queue = PreApprovalQueue::new();
        prop_assert!(queue.submit(&charter, sub_id).is_ok());
        prop_assert_eq!(queue.approve(&charter, sub_id, "steward-1"), Ok(QueueState::Published));

        let Ok(mut appeal) = Appeal::file(
            &charter,
            AppealedDecision {
                power: Power::ContentRules,
                decided_at_ms: now_ms,
            },
            now_ms,
        ) else {
            return Err(TestCaseError::fail("community appeal must file"));
        };
        prop_assert_eq!(appeal.decide(&charter, true), Ok(AppealStatus::Reversed));
    }
}
