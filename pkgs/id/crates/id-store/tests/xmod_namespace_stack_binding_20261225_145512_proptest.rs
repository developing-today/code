#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Cross-module property-based tests for `id_store::namespace_stack` and
//! `id_store::namespace_binding_resolution`.
//!
//! Producer batch: `id-store-xmod-namespace-stack-binding-20261225-145512-v1` (Refs #4405).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NameCandidateError, NamePath};
use id_store::namespace_binding_resolution::{
    BindingUpstream, resolve_priority_bindings, resolve_quorum_bindings,
};
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, NamespaceStackError, PinPolicy, PinnedBuildEntry,
    PinnedBuildManifest, StackSource, StackTier,
};
use id_store::resolution_chain::QuorumPolicy;
use proptest::prelude::*;

#[derive(Clone, Debug)]
struct BindingSpec {
    seed: u8,
    namespace_id: LogicalGraphId,
    path: Vec<String>,
    comparison: BindingComparison,
    target: LogicalObjectId,
    expires_at: u64,
}

fn signer_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allow_seeds(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&seed| signer_bytes(seed)).collect()
}

fn sign_follow_binding(spec: &BindingSpec) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[spec.seed; 32]);
    NamespaceBinding::new(
        spec.namespace_id,
        spec.path.clone(),
        spec.comparison,
        spec.target,
        BindingMode::FollowCurrent,
        None,
        spec.expires_at,
        None,
    )
    .expect("valid binding spec")
    .sign(&format!("signer-{}", spec.seed), &key)
    .expect("signing binding succeeds")
}

fn comparison_to_profile(comparison: BindingComparison) -> ComparisonProfile {
    match comparison {
        BindingComparison::Exact => ComparisonProfile::Exact,
        BindingComparison::NfkcCaseFold => ComparisonProfile::NfkcCaseFold,
    }
}

fn opposite_profile(profile: ComparisonProfile) -> ComparisonProfile {
    match profile {
        ComparisonProfile::Exact => ComparisonProfile::NfkcCaseFold,
        ComparisonProfile::NfkcCaseFold => ComparisonProfile::Exact,
    }
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}"
}

fn arb_comparison() -> impl Strategy<Value = BindingComparison> {
    prop_oneof![
        Just(BindingComparison::Exact),
        Just(BindingComparison::NfkcCaseFold),
    ]
}

proptest! {
    #[test]
    fn prop_priority_bindings_auth_namespace_lease_and_profile_filtering(
        ns_byte in 1u8..=200,
        seg in arb_segment(),
        comparison in arb_comparison(),
        target_a in any::<[u8; 32]>(),
        target_b in any::<[u8; 32]>(),
        now in 1u64..=100_000,
        expires_at in 1u64..=100_000,
        authorized in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let other_ns = LogicalGraphId::new([ns_byte.wrapping_add(1); 32]);
        let profile = comparison_to_profile(comparison);
        let path = vec!["apps".to_owned(), seg];
        let query = NamePath::new(path.clone(), profile).expect("valid query path");
        let wrong_profile_query =
            NamePath::new(path.clone(), opposite_profile(profile)).expect("valid opposite query");

        let b1 = sign_follow_binding(&BindingSpec {
            seed: 1,
            namespace_id: ns,
            path: path.clone(),
            comparison,
            target: LogicalObjectId::new(target_a),
            expires_at,
        });
        let b2 = sign_follow_binding(&BindingSpec {
            seed: 2,
            namespace_id: ns,
            path,
            comparison,
            target: LogicalObjectId::new(target_b),
            expires_at,
        });
        let bindings = [b1, b2];
        let allow = if authorized {
            allow_seeds(&[1, 2])
        } else {
            allow_seeds(&[99])
        };
        let upstream = BindingUpstream {
            authority: "primary",
            bindings: &bindings,
            authorized_publishers: &allow,
        };

        let resolved = resolve_priority_bindings(&ns, &query, now, &[upstream])
            .expect("priority resolution succeeds");
        if authorized && now < expires_at {
            let matched = resolved.expect("authorized live bindings must match");
            prop_assert_eq!(matched.authority, "primary");
            prop_assert_eq!(matched.candidates.len(), 2);
            // Candidates must be sorted in ascending envelope content-ID digest order.
            prop_assert!(
                matched.candidates[0].id().content_id().digest()
                    <= matched.candidates[1].id().content_id().digest()
            );
        } else {
            prop_assert!(resolved.is_none());
        }

        // Wrong namespace or opposite comparison profile must never match.
        let wrong_ns = resolve_priority_bindings(&other_ns, &query, now, &[upstream])
            .expect("wrong-namespace query succeeds");
        prop_assert!(wrong_ns.is_none());

        let wrong_prof = resolve_priority_bindings(&ns, &wrong_profile_query, now, &[upstream])
            .expect("wrong-profile query succeeds");
        prop_assert!(wrong_prof.is_none());
    }

    #[test]
    fn prop_quorum_bindings_distinct_upstream_votes_and_bounds(
        ns_byte in 1u8..=200,
        seg in arb_segment(),
        t1_seed in 1u8..=100,
        t2_seed in 101u8..=200,
        now in 1u64..=50_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec!["pkg".to_owned(), seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).expect("valid query");
        let target_1 = LogicalObjectId::new([t1_seed; 32]);
        let target_2 = LogicalObjectId::new([t2_seed; 32]);
        let expires_at = now + 500;

        // Upstream A emits two distinct bindings for target_1 (still only 1 vote).
        let u1_b1 = sign_follow_binding(&BindingSpec {
            seed: 11,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: target_1,
            expires_at,
        });
        let u1_b2 = sign_follow_binding(&BindingSpec {
            seed: 12,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: target_1,
            expires_at: expires_at + 1,
        });
        // Upstreams B and C agree on target_2 (2 distinct votes).
        let u2_b = sign_follow_binding(&BindingSpec {
            seed: 21,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: target_2,
            expires_at,
        });
        let u3_b = sign_follow_binding(&BindingSpec {
            seed: 31,
            namespace_id: ns,
            path,
            comparison: BindingComparison::Exact,
            target: target_2,
            expires_at,
        });

        let a1 = allow_seeds(&[11, 12]);
        let a2 = allow_seeds(&[21]);
        let a3 = allow_seeds(&[31]);
        let b1 = [u1_b1, u1_b2];
        let b2 = [u2_b];
        let b3 = [u3_b];

        let upstreams = [
            BindingUpstream {
                authority: "up-a",
                bindings: &b1,
                authorized_publishers: &a1,
            },
            BindingUpstream {
                authority: "up-b",
                bindings: &b2,
                authorized_publishers: &a2,
            },
            BindingUpstream {
                authority: "up-c",
                bindings: &b3,
                authorized_publishers: &a3,
            },
        ];

        // Required > configured upstreams must fail with NameCandidateError::Invalid.
        let too_high = QuorumPolicy::new(4).expect("policy 4 valid");
        let err = resolve_quorum_bindings(&ns, &query, now, &upstreams, too_high);
        prop_assert!(matches!(err, Err(NameCandidateError::Invalid(_))));

        // 2-of-3 quorum must elect target_2 with agreeing authorities ["up-b", "up-c"].
        let two_of_three = QuorumPolicy::new(2).expect("policy 2 valid");
        let matched = resolve_quorum_bindings(&ns, &query, now, &upstreams, two_of_three)
            .expect("quorum resolves")
            .expect("target_2 reaches quorum");
        prop_assert_eq!(matched.target, target_2);
        prop_assert_eq!(
            matched.agreeing_authorities,
            vec!["up-b".to_owned(), "up-c".to_owned()]
        );
        prop_assert_eq!(matched.candidates.len(), 2);

        // 3-of-3 quorum has no unanimous target.
        let three_of_three = QuorumPolicy::new(3).expect("policy 3 valid");
        let none = resolve_quorum_bindings(&ns, &query, now, &upstreams, three_of_three)
            .expect("quorum resolves cleanly");
        prop_assert!(none.is_none());
    }

    #[test]
    fn prop_pinned_build_manifest_idempotence_conflict_and_profile_guards(
        ns_byte in 1u8..=200,
        seg in arb_segment(),
        comparison in arb_comparison(),
        t1_byte in 1u8..=120,
        t2_byte in 121u8..=240,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let other_ns = LogicalGraphId::new([ns_byte.wrapping_add(1); 32]);
        let profile = comparison_to_profile(comparison);
        let path = vec!["svc".to_owned(), seg];
        let query = NamePath::new(path.clone(), profile).expect("valid query");
        let wrong_profile_query =
            NamePath::new(path.clone(), opposite_profile(profile)).expect("valid opposite query");

        let b1 = sign_follow_binding(&BindingSpec {
            seed: 1,
            namespace_id: ns,
            path: path.clone(),
            comparison,
            target: LogicalObjectId::new([t1_byte; 32]),
            expires_at: 2_000,
        });
        let b_other_ns = sign_follow_binding(&BindingSpec {
            seed: 2,
            namespace_id: other_ns,
            path: path.clone(),
            comparison,
            target: LogicalObjectId::new([t1_byte; 32]),
            expires_at: 2_000,
        });
        let b_conflict = sign_follow_binding(&BindingSpec {
            seed: 3,
            namespace_id: ns,
            path,
            comparison,
            target: LogicalObjectId::new([t2_byte; 32]),
            expires_at: 2_000,
        });

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());
        prop_assert_eq!(manifest.len(), 0);

        // Pinning from another namespace fails cleanly.
        prop_assert!(matches!(
            manifest.pin_binding(&b_other_ns),
            Err(NamespaceStackError::NamespaceMismatch { .. })
        ), "expected NamespaceMismatch");
        prop_assert!(manifest.is_empty());

        // Pinning valid binding succeeds and is idempotent.
        manifest.pin_binding(&b1).expect("first pin succeeds");
        manifest.pin_binding(&b1).expect("identical re-pin is idempotent");
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.iter().count(), 1);

        let entry = manifest
            .get(&query)
            .expect("lookup succeeds")
            .expect("pinned entry present");
        prop_assert_eq!(entry.target, LogicalObjectId::new([t1_byte; 32]));
        prop_assert_eq!(entry.pinned_version, b1.id());

        // Conflicting pin for the same key fails with ConflictingPin.
        prop_assert!(matches!(
            manifest.pin_binding(&b_conflict),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected ConflictingPin");

        // Lookup with mismatched comparison profile fails with ProfileMismatch.
        prop_assert!(matches!(
            manifest.get(&wrong_profile_query),
            Err(NamespaceStackError::ProfileMismatch { .. })
        ), "expected ProfileMismatch");
    }

    #[test]
    fn prop_namespace_stack_pin_policy_precedence_matrix(
        ns_byte in 1u8..=200,
        seg in arb_segment(),
        now in 10u64..=10_000,
        local_live in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec!["apps".to_owned(), seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).expect("valid query");

        let official_target = LogicalObjectId::new([0x10; 32]);
        let server_target = LogicalObjectId::new([0x20; 32]);
        let local_target = LogicalObjectId::new([0x30; 32]);
        let pin_target = LogicalObjectId::new([0x40; 32]);

        let official_b = sign_follow_binding(&BindingSpec {
            seed: 1,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: official_target,
            expires_at: now + 100,
        });
        let server_b = sign_follow_binding(&BindingSpec {
            seed: 2,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: server_target,
            expires_at: now + 100,
        });
        let local_b = sign_follow_binding(&BindingSpec {
            seed: 3,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: local_target,
            expires_at: if local_live { now + 100 } else { now },
        });
        let pin_source = sign_follow_binding(&BindingSpec {
            seed: 4,
            namespace_id: ns,
            path,
            comparison: BindingComparison::Exact,
            target: pin_target,
            expires_at: now + 100,
        });

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest.pin_binding(&pin_source).expect("pin succeeds");

        let official_allow = allow_seeds(&[1]);
        let server_allow = allow_seeds(&[2]);
        let local_allow = allow_seeds(&[3]);
        let official_slice = [official_b];
        let server_slice = [server_b];
        let local_slice = [local_b];

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local",
                bindings: &local_slice,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server",
                bindings: &server_slice,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official",
                bindings: &official_slice,
                authorized_publishers: &official_allow,
            },
        );

        // StrictPin: PinnedBuild always wins and reports UpdateAvailable vs official.
        let strict = stack
            .resolve(&ns, &query, now, Some(&manifest), PinPolicy::StrictPin)
            .expect("strict resolves")
            .expect("strict matches");
        prop_assert_eq!(strict.source, StackSource::PinnedBuild);
        prop_assert_eq!(strict.target, pin_target);
        prop_assert_eq!(strict.authority, "pinned-build");
        prop_assert!(matches!(
            strict.channel_update,
            ChannelUpdateStatus::UpdateAvailable(_)
        ));

        // LocalOverrideWins: live LocalOverride beats pin; expired LocalOverride falls back to pin.
        let local_wins = stack
            .resolve(&ns, &query, now, Some(&manifest), PinPolicy::LocalOverrideWins)
            .expect("local-wins resolves")
            .expect("local-wins matches");
        if local_live {
            prop_assert_eq!(local_wins.source, StackSource::Tier(StackTier::LocalOverride));
            prop_assert_eq!(local_wins.target, local_target);
            prop_assert!(local_wins.primary_candidate().is_some());
        } else {
            prop_assert_eq!(local_wins.source, StackSource::PinnedBuild);
            prop_assert_eq!(local_wins.target, pin_target);
        }

        // IgnorePins: resolves purely through mutable tiers (Local -> Server -> Official).
        let ignored = stack
            .resolve(&ns, &query, now, Some(&manifest), PinPolicy::IgnorePins)
            .expect("ignore-pins resolves")
            .expect("ignore-pins matches");
        if local_live {
            prop_assert_eq!(ignored.source, StackSource::Tier(StackTier::LocalOverride));
            prop_assert_eq!(ignored.target, local_target);
        } else {
            prop_assert_eq!(ignored.source, StackSource::Tier(StackTier::ServerOverride));
            prop_assert_eq!(ignored.target, server_target);
        }
    }

    #[test]
    fn prop_namespace_stack_tier_fallback_and_channel_update_status(
        ns_byte in 1u8..=200,
        seg in arb_segment(),
        now in 10u64..=10_000,
        has_server in any::<bool>(),
        official_live in any::<bool>(),
        server_matches_official in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = vec!["tools".to_owned(), seg];
        let query = NamePath::new(path.clone(), ComparisonProfile::Exact).expect("valid query");

        let official_target = LogicalObjectId::new([0x51; 32]);
        let server_target = if server_matches_official {
            official_target
        } else {
            LogicalObjectId::new([0x52; 32])
        };

        let official_b = sign_follow_binding(&BindingSpec {
            seed: 1,
            namespace_id: ns,
            path: path.clone(),
            comparison: BindingComparison::Exact,
            target: official_target,
            expires_at: if official_live { now + 50 } else { now },
        });
        let server_b = sign_follow_binding(&BindingSpec {
            seed: 2,
            namespace_id: ns,
            path,
            comparison: BindingComparison::Exact,
            target: server_target,
            expires_at: now + 50,
        });

        let official_allow = allow_seeds(&[1]);
        let server_allow = allow_seeds(&[2]);
        let official_slice = [official_b];
        let server_slice = [server_b];

        let server_tier = if has_server {
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_slice,
                authorized_publishers: &server_allow,
            })
        } else {
            None
        };
        let stack = NamespaceStack::new(
            None,
            server_tier,
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_slice,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&ns, &query, now, None, PinPolicy::StrictPin)
            .expect("stack resolves");

        match (has_server, official_live) {
            (true, false) => {
                let res = resolved.expect("server tier resolves");
                prop_assert_eq!(res.source, StackSource::Tier(StackTier::ServerOverride));
                prop_assert_eq!(res.channel_update, ChannelUpdateStatus::NoChannelBinding);
            }
            (true, true) => {
                let res = resolved.expect("server tier resolves");
                prop_assert_eq!(res.source, StackSource::Tier(StackTier::ServerOverride));
                if server_matches_official {
                    prop_assert_eq!(res.channel_update, ChannelUpdateStatus::UpToDate);
                } else {
                    prop_assert!(matches!(
                        res.channel_update,
                        ChannelUpdateStatus::UpdateAvailable(_)
                    ));
                }
            }
            (false, true) => {
                let res = resolved.expect("official tier resolves");
                prop_assert_eq!(res.source, StackSource::Tier(StackTier::OfficialChannel));
                prop_assert_eq!(res.channel_update, ChannelUpdateStatus::UpToDate);
            }
            (false, false) => {
                prop_assert!(resolved.is_none());
            }
        }
    }

    #[test]
    fn prop_inspect_channel_updates_non_mutating_and_deterministic_order(
        ns_byte in 1u8..=200,
        segs in proptest::collection::btree_set(arb_segment(), 1..=5),
        now in 10u64..=10_000,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let mut manifest = PinnedBuildManifest::new(ns);
        let mut official_bindings = Vec::new();

        for (idx, seg) in segs.iter().enumerate() {
            let path = vec!["pkg".to_owned(), seg.clone()];
            let name_path =
                NamePath::new(path.clone(), ComparisonProfile::Exact).expect("valid path");
            let tag = u8::try_from((idx % 200) + 1).expect("bounded index fits u8");
            let target = LogicalObjectId::new([tag; 32]);

            let b = sign_follow_binding(&BindingSpec {
                seed: 1,
                namespace_id: ns,
                path: path.clone(),
                comparison: BindingComparison::Exact,
                target,
                expires_at: now + 100,
            });
            let pin_ver = b.id();

            // Even index: exact match (UpToDate); odd index: official moves to new target (UpdateAvailable).
            manifest
                .insert(PinnedBuildEntry::new(name_path, target, pin_ver))
                .expect("distinct path pins cleanly");
            if idx.is_multiple_of(2) {
                official_bindings.push(b);
            } else {
                let newer = sign_follow_binding(&BindingSpec {
                    seed: 1,
                    namespace_id: ns,
                    path,
                    comparison: BindingComparison::Exact,
                    target: LogicalObjectId::new([tag.wrapping_add(50); 32]),
                    expires_at: now + 200,
                });
                official_bindings.push(newer);
            }
        }

        let official_allow = allow_seeds(&[1]);
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &official_bindings,
            authorized_publishers: &official_allow,
        });

        let snapshot = manifest.clone();
        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .expect("inspect_channel_updates succeeds");

        // Manifest is untouched, report order matches manifest.iter(), and statuses match expectations.
        prop_assert_eq!(&manifest, &snapshot);
        prop_assert_eq!(reports.len(), manifest.len());

        for (idx, (report, entry)) in reports.iter().zip(manifest.iter()).enumerate() {
            prop_assert_eq!(&report.entry, entry);
            if idx.is_multiple_of(2) {
                prop_assert_eq!(&report.channel_update, &ChannelUpdateStatus::UpToDate);
            } else {
                prop_assert!(matches!(
                    report.channel_update,
                    ChannelUpdateStatus::UpdateAvailable(_)
                ));
            }
        }
    }
}
