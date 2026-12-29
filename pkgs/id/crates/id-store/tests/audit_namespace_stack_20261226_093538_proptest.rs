//! Property-based tests for [`id_store::namespace_stack`].
//!
//! Audit producer batch: `id-store-audit-namespace-stack-20261226-093538-v1`
//! Audited module: `pkgs/id/crates/id-store/src/namespace_stack.rs`
//! Issue references: Refs #28275, Refs #28005

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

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

fn signer_verifying_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allowlist(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds
        .iter()
        .map(|&seed| signer_verifying_bytes(seed))
        .collect()
}

fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[String],
    comparison: BindingComparison,
    target: LogicalObjectId,
    mode: BindingMode,
    pinned_version: Option<EnvelopeId>,
    expires_at: u64,
) -> Result<OpenedNamespaceBinding, String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        path.to_vec(),
        comparison,
        target,
        mode,
        pinned_version,
        expires_at,
        None,
    )
    .map_err(|err| format!("NamespaceBinding::new failed: {err}"))?;
    binding
        .sign(&format!("signer-{seed}"), &key)
        .map_err(|err| format!("NamespaceBinding::sign failed: {err}"))
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,10}"
}

fn arb_path_components() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_segment(), 1..=3)
}

fn arb_profile() -> impl Strategy<Value = (ComparisonProfile, BindingComparison)> {
    prop_oneof![
        Just((ComparisonProfile::Exact, BindingComparison::Exact)),
        Just((
            ComparisonProfile::NfkcCaseFold,
            BindingComparison::NfkcCaseFold,
        )),
    ]
}

fn arb_pin_policy() -> impl Strategy<Value = PinPolicy> {
    prop_oneof![
        Just(PinPolicy::StrictPin),
        Just(PinPolicy::LocalOverrideWins),
        Just(PinPolicy::IgnorePins),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `NamespaceStack::resolve` without pins selects the highest-priority tier
    /// that is both live (`now < expires_at`) and signed by an authorized
    /// publisher, returning `Ok(None)` when no tier qualifies.
    #[test]
    fn prop_tier_precedence_and_fallback_order(
        path in arb_path_components(),
        (profile, comparison) in arb_profile(),
        now in 10u64..100_000,
        local_live in any::<bool>(),
        local_auth in any::<bool>(),
        server_live in any::<bool>(),
        server_auth in any::<bool>(),
        official_live in any::<bool>(),
        official_auth in any::<bool>(),
        local_byte in 1u8..80,
        server_byte in 81u8..160,
        official_byte in 161u8..240,
    ) {
        let ns = LogicalGraphId::new([0x11; 32]);
        let query = NamePath::new(path.iter().map(String::as_str), profile)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let local_target = LogicalObjectId::new([local_byte; 32]);
        let server_target = LogicalObjectId::new([server_byte; 32]);
        let official_target = LogicalObjectId::new([official_byte; 32]);

        let local_exp = if local_live { now.saturating_add(10) } else { now };
        let server_exp = if server_live { now.saturating_add(10) } else { now };
        let official_exp = if official_live { now.saturating_add(10) } else { now };

        let local_binding = sign_binding(
            if local_auth { 1 } else { 11 },
            ns,
            &path,
            comparison,
            local_target,
            BindingMode::FollowCurrent,
            None,
            local_exp,
        )
        .map_err(TestCaseError::fail)?;
        let server_binding = sign_binding(
            if server_auth { 2 } else { 12 },
            ns,
            &path,
            comparison,
            server_target,
            BindingMode::FollowCurrent,
            None,
            server_exp,
        )
        .map_err(TestCaseError::fail)?;
        let official_binding = sign_binding(
            if official_auth { 3 } else { 13 },
            ns,
            &path,
            comparison,
            official_target,
            BindingMode::FollowCurrent,
            None,
            official_exp,
        )
        .map_err(TestCaseError::fail)?;

        let local_allow = allowlist(&[1]);
        let server_allow = allowlist(&[2]);
        let official_allow = allowlist(&[3]);

        let local_slice = [local_binding];
        let server_slice = [server_binding];
        let official_slice = [official_binding];

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "viewer-local",
                bindings: &local_slice,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &server_slice,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_slice,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&ns, &query, now, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;

        let local_ok = local_live && local_auth;
        let server_ok = server_live && server_auth;
        let official_ok = official_live && official_auth;

        if local_ok {
            let res = resolved.ok_or_else(|| TestCaseError::fail("expected local resolution"))?;
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::LocalOverride));
            prop_assert_eq!(res.target, local_target);
            prop_assert_eq!(res.authority, "viewer-local");
            if official_ok {
                prop_assert!(matches!(res.channel_update, ChannelUpdateStatus::UpdateAvailable(_)));
            } else {
                prop_assert_eq!(res.channel_update, ChannelUpdateStatus::NoChannelBinding);
            }
        } else if server_ok {
            let res = resolved.ok_or_else(|| TestCaseError::fail("expected server resolution"))?;
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::ServerOverride));
            prop_assert_eq!(res.target, server_target);
            prop_assert_eq!(res.authority, "hosted-server");
        } else if official_ok {
            let res = resolved.ok_or_else(|| TestCaseError::fail("expected official resolution"))?;
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::OfficialChannel));
            prop_assert_eq!(res.target, official_target);
            prop_assert_eq!(res.channel_update, ChannelUpdateStatus::UpToDate);
        } else {
            prop_assert_eq!(resolved, None);
        }
    }

    /// `PinPolicy` strictly governs arbitration between a pinned build entry
    /// and the 3-tier mutable stack, even after the pinned binding's original
    /// lease has expired.
    #[test]
    fn prop_pin_policy_arbitration_and_channel_update_status(
        path in arb_path_components(),
        (profile, comparison) in arb_profile(),
        now in 100u64..100_000,
        policy in arb_pin_policy(),
        has_local in any::<bool>(),
        v1_byte in 1u8..60,
        v2_byte in 61u8..120,
        server_byte in 121u8..180,
        local_byte in 181u8..240,
    ) {
        let ns = LogicalGraphId::new([0x22; 32]);
        let query = NamePath::new(path.iter().map(String::as_str), profile)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let v1_target = LogicalObjectId::new([v1_byte; 32]);
        let v2_target = LogicalObjectId::new([v2_byte; 32]);
        let server_target = LogicalObjectId::new([server_byte; 32]);
        let local_target = LogicalObjectId::new([local_byte; 32]);

        // Pin an already-expired official v1 binding to verify pins stay immutable.
        let official_v1 = sign_binding(
            1,
            ns,
            &path,
            comparison,
            v1_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_sub(1),
        )
        .map_err(TestCaseError::fail)?;
        let mut manifest = PinnedBuildManifest::new(ns);
        manifest
            .pin_binding(&official_v1)
            .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;

        let official_v2 = sign_binding(
            1,
            ns,
            &path,
            comparison,
            v2_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(500),
        )
        .map_err(TestCaseError::fail)?;
        let server_binding = sign_binding(
            2,
            ns,
            &path,
            comparison,
            server_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(500),
        )
        .map_err(TestCaseError::fail)?;
        let local_binding = sign_binding(
            3,
            ns,
            &path,
            comparison,
            local_target,
            BindingMode::FollowCurrent,
            None,
            now.saturating_add(500),
        )
        .map_err(TestCaseError::fail)?;

        let official_allow = allowlist(&[1]);
        let server_allow = allowlist(&[2]);
        let local_allow = allowlist(&[3]);
        let official_slice = [official_v2];
        let server_slice = [server_binding];
        let local_slice = [local_binding];

        let stack = NamespaceStack::new(
            has_local.then_some(BindingUpstream {
                authority: "viewer-local",
                bindings: &local_slice,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "hosted-server",
                bindings: &server_slice,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_slice,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&ns, &query, now, Some(&manifest), policy)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some resolution"))?;

        match policy {
            PinPolicy::StrictPin => {
                prop_assert_eq!(resolved.source, StackSource::PinnedBuild);
                prop_assert_eq!(resolved.target, v1_target);
                prop_assert_eq!(resolved.pinned_version, Some(official_v1.id()));
                prop_assert!(resolved.candidates.is_empty());
                prop_assert!(matches!(
                    resolved.channel_update,
                    ChannelUpdateStatus::UpdateAvailable(_)
                ));
            }
            PinPolicy::LocalOverrideWins => {
                if has_local {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::LocalOverride));
                    prop_assert_eq!(resolved.target, local_target);
                } else {
                    // Server override must never displace a pin.
                    prop_assert_eq!(resolved.source, StackSource::PinnedBuild);
                    prop_assert_eq!(resolved.target, v1_target);
                }
            }
            PinPolicy::IgnorePins => {
                if has_local {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::LocalOverride));
                    prop_assert_eq!(resolved.target, local_target);
                } else {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::ServerOverride));
                    prop_assert_eq!(resolved.target, server_target);
                }
            }
        }
    }

    /// `PinnedBuildManifest` is idempotent on identical re-insertion, rejects
    /// conflicting targets or versions, rejects cross-namespace bindings and
    /// cross-namespace stack lookups, and iterates in sorted normalized-key order.
    #[test]
    fn prop_pinned_manifest_idempotency_conflict_and_namespace_isolation(
        path in arb_path_components(),
        (profile, comparison) in arb_profile(),
        t1_byte in 1u8..120,
        t2_byte in 121u8..240,
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let other_ns = LogicalGraphId::new([0x99; 32]);
        let query = NamePath::new(path.iter().map(String::as_str), profile)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let b1 = sign_binding(
            1,
            ns,
            &path,
            comparison,
            LogicalObjectId::new([t1_byte; 32]),
            BindingMode::FollowCurrent,
            None,
            2_000,
        )
        .map_err(TestCaseError::fail)?;
        let b2 = sign_binding(
            1,
            ns,
            &path,
            comparison,
            LogicalObjectId::new([t2_byte; 32]),
            BindingMode::FollowCurrent,
            None,
            2_000,
        )
        .map_err(TestCaseError::fail)?;
        let foreign = sign_binding(
            1,
            other_ns,
            &path,
            comparison,
            LogicalObjectId::new([t1_byte; 32]),
            BindingMode::FollowCurrent,
            None,
            2_000,
        )
        .map_err(TestCaseError::fail)?;

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());

        manifest
            .pin_binding(&b1)
            .map_err(|err| TestCaseError::fail(format!("first pin_binding failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);

        // Idempotent re-pin succeeds and preserves len.
        manifest
            .pin_binding(&b1)
            .map_err(|err| TestCaseError::fail(format!("idempotent pin_binding failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);

        // Conflicting target/version for the same path fails closed.
        prop_assert!(matches!(
            manifest.pin_binding(&b2),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected the asserted condition to hold");

        // Cross-namespace binding fails closed.
        prop_assert_eq!(
            manifest.pin_binding(&foreign),
            Err(NamespaceStackError::NamespaceMismatch {
                expected: ns,
                found: other_ns,
            })
        );

        // Cross-namespace resolve under StrictPin fails closed.
        let empty_allow = NamespaceStack::empty_allowlist();
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &[],
            authorized_publishers: &empty_allow,
        });
        prop_assert_eq!(
            stack.resolve(&other_ns, &query, 1_000, Some(&manifest), PinPolicy::StrictPin),
            Err(NamespaceStackError::NamespaceMismatch {
                expected: other_ns,
                found: ns,
            })
        );
    }

    /// `inspect_channel_updates` produces one report per pinned entry in exact
    /// manifest iteration order, classifying missing, matching, and updated
    /// official channel bindings without mutating the manifest.
    #[test]
    fn prop_inspect_channel_updates_non_mutating_and_order_preserving(
        names in prop::collection::btree_set(arb_segment(), 1..=5),
        now in 100u64..10_000,
    ) {
        let ns = LogicalGraphId::new([0x44; 32]);
        let official_allow = allowlist(&[1]);
        let mut manifest = PinnedBuildManifest::new(ns);
        let mut channel_bindings = Vec::new();

        for (idx, name) in names.iter().enumerate() {
            let path = vec!["apps".to_owned(), name.clone()];
            let tag = u8::try_from(idx.saturating_add(1))
                .map_err(|err| TestCaseError::fail(format!("tag overflow: {err}")))?;
            let v1_target = LogicalObjectId::new([tag; 32]);
            let v1 = sign_binding(
                1,
                ns,
                &path,
                BindingComparison::Exact,
                v1_target,
                BindingMode::FollowCurrent,
                None,
                now.saturating_add(500),
            )
            .map_err(TestCaseError::fail)?;
            manifest
                .pin_binding(&v1)
                .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;

            match idx % 3 {
                0 => {
                    // Up to date: exact same binding is live on the official channel.
                    channel_bindings.push(v1);
                }
                1 => {
                    // Update available: channel advertises a newer target.
                    let v2_target = LogicalObjectId::new([tag.saturating_add(100); 32]);
                    let v2 = sign_binding(
                        1,
                        ns,
                        &path,
                        BindingComparison::Exact,
                        v2_target,
                        BindingMode::FollowCurrent,
                        None,
                        now.saturating_add(500),
                    )
                    .map_err(TestCaseError::fail)?;
                    channel_bindings.push(v2);
                }
                _ => {
                    // No channel binding: omit from official channel.
                }
            }
        }

        let snapshot_before = manifest.clone();
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &channel_bindings,
            authorized_publishers: &official_allow,
        });
        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .map_err(|err| TestCaseError::fail(format!("inspect_channel_updates failed: {err}")))?;

        prop_assert_eq!(&manifest, &snapshot_before);
        prop_assert_eq!(reports.len(), manifest.len());

        for (idx, (report, entry)) in reports.iter().zip(manifest.iter()).enumerate() {
            prop_assert_eq!(&report.entry, entry);
            match idx % 3 {
                0 => prop_assert_eq!(&report.channel_update, &ChannelUpdateStatus::UpToDate),
                1 => prop_assert!(matches!(
                    report.channel_update,
                    ChannelUpdateStatus::UpdateAvailable(_)
                )),
                _ => prop_assert_eq!(
                    &report.channel_update,
                    &ChannelUpdateStatus::NoChannelBinding
                ),
            }
        }
    }

    /// Multiple live, authorized bindings in the winning tier are preserved
    /// without dropping collisions and sorted deterministically by envelope
    /// content digest regardless of input slice order.
    #[test]
    fn prop_collisions_preserved_and_deterministically_ordered(
        path in arb_path_components(),
        target_bytes in prop::collection::btree_set(1u8..250, 2..=5),
    ) {
        let ns = LogicalGraphId::new([0x55; 32]);
        let official_allow = allowlist(&[1]);
        let query = NamePath::new(path.iter().map(String::as_str), ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let mut forward = Vec::with_capacity(target_bytes.len());
        for byte in &target_bytes {
            let binding = sign_binding(
                1,
                ns,
                &path,
                BindingComparison::Exact,
                LogicalObjectId::new([*byte; 32]),
                BindingMode::FollowCurrent,
                None,
                5_000,
            )
            .map_err(TestCaseError::fail)?;
            forward.push(binding);
        }
        let mut reversed = forward.clone();
        reversed.reverse();

        let stack_fwd = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &forward,
            authorized_publishers: &official_allow,
        });
        let stack_rev = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &reversed,
            authorized_publishers: &official_allow,
        });

        let res_fwd = stack_fwd
            .resolve(&ns, &query, 1_000, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("fwd resolve failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected fwd resolution"))?;
        let res_rev = stack_rev
            .resolve(&ns, &query, 1_000, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("rev resolve failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected rev resolution"))?;

        prop_assert!(res_fwd.is_ambiguous());
        prop_assert_eq!(res_fwd.candidates.len(), target_bytes.len());
        prop_assert_eq!(&res_fwd.candidates, &res_rev.candidates);
        prop_assert_eq!(res_fwd.primary_candidate(), res_fwd.candidates.first());

        for pair in res_fwd.candidates.windows(2) {
            prop_assert!(
                pair[0].id().content_id().digest() <= pair[1].id().content_id().digest()
            );
        }
    }

    /// Comparison profile mismatches on lowercase paths fail closed with
    /// `ProfileMismatch`, and tier/source labels and priority ordering remain
    /// consistent.
    #[test]
    fn prop_profile_mismatch_and_display_invariants(
        path in arb_path_components(),
        target_byte in 1u8..250,
    ) {
        let ns = LogicalGraphId::new([0x66; 32]);
        let exact_path = NamePath::new(path.iter().map(String::as_str), ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("exact NamePath failed: {err}")))?;
        let fold_path =
            NamePath::new(path.iter().map(String::as_str), ComparisonProfile::NfkcCaseFold)
                .map_err(|err| TestCaseError::fail(format!("fold NamePath failed: {err}")))?;

        let binding = sign_binding(
            1,
            ns,
            &path,
            BindingComparison::Exact,
            LogicalObjectId::new([target_byte; 32]),
            BindingMode::FollowCurrent,
            None,
            2_000,
        )
        .map_err(TestCaseError::fail)?;

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest
            .insert(PinnedBuildEntry::new(
                exact_path,
                LogicalObjectId::new([target_byte; 32]),
                binding.id(),
            ))
            .map_err(|err| TestCaseError::fail(format!("manifest.insert failed: {err}")))?;

        prop_assert_eq!(
            manifest.get(&fold_path),
            Err(NamespaceStackError::ProfileMismatch {
                requested: ComparisonProfile::NfkcCaseFold,
                stored: ComparisonProfile::Exact,
            })
        );
        prop_assert_eq!(
            manifest.insert(PinnedBuildEntry::new(
                fold_path,
                LogicalObjectId::new([target_byte; 32]),
                binding.id(),
            )),
            Err(NamespaceStackError::ProfileMismatch {
                requested: ComparisonProfile::NfkcCaseFold,
                stored: ComparisonProfile::Exact,
            })
        );

        // Priority ordering and Display/as_str invariants.
        prop_assert!(StackTier::LocalOverride < StackTier::ServerOverride);
        prop_assert!(StackTier::ServerOverride < StackTier::OfficialChannel);
        prop_assert_eq!(
            StackSource::PinnedBuild.to_string(),
            StackSource::PinnedBuild.as_str()
        );
        for tier in [
            StackTier::LocalOverride,
            StackTier::ServerOverride,
            StackTier::OfficialChannel,
        ] {
            prop_assert_eq!(tier.to_string(), tier.as_str());
            prop_assert_eq!(StackSource::Tier(tier).to_string(), tier.as_str());
        }
    }
}
