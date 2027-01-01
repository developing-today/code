#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::namespace_stack` (Pass 5 Batch 14, 2026-12-31T15:57:59Z).
//!
//! Covers:
//! - `PinnedBuildManifest` idempotent insert, `ConflictingPin`, `ProfileMismatch`, and `NamespaceMismatch`.
//! - `NamespaceStack::resolve` tier precedence across `StrictPin`, `LocalOverrideWins`, and `IgnorePins`.
//! - `NamespaceStack::inspect_channel_updates` classification (`NoChannelBinding`, `UpToDate`, `UpdateAvailable`).
//! - `StackTier` and `StackSource` label uniqueness and `Display` consistency.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::namespace_binding_resolution::BindingUpstream;
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, NamespaceStackError, PinPolicy, PinnedBuildEntry,
    PinnedBuildManifest, StackSource, StackTier,
};
use proptest::prelude::*;

fn signer_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allow(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&seed| signer_bytes(seed)).collect()
}

fn env_id(tag: u8) -> EnvelopeId {
    let content_id = ContentId::of_bytes(HashProfile::RawBlake3_256, &[tag])
        .expect("raw-blake3-256 digest of any bytes succeeds");
    EnvelopeId::from_content_id(content_id)
}

fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[&str],
    comparison: BindingComparison,
    target: LogicalObjectId,
    mode: BindingMode,
    pinned_version: Option<EnvelopeId>,
    expires_at: u64,
) -> Result<OpenedNamespaceBinding, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        path.iter().map(|part| (*part).to_owned()).collect(),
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

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,10}"
}

proptest! {
    #[test]
    fn pinned_build_manifest_idempotent_insert_and_conflict_rejection(
        ns_byte in 1u8..200u8,
        seg_a in arb_segment(),
        seg_b in arb_segment(),
        t1 in 1u8..120u8,
        t2 in 121u8..=255u8,
        v1 in 1u8..120u8,
        v2 in 121u8..=255u8,
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let other_ns = LogicalGraphId::new([ns_byte.wrapping_add(1); 32]);
        let path_exact = NamePath::new([seg_a.as_str(), seg_b.as_str()], ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
        let path_fold =
            NamePath::new([seg_a.as_str(), seg_b.as_str()], ComparisonProfile::NfkcCaseFold)
                .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());
        prop_assert_eq!(manifest.len(), 0);
        prop_assert_eq!(manifest.namespace_id(), &ns);

        let entry = PinnedBuildEntry::new(path_exact.clone(), LogicalObjectId::new([t1; 32]), env_id(v1));
        manifest
            .insert(entry.clone())
            .map_err(|err| TestCaseError::fail(format!("initial insert failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);
        prop_assert!(!manifest.is_empty());

        // Re-inserting an identical entry is idempotent
        manifest
            .insert(entry.clone())
            .map_err(|err| TestCaseError::fail(format!("idempotent insert failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);

        let fetched = manifest
            .get(&path_exact)
            .map_err(|err| TestCaseError::fail(format!("manifest.get failed: {err}")))?;
        prop_assert_eq!(fetched, Some(&entry));

        // Different target or version under same key returns ConflictingPin
        let conflict_target =
            PinnedBuildEntry::new(path_exact.clone(), LogicalObjectId::new([t2; 32]), env_id(v1));
        let conflict_target_res = manifest.insert(conflict_target);
        let is_conflicting_pin = matches!(
            conflict_target_res,
            Err(NamespaceStackError::ConflictingPin { .. })
        );
        prop_assert!(is_conflicting_pin);
        let conflict_ver =
            PinnedBuildEntry::new(path_exact, LogicalObjectId::new([t1; 32]), env_id(v2));
        let conflict_ver_res = manifest.insert(conflict_ver);
        let is_conflicting_pin = matches!(
            conflict_ver_res,
            Err(NamespaceStackError::ConflictingPin { .. })
        );
        prop_assert!(is_conflicting_pin);

        // Querying or inserting under mismatched ComparisonProfile returns ProfileMismatch
        prop_assert_eq!(
            manifest.get(&path_fold),
            Err(NamespaceStackError::ProfileMismatch {
                requested: ComparisonProfile::NfkcCaseFold,
                stored: ComparisonProfile::Exact,
            })
        );

        // Pinning a binding from another namespace returns NamespaceMismatch
        let foreign_binding = sign_binding(
            1,
            other_ns,
            &[seg_a.as_str(), seg_b.as_str()],
            BindingComparison::Exact,
            LogicalObjectId::new([t1; 32]),
            BindingMode::FollowCurrent,
            None,
            2_000,
        )?;
        prop_assert_eq!(
            manifest.pin_binding(&foreign_binding),
            Err(NamespaceStackError::NamespaceMismatch {
                expected: ns,
                found: other_ns,
            })
        );
    }

    #[test]
    fn resolve_respects_pin_policy_precedence_and_namespace_isolation(
        ns_byte in 1u8..200u8,
        seg in arb_segment(),
        has_local in any::<bool>(),
        has_server in any::<bool>(),
        policy in prop_oneof![
            Just(PinPolicy::StrictPin),
            Just(PinPolicy::LocalOverrideWins),
            Just(PinPolicy::IgnorePins),
        ],
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let other_ns = LogicalGraphId::new([ns_byte.wrapping_add(1); 32]);
        let now = 1_000u64;
        let path_parts = ["apps", seg.as_str()];
        let query = NamePath::new(path_parts, ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        let official_allow = allow(&[1]);
        let server_allow = allow(&[2]);
        let local_allow = allow(&[3]);

        let official_target = LogicalObjectId::new([0x10; 32]);
        let server_target = LogicalObjectId::new([0x20; 32]);
        let local_target = LogicalObjectId::new([0x30; 32]);
        let pin_target = LogicalObjectId::new([0x40; 32]);

        let official_b = [sign_binding(
            1,
            ns,
            &path_parts,
            BindingComparison::Exact,
            official_target,
            BindingMode::FollowCurrent,
            None,
            now + 500,
        )?];
        let server_b = [sign_binding(
            2,
            ns,
            &path_parts,
            BindingComparison::Exact,
            server_target,
            BindingMode::FollowCurrent,
            None,
            now + 500,
        )?];
        let local_b = [sign_binding(
            3,
            ns,
            &path_parts,
            BindingComparison::Exact,
            local_target,
            BindingMode::FollowCurrent,
            None,
            now + 500,
        )?];

        let stack = NamespaceStack::new(
            has_local.then_some(BindingUpstream {
                authority: "local-override",
                bindings: &local_b,
                authorized_publishers: &local_allow,
            }),
            has_server.then_some(BindingUpstream {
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

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest
            .insert(PinnedBuildEntry::new(query.clone(), pin_target, env_id(99)))
            .map_err(|err| TestCaseError::fail(format!("manifest.insert failed: {err}")))?;

        let resolved = stack
            .resolve(&ns, &query, now, Some(&manifest), policy)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(StackResolution)"))?;

        match policy {
            PinPolicy::StrictPin => {
                prop_assert_eq!(resolved.source, StackSource::PinnedBuild);
                prop_assert_eq!(resolved.target, pin_target);
                prop_assert!(resolved.candidates.is_empty());
                prop_assert!(!resolved.is_ambiguous());
            }
            PinPolicy::LocalOverrideWins => {
                if has_local {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::LocalOverride));
                    prop_assert_eq!(resolved.target, local_target);
                } else {
                    prop_assert_eq!(resolved.source, StackSource::PinnedBuild);
                    prop_assert_eq!(resolved.target, pin_target);
                }
            }
            PinPolicy::IgnorePins => {
                if has_local {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::LocalOverride));
                    prop_assert_eq!(resolved.target, local_target);
                } else if has_server {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::ServerOverride));
                    prop_assert_eq!(resolved.target, server_target);
                } else {
                    prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::OfficialChannel));
                    prop_assert_eq!(resolved.target, official_target);
                    prop_assert_eq!(resolved.channel_update, ChannelUpdateStatus::UpToDate);
                }
            }
        }

        // Foreign manifest must fail closed under StrictPin / LocalOverrideWins
        let foreign_manifest = PinnedBuildManifest::new(other_ns);
        let foreign_res = stack.resolve(&ns, &query, now, Some(&foreign_manifest), policy);
        if matches!(policy, PinPolicy::StrictPin | PinPolicy::LocalOverrideWins) {
            prop_assert_eq!(
                foreign_res,
                Err(NamespaceStackError::NamespaceMismatch {
                    expected: ns,
                    found: other_ns,
                })
            );
        } else {
            prop_assert!(foreign_res.is_ok());
        }
    }

    #[test]
    fn inspect_channel_updates_classifies_all_three_statuses(
        seg in arb_segment(),
        mode in 0u8..3u8,
    ) {
        let ns = LogicalGraphId::new([0x55; 32]);
        let now = 1_000u64;
        let path_parts = ["pkg", seg.as_str()];
        let query = NamePath::new(path_parts, ComparisonProfile::Exact)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
        let official_allow = allow(&[1]);

        let target_a = LogicalObjectId::new([0xAA; 32]);
        let target_b = LogicalObjectId::new([0xBB; 32]);

        let binding = sign_binding(
            1,
            ns,
            &path_parts,
            BindingComparison::Exact,
            if mode == 2 { target_b } else { target_a },
            BindingMode::FollowCurrent,
            None,
            if mode == 0 { now - 1 } else { now + 500 },
        )?;
        let binding_id = binding.id();
        let bindings = [binding];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &bindings,
            authorized_publishers: &official_allow,
        });

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest
            .insert(PinnedBuildEntry::new(query, target_a, binding_id))
            .map_err(|err| TestCaseError::fail(format!("manifest.insert failed: {err}")))?;

        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .map_err(|err| TestCaseError::fail(format!("inspect_channel_updates failed: {err}")))?;
        prop_assert_eq!(reports.len(), 1);
        match mode {
            0 => {
                let is_no_channel_binding = matches!(
                    reports[0].channel_update,
                    ChannelUpdateStatus::NoChannelBinding
                );
                prop_assert!(is_no_channel_binding);
            }
            1 => {
                let is_up_to_date =
                    matches!(reports[0].channel_update, ChannelUpdateStatus::UpToDate);
                prop_assert!(is_up_to_date);
            }
            _ => {
                let is_update_available = matches!(
                    reports[0].channel_update,
                    ChannelUpdateStatus::UpdateAvailable(_)
                );
                prop_assert!(is_update_available);
            }
        }

        // Verify distinct, stable labels across all StackTier and StackSource variants
        let labels: BTreeSet<&str> = [
            StackSource::PinnedBuild.as_str(),
            StackSource::Tier(StackTier::LocalOverride).as_str(),
            StackSource::Tier(StackTier::ServerOverride).as_str(),
            StackSource::Tier(StackTier::OfficialChannel).as_str(),
        ]
        .into_iter()
        .collect();
        prop_assert_eq!(labels.len(), 4);
        prop_assert_eq!(format!("{}", StackSource::PinnedBuild), "pinned-build");
        prop_assert_eq!(format!("{}", StackTier::OfficialChannel), "official-channel");
    }
}
