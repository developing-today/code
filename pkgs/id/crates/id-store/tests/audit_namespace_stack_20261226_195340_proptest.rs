//! Property-based tests for [`id_store::namespace_stack`] (Refs #28275, #28005, #4405).
//!
//! Validates `PinnedBuildManifest` idempotence/conflict/profile/namespace invariants,
//! 3-tier precedence (`LocalOverride` > `ServerOverride` > `OfficialChannel`) with
//! unauthorized/expired fallthrough, `PinPolicy` arbitration (`StrictPin`,
//! `LocalOverrideWins`, `IgnorePins`), and `inspect_channel_updates` classification.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::namespace_binding_resolution::BindingUpstream;
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, NamespaceStackError, PinPolicy, PinnedBuildEntry,
    PinnedBuildManifest, StackSource, StackTier,
};
use proptest::prelude::*;

const OFFICIAL_SEED: u8 = 11;
const SERVER_SEED: u8 = 22;
const LOCAL_SEED: u8 = 33;
const ROGUE_SEED: u8 = 44;

fn signer_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allow_single(seed: u8) -> BTreeSet<[u8; 32]> {
    let mut set = BTreeSet::new();
    set.insert(signer_bytes(seed));
    set
}

fn path_segments_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-z][a-z0-9-]{0,11}", 1..=4)
}

fn make_path(
    segments: &[String],
    profile: ComparisonProfile,
) -> Result<NamePath, TestCaseError> {
    NamePath::new(segments.iter().map(String::as_str), profile)
        .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))
}

#[allow(clippy::too_many_arguments)]
fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    segments: &[String],
    comparison: BindingComparison,
    target: LogicalObjectId,
    mode: BindingMode,
    pinned_version: Option<EnvelopeId>,
    expires_at: u64,
) -> Result<OpenedNamespaceBinding, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        segments.to_vec(),
        comparison,
        target,
        mode,
        pinned_version,
        expires_at,
        None,
    )
    .map_err(|err| TestCaseError::fail(format!("NamespaceBinding::new failed: {err}")))?;
    binding
        .sign(&format!("signer-{seed}"), &key)
        .map_err(|err| TestCaseError::fail(format!("NamespaceBinding::sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn pinned_build_manifest_insert_is_idempotent_and_rejects_conflicts_and_profile_mismatch(
        ns_byte in 1_u8..=200,
        segments in path_segments_strategy(),
        target_a_byte in 1_u8..=100,
        target_b_byte in 101_u8..=200,
        use_exact in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let target_a = LogicalObjectId::new([target_a_byte; 32]);
        let target_b = LogicalObjectId::new([target_b_byte; 32]);
        let (profile, other_profile, cmp) = if use_exact {
            (
                ComparisonProfile::Exact,
                ComparisonProfile::NfkcCaseFold,
                BindingComparison::Exact,
            )
        } else {
            (
                ComparisonProfile::NfkcCaseFold,
                ComparisonProfile::Exact,
                BindingComparison::NfkcCaseFold,
            )
        };

        let env_a = sign_binding(
            OFFICIAL_SEED,
            ns,
            &segments,
            cmp,
            target_a,
            BindingMode::FollowCurrent,
            None,
            2_000,
        )?
        .id();
        let env_b = sign_binding(
            OFFICIAL_SEED,
            ns,
            &segments,
            cmp,
            target_b,
            BindingMode::FollowCurrent,
            None,
            2_000,
        )?
        .id();

        let path = make_path(&segments, profile)?;
        let other_path = make_path(&segments, other_profile)?;
        let entry_a = PinnedBuildEntry::new(path.clone(), target_a, env_a);

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());

        manifest
            .insert(entry_a.clone())
            .map_err(|err| TestCaseError::fail(format!("initial insert failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);
        prop_assert!(!manifest.is_empty());

        // Idempotent re-insert
        manifest
            .insert(entry_a.clone())
            .map_err(|err| TestCaseError::fail(format!("idempotent insert failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);

        // Conflicting target
        let conflict_target = PinnedBuildEntry::new(path.clone(), target_b, env_a);
        prop_assert!(matches!(
            manifest.insert(conflict_target),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected the asserted condition to hold");

        // Conflicting pinned_version
        let conflict_version = PinnedBuildEntry::new(path.clone(), target_a, env_b);
        prop_assert!(matches!(
            manifest.insert(conflict_version),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected the asserted condition to hold");

        // Profile mismatch on insert and get (lowercase ASCII shares comparison_key)
        let mismatch_entry = PinnedBuildEntry::new(other_path.clone(), target_a, env_a);
        prop_assert!(matches!(
            manifest.insert(mismatch_entry),
            Err(NamespaceStackError::ProfileMismatch { requested, stored })
                if requested == other_profile && stored == profile
        ), "expected the asserted condition to hold");
        prop_assert!(matches!(
            manifest.get(&other_path),
            Err(NamespaceStackError::ProfileMismatch { requested, stored })
                if requested == other_profile && stored == profile
        ), "expected the asserted condition to hold");

        // Stored entry remains intact
        let fetched = manifest
            .get(&path)
            .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
        prop_assert_eq!(fetched, Some(&entry_a));
    }

    #[test]
    fn pin_binding_enforces_namespace_scope_and_uses_envelope_id_fallback(
        ns_a_byte in 1_u8..=100,
        ns_b_byte in 101_u8..=200,
        segments in path_segments_strategy(),
        target_byte in 1_u8..=250,
        explicit_pin in any::<bool>(),
    ) {
        let ns_a = LogicalGraphId::new([ns_a_byte; 32]);
        let ns_b = LogicalGraphId::new([ns_b_byte; 32]);
        let target = LogicalObjectId::new([target_byte; 32]);

        let anchor_id = sign_binding(
            OFFICIAL_SEED,
            ns_a,
            &segments,
            BindingComparison::Exact,
            target,
            BindingMode::FollowCurrent,
            None,
            1_500,
        )?
        .id();

        let (mode, pin_opt) = if explicit_pin {
            (BindingMode::Pinned, Some(anchor_id))
        } else {
            (BindingMode::FollowCurrent, None)
        };
        let binding = sign_binding(
            OFFICIAL_SEED,
            ns_a,
            &segments,
            BindingComparison::Exact,
            target,
            mode,
            pin_opt,
            2_000,
        )?;

        let mut wrong_manifest = PinnedBuildManifest::new(ns_b);
        prop_assert!(matches!(
            wrong_manifest.pin_binding(&binding),
            Err(NamespaceStackError::NamespaceMismatch { expected, found })
                if expected == ns_b && found == ns_a
        ), "expected the asserted condition to hold");
        prop_assert!(wrong_manifest.is_empty());

        let mut right_manifest = PinnedBuildManifest::new(ns_a);
        right_manifest
            .pin_binding(&binding)
            .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;
        let query = make_path(&segments, ComparisonProfile::Exact)?;
        let stored = right_manifest
            .get(&query)
            .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
        let expected_version = pin_opt.unwrap_or_else(|| binding.id());
        prop_assert_eq!(
            stored,
            Some(&PinnedBuildEntry::new(query, target, expected_version))
        );
    }

    #[test]
    fn three_tier_precedence_and_unauthorized_or_expired_fallthrough(
        now in 100_u64..=10_000_u64,
        segments in path_segments_strategy(),
        local_valid in any::<bool>(),
        server_valid in any::<bool>(),
        official_valid in any::<bool>(),
        use_expired_not_rogue in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x21; 32]);
        let local_target = LogicalObjectId::new([0xC1; 32]);
        let server_target = LogicalObjectId::new([0xB1; 32]);
        let official_target = LogicalObjectId::new([0xA1; 32]);

        let local_allow = allow_single(LOCAL_SEED);
        let server_allow = allow_single(SERVER_SEED);
        let official_allow = allow_single(OFFICIAL_SEED);

        let mk = |valid: bool, good_seed: u8, target: LogicalObjectId| {
            let seed = if valid || use_expired_not_rogue {
                good_seed
            } else {
                ROGUE_SEED
            };
            let exp = if valid || !use_expired_not_rogue {
                now.saturating_add(100)
            } else {
                now.saturating_sub(1)
            };
            sign_binding(
                seed,
                ns,
                &segments,
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                None,
                exp,
            )
        };

        let local_b = [mk(local_valid, LOCAL_SEED, local_target)?];
        let server_b = [mk(server_valid, SERVER_SEED, server_target)?];
        let official_b = [mk(official_valid, OFFICIAL_SEED, official_target)?];

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                bindings: &local_b,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_b,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_b,
                authorized_publishers: &official_allow,
            },
        );

        let query = make_path(&segments, ComparisonProfile::Exact)?;
        let res = stack
            .resolve(&ns, &query, now, None, PinPolicy::IgnorePins)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;

        match (local_valid, server_valid, official_valid) {
            (true, _, _) => {
                let Some(r) = res else {
                    return Err(TestCaseError::fail("expected LocalOverride resolution"));
                };
                prop_assert_eq!(r.source, StackSource::Tier(StackTier::LocalOverride));
                prop_assert_eq!(r.target, local_target);
                prop_assert!(!r.is_ambiguous());
            }
            (false, true, _) => {
                let Some(r) = res else {
                    return Err(TestCaseError::fail("expected ServerOverride resolution"));
                };
                prop_assert_eq!(r.source, StackSource::Tier(StackTier::ServerOverride));
                prop_assert_eq!(r.target, server_target);
            }
            (false, false, true) => {
                let Some(r) = res else {
                    return Err(TestCaseError::fail("expected OfficialChannel resolution"));
                };
                prop_assert_eq!(r.source, StackSource::Tier(StackTier::OfficialChannel));
                prop_assert_eq!(r.target, official_target);
                prop_assert_eq!(r.channel_update, ChannelUpdateStatus::UpToDate);
            }
            (false, false, false) => {
                prop_assert_eq!(res, None);
            }
        }
    }

    #[test]
    fn pin_policy_arbitration_across_strict_local_wins_and_ignore_pins(
        now in 100_u64..=5_000_u64,
        segments in path_segments_strategy(),
    ) {
        let ns = LogicalGraphId::new([0x31; 32]);
        let pin_target = LogicalObjectId::new([0xD1; 32]);
        let local_target = LogicalObjectId::new([0xC2; 32]);
        let server_target = LogicalObjectId::new([0xB2; 32]);
        let official_target = LogicalObjectId::new([0xA2; 32]);

        let local_allow = allow_single(LOCAL_SEED);
        let server_allow = allow_single(SERVER_SEED);
        let official_allow = allow_single(OFFICIAL_SEED);

        let pin_binding = sign_binding(
            OFFICIAL_SEED,
            ns,
            &segments,
            BindingComparison::Exact,
            pin_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(50),
        )?;
        let mut manifest = PinnedBuildManifest::new(ns);
        manifest
            .pin_binding(&pin_binding)
            .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;

        let local_b = [sign_binding(
            LOCAL_SEED,
            ns,
            &segments,
            BindingComparison::Exact,
            local_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?];
        let server_b = [sign_binding(
            SERVER_SEED,
            ns,
            &segments,
            BindingComparison::Exact,
            server_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?];
        let official_b = [sign_binding(
            OFFICIAL_SEED,
            ns,
            &segments,
            BindingComparison::Exact,
            official_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?];

        let query = make_path(&segments, ComparisonProfile::Exact)?;
        let full_stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                bindings: &local_b,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_b,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_b,
                authorized_publishers: &official_allow,
            },
        );

        // StrictPin: pin beats local, server, and official
        let strict = full_stack
            .resolve(&ns, &query, now, Some(&manifest), PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("StrictPin resolve failed: {err}")))?;
        let Some(strict_res) = strict else {
            return Err(TestCaseError::fail("expected StrictPin result"));
        };
        prop_assert_eq!(strict_res.source, StackSource::PinnedBuild);
        prop_assert_eq!(strict_res.target, pin_target);
        prop_assert!(strict_res.candidates.is_empty());
        prop_assert!(matches!(
            strict_res.channel_update,
            ChannelUpdateStatus::UpdateAvailable(_)
        ));

        // LocalOverrideWins with local present: local wins
        let local_wins = full_stack
            .resolve(
                &ns,
                &query,
                now,
                Some(&manifest),
                PinPolicy::LocalOverrideWins,
            )
            .map_err(|err| TestCaseError::fail(format!("LocalOverrideWins failed: {err}")))?;
        let Some(lw_res) = local_wins else {
            return Err(TestCaseError::fail("expected LocalOverrideWins result"));
        };
        prop_assert_eq!(lw_res.source, StackSource::Tier(StackTier::LocalOverride));
        prop_assert_eq!(lw_res.target, local_target);

        // LocalOverrideWins without local: pin still beats server override
        let no_local_stack = NamespaceStack::new(
            None,
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_b,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_b,
                authorized_publishers: &official_allow,
            },
        );
        let pin_over_server = no_local_stack
            .resolve(
                &ns,
                &query,
                now,
                Some(&manifest),
                PinPolicy::LocalOverrideWins,
            )
            .map_err(|err| TestCaseError::fail(format!("pin_over_server failed: {err}")))?;
        let Some(pos_res) = pin_over_server else {
            return Err(TestCaseError::fail("expected PinnedBuild over ServerOverride"));
        };
        prop_assert_eq!(pos_res.source, StackSource::PinnedBuild);
        prop_assert_eq!(pos_res.target, pin_target);

        // IgnorePins without local: server override wins, bypassing pin
        let ignored = no_local_stack
            .resolve(&ns, &query, now, Some(&manifest), PinPolicy::IgnorePins)
            .map_err(|err| TestCaseError::fail(format!("IgnorePins failed: {err}")))?;
        let Some(ign_res) = ignored else {
            return Err(TestCaseError::fail("expected ServerOverride under IgnorePins"));
        };
        prop_assert_eq!(ign_res.source, StackSource::Tier(StackTier::ServerOverride));
        prop_assert_eq!(ign_res.target, server_target);
    }

    #[test]
    fn namespace_mismatch_rejected_under_active_pin_policies(
        ns_a_byte in 1_u8..=100,
        ns_b_byte in 101_u8..=200,
        segments in path_segments_strategy(),
        now in 100_u64..=5_000_u64,
    ) {
        let ns_a = LogicalGraphId::new([ns_a_byte; 32]);
        let ns_b = LogicalGraphId::new([ns_b_byte; 32]);
        let manifest_b = PinnedBuildManifest::new(ns_b);
        let empty_allow = NamespaceStack::empty_allowlist();
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &[],
            authorized_publishers: &empty_allow,
        });
        let query = make_path(&segments, ComparisonProfile::Exact)?;

        for policy in [PinPolicy::StrictPin, PinPolicy::LocalOverrideWins] {
            let err = stack.resolve(&ns_a, &query, now, Some(&manifest_b), policy);
            prop_assert!(matches!(
                err,
                Err(NamespaceStackError::NamespaceMismatch { expected, found })
                    if expected == ns_a && found == ns_b
            ), "expected the asserted condition to hold");
        }
    }

    #[test]
    fn inspect_channel_updates_classifies_all_three_statuses_in_key_order(
        now in 100_u64..=5_000_u64,
        prefix in "[a-z][a-z0-9]{1,8}",
    ) {
        let ns = LogicalGraphId::new([0x41; 32]);
        let official_allow = allow_single(OFFICIAL_SEED);

        let path_a = vec![prefix.clone(), "alpha".to_owned()];
        let path_b = vec![prefix.clone(), "beta".to_owned()];
        let path_c = vec![prefix, "gamma".to_owned()];

        let target_a = LogicalObjectId::new([0x51; 32]);
        let target_b_old = LogicalObjectId::new([0x52; 32]);
        let target_b_new = LogicalObjectId::new([0x53; 32]);
        let target_c = LogicalObjectId::new([0x54; 32]);

        let official_a = sign_binding(
            OFFICIAL_SEED,
            ns,
            &path_a,
            BindingComparison::Exact,
            target_a,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?;
        let pin_b_old = sign_binding(
            OFFICIAL_SEED,
            ns,
            &path_b,
            BindingComparison::Exact,
            target_b_old,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?;
        let official_b_new = sign_binding(
            OFFICIAL_SEED,
            ns,
            &path_b,
            BindingComparison::Exact,
            target_b_new,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(200),
        )?;
        let pin_c_only = sign_binding(
            OFFICIAL_SEED,
            ns,
            &path_c,
            BindingComparison::Exact,
            target_c,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(100),
        )?;

        let mut manifest = PinnedBuildManifest::new(ns);
        // Insert out of alphabetical order to verify deterministic report ordering
        manifest
            .pin_binding(&pin_c_only)
            .map_err(|err| TestCaseError::fail(format!("pin c failed: {err}")))?;
        manifest
            .pin_binding(&pin_b_old)
            .map_err(|err| TestCaseError::fail(format!("pin b failed: {err}")))?;
        manifest
            .pin_binding(&official_a)
            .map_err(|err| TestCaseError::fail(format!("pin a failed: {err}")))?;

        let official_bindings = [official_a, official_b_new];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &official_bindings,
            authorized_publishers: &official_allow,
        });

        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .map_err(|err| TestCaseError::fail(format!("inspect_channel_updates failed: {err}")))?;
        prop_assert_eq!(reports.len(), 3);
        prop_assert_eq!(&reports[0].channel_update, &ChannelUpdateStatus::UpToDate);
        prop_assert!(matches!(
            reports[1].channel_update,
            ChannelUpdateStatus::UpdateAvailable(_)
        ));
        prop_assert_eq!(
            &reports[2].channel_update,
            &ChannelUpdateStatus::NoChannelBinding
        );
    }
}
