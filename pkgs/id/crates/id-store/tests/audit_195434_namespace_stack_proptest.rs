//! Property-based tests for `id_store::namespace_stack` 3-tier resolution and pinned manifests.
//!
//! Run `195434` (`Gemini` generic runtime, `2026-12-26T19:54:34Z` / `2026-12-26T13:54:34-06:00`).
//! Audits `pkgs/id/crates/id-store/src/namespace_stack.rs` (`Refs #4405, #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

/// `EnvelopeId` no longer has a raw-bytes constructor; the current path
/// wraps a `ContentId` built from an explicit profile and digest.
fn env_id(bytes: [u8; 32]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

fn signer_pk(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allowlist(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&s| signer_pk(s)).collect()
}

fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    components: &[String],
    comparison: BindingComparison,
    target: LogicalObjectId,
    pinned_version: Option<EnvelopeId>,
    expires_at: u64,
) -> OpenedNamespaceBinding {
    let key = SigningKey::from_bytes(&[seed; 32]);
    // Current contract: `BindingMode::Pinned` requires a pinned version at
    // construction; a binding without one is `FollowCurrent` (and
    // `pin_binding` still defaults its stored version to the envelope id).
    let mode = if pinned_version.is_some() {
        BindingMode::Pinned
    } else {
        BindingMode::FollowCurrent
    };
    NamespaceBinding::new(
        namespace_id,
        components.to_vec(),
        comparison,
        target,
        mode,
        pinned_version,
        expires_at,
        None,
    )
    .expect("valid NamespaceBinding")
    .sign(&format!("signer-{seed}"), &key)
    .expect("signing must succeed")
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}"
}

fn arb_path_components() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_segment(), 1..=3)
}

fn arb_profile() -> impl Strategy<Value = ComparisonProfile> {
    prop_oneof![
        Just(ComparisonProfile::Exact),
        Just(ComparisonProfile::NfkcCaseFold),
    ]
}

fn to_binding_comparison(profile: ComparisonProfile) -> BindingComparison {
    match profile {
        ComparisonProfile::Exact => BindingComparison::Exact,
        ComparisonProfile::NfkcCaseFold => BindingComparison::NfkcCaseFold,
    }
}

fn arb_pin_policy() -> impl Strategy<Value = PinPolicy> {
    prop_oneof![
        Just(PinPolicy::StrictPin),
        Just(PinPolicy::LocalOverrideWins),
        Just(PinPolicy::IgnorePins),
    ]
}

proptest! {
    #[test]
    fn manifest_insert_is_idempotent_and_rejects_conflicts_and_profile_mismatch(
        ns_byte in any::<u8>(),
        components in arb_path_components(),
        profile in arb_profile(),
        t1 in any::<u8>(),
        t2 in any::<u8>(),
        v1 in any::<u8>(),
        v2 in any::<u8>(),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let path = NamePath::new(components.clone(), profile).expect("valid NamePath");
        let entry1 = PinnedBuildEntry::new(
            path.clone(),
            LogicalObjectId::new([t1; 32]),
            env_id([v1; 32]),
        );

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());
        manifest.insert(entry1.clone()).expect("first insert succeeds");
        prop_assert_eq!(manifest.len(), 1);

        // Identical re-insert is idempotent.
        manifest.insert(entry1.clone()).expect("duplicate identical pin is idempotent");
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.get(&path).expect("get succeeds"), Some(&entry1));

        // Differing target or version fails closed with ConflictingPin.
        if t1 != t2 || v1 != v2 {
            let conflicting = PinnedBuildEntry::new(
                path.clone(),
                LogicalObjectId::new([t2; 32]),
                env_id([v2; 32]),
            );
            let err = manifest.insert(conflicting).expect_err("conflicting pin must fail");
            prop_assert!(matches!(err, NamespaceStackError::ConflictingPin { .. }), "expected NamespaceStackError::ConflictingPin");
        }

        // Opposite comparison profile on identical normalized key fails closed.
        let other_profile = match profile {
            ComparisonProfile::Exact => ComparisonProfile::NfkcCaseFold,
            ComparisonProfile::NfkcCaseFold => ComparisonProfile::Exact,
        };
        let other_path = NamePath::new(components, other_profile).expect("valid NamePath");
        if other_path.comparison_key() == path.comparison_key() {
            let err = manifest.get(&other_path).expect_err("profile mismatch must fail");
            prop_assert!(matches!(
                err,
                NamespaceStackError::ProfileMismatch { requested, stored }
                    if requested == other_profile && stored == profile
            ), "expected NamespaceStackError::ProfileMismatch");
        }
    }

    #[test]
    fn pin_binding_rejects_foreign_namespace_and_defaults_version_to_envelope_id(
        ns_byte in 0u8..=250u8,
        components in arb_path_components(),
        target_byte in any::<u8>(),
        explicit_ver in prop::option::of(any::<u8>()),
    ) {
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let foreign_ns = LogicalGraphId::new([ns_byte.wrapping_add(1); 32]);
        let pinned_ver = explicit_ver.map(|b| env_id([b; 32]));

        let binding = sign_binding(
            1,
            ns,
            &components,
            BindingComparison::Exact,
            LogicalObjectId::new([target_byte; 32]),
            pinned_ver,
            5_000,
        );

        let mut foreign_manifest = PinnedBuildManifest::new(foreign_ns);
        let err = foreign_manifest
            .pin_binding(&binding)
            .expect_err("foreign namespace binding must be rejected");
        prop_assert!(matches!(
            err,
            NamespaceStackError::NamespaceMismatch { expected, found }
                if expected == foreign_ns && found == ns
        ), "expected NamespaceStackError::NamespaceMismatch");

        let mut manifest = PinnedBuildManifest::new(ns);
        manifest.pin_binding(&binding).expect("same-namespace pin_binding succeeds");
        let query = NamePath::new(components, ComparisonProfile::Exact).expect("valid NamePath");
        let stored = manifest
            .get(&query)
            .expect("get succeeds")
            .expect("entry present");
        prop_assert_eq!(stored.target, LogicalObjectId::new([target_byte; 32]));
        prop_assert_eq!(stored.pinned_version, pinned_ver.unwrap_or_else(|| binding.id()));
    }

    #[test]
    fn three_tier_precedence_respects_all_pin_policies(
        components in arb_path_components(),
        profile in arb_profile(),
        policy in arb_pin_policy(),
        has_pin in any::<bool>(),
        has_local in any::<bool>(),
        has_server in any::<bool>(),
        has_official in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x11; 32]);
        let now = 1_000u64;
        let query = NamePath::new(components.clone(), profile).expect("valid NamePath");
        let cmp = to_binding_comparison(profile);

        let official_allow = allowlist(&[1]);
        let server_allow = allowlist(&[2]);
        let local_allow = allowlist(&[3]);

        let official_vec = if has_official {
            vec![sign_binding(
                1,
                ns,
                &components,
                cmp,
                LogicalObjectId::new([0xA1; 32]),
                Some(env_id([0xE1; 32])),
                now + 500,
            )]
        } else {
            Vec::new()
        };
        let server_vec = if has_server {
            vec![sign_binding(
                2,
                ns,
                &components,
                cmp,
                LogicalObjectId::new([0xB1; 32]),
                Some(env_id([0xE2; 32])),
                now + 500,
            )]
        } else {
            Vec::new()
        };
        let local_vec = if has_local {
            vec![sign_binding(
                3,
                ns,
                &components,
                cmp,
                LogicalObjectId::new([0xC1; 32]),
                Some(env_id([0xE3; 32])),
                now + 500,
            )]
        } else {
            Vec::new()
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        if has_pin {
            manifest
                .insert(PinnedBuildEntry::new(
                    query.clone(),
                    LogicalObjectId::new([0xD1; 32]),
                    env_id([0xE4; 32]),
                ))
                .expect("insert pin");
        }

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local",
                bindings: &local_vec,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server",
                bindings: &server_vec,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official",
                bindings: &official_vec,
                authorized_publishers: &official_allow,
            },
        );

        let resolved = stack
            .resolve(&ns, &query, now, Some(&manifest), policy)
            .expect("resolve succeeds");

        let expected_source = match policy {
            PinPolicy::StrictPin => {
                if has_pin {
                    Some(StackSource::PinnedBuild)
                } else if has_local {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if has_server {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if has_official {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
            PinPolicy::LocalOverrideWins => {
                if has_local {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if has_pin {
                    Some(StackSource::PinnedBuild)
                } else if has_server {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if has_official {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
            PinPolicy::IgnorePins => {
                if has_local {
                    Some(StackSource::Tier(StackTier::LocalOverride))
                } else if has_server {
                    Some(StackSource::Tier(StackTier::ServerOverride))
                } else if has_official {
                    Some(StackSource::Tier(StackTier::OfficialChannel))
                } else {
                    None
                }
            }
        };

        prop_assert_eq!(resolved.as_ref().map(|r| r.source), expected_source);

        if let Some(res) = resolved {
            match (res.source, has_official) {
                (StackSource::Tier(StackTier::OfficialChannel), _) => {
                    prop_assert_eq!(res.channel_update, ChannelUpdateStatus::UpToDate);
                }
                (_, false) => {
                    prop_assert_eq!(res.channel_update, ChannelUpdateStatus::NoChannelBinding);
                }
                (_, true) => {
                    prop_assert!(matches!(
                        res.channel_update,
                        ChannelUpdateStatus::UpdateAvailable(_)
                    ));
                }
            }
        }
    }

    #[test]
    fn inspect_channel_updates_matches_manifest_entries_and_detects_up_to_date(
        components in arb_path_components(),
        same_target in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x22; 32]);
        let now = 2_000u64;
        let official_allow = allowlist(&[1]);
        let official_target = LogicalObjectId::new([0xA5; 32]);
        let official_ver = env_id([0xF5; 32]);
        let official_binding = sign_binding(
            1,
            ns,
            &components,
            BindingComparison::Exact,
            official_target,
            Some(official_ver),
            now + 100,
        );
        let official_slice = [official_binding];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            bindings: &official_slice,
            authorized_publishers: &official_allow,
        });

        let query = NamePath::new(components, ComparisonProfile::Exact).expect("valid NamePath");
        let mut manifest = PinnedBuildManifest::new(ns);
        let pin_target = if same_target {
            official_target
        } else {
            LogicalObjectId::new([0xA6; 32])
        };
        manifest
            .insert(PinnedBuildEntry::new(query, pin_target, official_ver))
            .expect("insert pin");

        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .expect("inspect succeeds");
        prop_assert_eq!(reports.len(), 1);
        if same_target {
            prop_assert_eq!(&reports[0].channel_update, &ChannelUpdateStatus::UpToDate);
        } else {
            prop_assert!(matches!(
                reports[0].channel_update,
                ChannelUpdateStatus::UpdateAvailable(_)
            ));
        }
    }
}

#[test]
fn stack_tier_ordering_and_labels_are_stable() {
    assert!(StackTier::LocalOverride < StackTier::ServerOverride);
    assert!(StackTier::ServerOverride < StackTier::OfficialChannel);
    assert_eq!(StackTier::LocalOverride.to_string(), "local-override");
    assert_eq!(StackTier::ServerOverride.to_string(), "server-override");
    assert_eq!(StackTier::OfficialChannel.to_string(), "official-channel");
    assert_eq!(StackSource::PinnedBuild.to_string(), "pinned-build");
    assert!(NamespaceStack::empty_allowlist().is_empty());
}
