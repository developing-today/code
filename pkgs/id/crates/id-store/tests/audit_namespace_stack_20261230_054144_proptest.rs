//! Property-based audit tests for `id_store::namespace_stack`.
//!
//! Covers:
//! - `StackTier`, `StackSource`, and `PinPolicy` ordering, labels, and defaults
//! - `PinnedBuildManifest` insert idempotence, conflict rejection, profile
//!   mismatch rejection, and `pin_binding` namespace isolation
//! - 3-tier `NamespaceStack::resolve` precedence across `StrictPin`,
//!   `LocalOverrideWins`, and `IgnorePins`
//! - `ChannelUpdateStatus` classification and `inspect_channel_updates`
//! - Fallthrough when higher-tier overrides are unauthorized or expired
//!
//! Refs #28275, #28005, #4405.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding, OpenedNamespaceBinding,
};
use id_core::signed_envelope::LogicalGraphId;
use id_store::name_candidates::{ComparisonProfile, NamePath};
use id_store::namespace_binding_resolution::BindingUpstream;
use id_store::namespace_stack::{
    ChannelUpdateStatus, NamespaceStack, NamespaceStackError, PinPolicy, PinnedBuildEntry,
    PinnedBuildManifest, StackSource, StackTier,
};
use proptest::prelude::*;

fn signer_pubkey(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allowlist(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&seed| signer_pubkey(seed)).collect()
}

fn sign_test_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    segment: &str,
    comparison: BindingComparison,
    target_byte: u8,
    expires_at: u64,
) -> Option<OpenedNamespaceBinding> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        vec!["apps".to_owned(), segment.to_owned()],
        comparison,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        None,
        expires_at,
        None,
    )
    .ok()?;
    binding.sign(&format!("signer-{seed}"), &key).ok()
}

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,11}"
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
    fn prop_stack_tier_and_source_labels_and_ordering(_dummy in any::<u8>()) {
        prop_assert!(StackTier::LocalOverride < StackTier::ServerOverride);
        prop_assert!(StackTier::ServerOverride < StackTier::OfficialChannel);
        prop_assert_eq!(PinPolicy::default(), PinPolicy::StrictPin);

        let tiers = [
            StackTier::LocalOverride,
            StackTier::ServerOverride,
            StackTier::OfficialChannel,
        ];
        let mut labels = BTreeSet::new();
        for tier in tiers {
            prop_assert!(!tier.as_str().is_empty());
            prop_assert_eq!(format!("{tier}"), tier.as_str());
            let src = StackSource::Tier(tier);
            prop_assert_eq!(src.as_str(), tier.as_str());
            prop_assert_eq!(format!("{src}"), tier.as_str());
            labels.insert(tier.as_str());
        }
        prop_assert_eq!(labels.len(), 3);
        prop_assert!(!labels.contains(StackSource::PinnedBuild.as_str()));
        prop_assert_eq!(
            format!("{}", StackSource::PinnedBuild),
            StackSource::PinnedBuild.as_str()
        );
    }

    #[test]
    fn prop_pinned_build_manifest_insert_conflict_and_profile_mismatch(
        ns_byte in any::<u8>(),
        seg in arb_segment(),
        target_a in any::<u8>(),
        target_b in any::<u8>(),
    ) {
        prop_assume!(target_a != target_b);
        let ns = LogicalGraphId::new([ns_byte; 32]);
        let Some(b_a) = sign_test_binding(1, ns, &seg, BindingComparison::Exact, target_a, 2_000) else {
            prop_assert!(false, "binding A must sign");
            return Ok(());
        };
        let Some(b_b) = sign_test_binding(2, ns, &seg, BindingComparison::Exact, target_b, 2_000) else {
            prop_assert!(false, "binding B must sign");
            return Ok(());
        };
        let Ok(exact_path) = NamePath::new(["apps", seg.as_str()], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid exact path");
            return Ok(());
        };
        let Ok(fold_path) = NamePath::new(["apps", seg.as_str()], ComparisonProfile::NfkcCaseFold) else {
            prop_assert!(false, "valid fold path");
            return Ok(());
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert!(manifest.is_empty());
        prop_assert_eq!(manifest.len(), 0);
        prop_assert_eq!(manifest.namespace_id(), &ns);

        let entry_a = PinnedBuildEntry::new(
            exact_path.clone(),
            LogicalObjectId::new([target_a; 32]),
            b_a.id(),
        );
        prop_assert_eq!(manifest.insert(entry_a.clone()), Ok(()));
        prop_assert!(!manifest.is_empty());
        prop_assert_eq!(manifest.len(), 1);

        // Re-inserting identical pin is idempotent.
        prop_assert_eq!(manifest.insert(entry_a.clone()), Ok(()));
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.get(&exact_path), Ok(Some(&entry_a)));

        // Conflicting target under same key and profile is rejected.
        let entry_conflict = PinnedBuildEntry::new(
            exact_path.clone(),
            LogicalObjectId::new([target_b; 32]),
            b_b.id(),
        );
        prop_assert!(matches!(
            manifest.insert(entry_conflict),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected the conflicting pin to be refused");
        prop_assert_eq!(manifest.get(&exact_path), Ok(Some(&entry_a)));

        // Opposite ComparisonProfile returns ProfileMismatch on both insert and get.
        let entry_wrong_profile = PinnedBuildEntry::new(
            fold_path.clone(),
            LogicalObjectId::new([target_a; 32]),
            b_a.id(),
        );
        prop_assert_eq!(
            manifest.insert(entry_wrong_profile),
            Err(NamespaceStackError::ProfileMismatch {
                requested: ComparisonProfile::NfkcCaseFold,
                stored: ComparisonProfile::Exact,
            })
        );
        prop_assert_eq!(
            manifest.get(&fold_path),
            Err(NamespaceStackError::ProfileMismatch {
                requested: ComparisonProfile::NfkcCaseFold,
                stored: ComparisonProfile::Exact,
            })
        );
    }

    #[test]
    fn prop_pin_binding_enforces_namespace_isolation(
        ns_a_byte in any::<u8>(),
        ns_b_byte in any::<u8>(),
        seg in arb_segment(),
        target_byte in any::<u8>(),
    ) {
        prop_assume!(ns_a_byte != ns_b_byte);
        let ns_a = LogicalGraphId::new([ns_a_byte; 32]);
        let ns_b = LogicalGraphId::new([ns_b_byte; 32]);
        let Some(foreign) = sign_test_binding(1, ns_b, &seg, BindingComparison::Exact, target_byte, 2_000) else {
            prop_assert!(false, "foreign binding must sign");
            return Ok(());
        };
        let Some(local) = sign_test_binding(1, ns_a, &seg, BindingComparison::Exact, target_byte, 2_000) else {
            prop_assert!(false, "local binding must sign");
            return Ok(());
        };

        let mut manifest = PinnedBuildManifest::new(ns_a);
        prop_assert_eq!(
            manifest.pin_binding(&foreign),
            Err(NamespaceStackError::NamespaceMismatch {
                expected: ns_a,
                found: ns_b,
            })
        );
        prop_assert!(manifest.is_empty());

        prop_assert_eq!(manifest.pin_binding(&local), Ok(()));
        prop_assert_eq!(manifest.len(), 1);
        let Ok(query) = NamePath::new(["apps", seg.as_str()], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid query path");
            return Ok(());
        };
        let fetched = manifest.get(&query);
        prop_assert!(fetched.is_ok());
        if let Ok(Some(pin)) = fetched {
            prop_assert_eq!(pin.target, LogicalObjectId::new([target_byte; 32]));
            prop_assert_eq!(pin.pinned_version, local.id());
        } else {
            prop_assert!(false, "pinned entry must be retrievable");
        }
    }

    #[test]
    fn prop_three_tier_precedence_and_pin_policies(
        seg in arb_segment(),
        has_local in any::<bool>(),
        has_server in any::<bool>(),
        has_official in any::<bool>(),
        has_pin in any::<bool>(),
        policy in arb_pin_policy(),
    ) {
        let ns = LogicalGraphId::new([0x22; 32]);
        let now = 1_000u64;
        let Ok(query) = NamePath::new(["apps", seg.as_str()], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid query path");
            return Ok(());
        };

        let local_allow = allowlist(&[11]);
        let server_allow = allowlist(&[12]);
        let official_allow = allowlist(&[13]);

        let local_bindings: Vec<OpenedNamespaceBinding> = if has_local {
            sign_test_binding(11, ns, &seg, BindingComparison::Exact, 0xC1, now + 500)
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        let server_bindings: Vec<OpenedNamespaceBinding> = if has_server {
            sign_test_binding(12, ns, &seg, BindingComparison::Exact, 0xB1, now + 500)
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        let official_bindings: Vec<OpenedNamespaceBinding> = if has_official {
            sign_test_binding(13, ns, &seg, BindingComparison::Exact, 0xA1, now + 500)
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        if has_pin {
            let Some(pin_src) = sign_test_binding(14, ns, &seg, BindingComparison::Exact, 0xD1, now + 500) else {
                prop_assert!(false, "pin source must sign");
                return Ok(());
            };
            prop_assert_eq!(manifest.pin_binding(&pin_src), Ok(()));
        }

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                bindings: &local_bindings,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_bindings,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_bindings,
                authorized_publishers: &official_allow,
            },
        );

        let manifest_opt = has_pin.then_some(&manifest);
        let res = stack.resolve(&ns, &query, now, manifest_opt, policy);
        prop_assert!(res.is_ok());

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

        if let Ok(resolved_opt) = res {
            prop_assert_eq!(resolved_opt.as_ref().map(|r| r.source), expected_source);
            if let Some(resolved) = resolved_opt {
                if resolved.source == StackSource::PinnedBuild {
                    prop_assert!(resolved.candidates.is_empty());
                    prop_assert!(resolved.primary_candidate().is_none());
                    prop_assert!(!resolved.is_ambiguous());
                    prop_assert_eq!(resolved.target, LogicalObjectId::new([0xD1; 32]));
                } else {
                    prop_assert_eq!(resolved.candidates.len(), 1);
                    prop_assert!(resolved.primary_candidate().is_some());
                    prop_assert!(!resolved.is_ambiguous());
                }
            }
        }
    }

    #[test]
    fn prop_inspect_channel_updates_classifies_absent_uptodate_and_available(
        seg in arb_segment(),
        channel_state in 0u8..3u8,
    ) {
        let ns = LogicalGraphId::new([0x33; 32]);
        let now = 1_000u64;
        let official_allow = allowlist(&[21]);

        let Some(v1) = sign_test_binding(21, ns, &seg, BindingComparison::Exact, 0x10, now + 500) else {
            prop_assert!(false, "v1 must sign");
            return Ok(());
        };
        let Some(v2) = sign_test_binding(21, ns, &seg, BindingComparison::Exact, 0x20, now + 500) else {
            prop_assert!(false, "v2 must sign");
            return Ok(());
        };

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert_eq!(manifest.pin_binding(&v1), Ok(()));

        let official_bindings: Vec<OpenedNamespaceBinding> = match channel_state {
            0 => Vec::new(),
            1 => vec![v1],
            _ => vec![v2],
        };
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &official_bindings,
            authorized_publishers: &official_allow,
        });

        let reports = stack.inspect_channel_updates(&manifest, now);
        prop_assert!(reports.is_ok());
        if let Ok(items) = reports {
            prop_assert_eq!(items.len(), 1);
            match channel_state {
                0 => prop_assert_eq!(&items[0].channel_update, &ChannelUpdateStatus::NoChannelBinding),
                1 => prop_assert_eq!(&items[0].channel_update, &ChannelUpdateStatus::UpToDate),
                _ => prop_assert!(matches!(
                    items[0].channel_update,
                    ChannelUpdateStatus::UpdateAvailable(_)
                )),
            }
        }
    }

    #[test]
    fn prop_unauthorized_or_expired_local_override_falls_through_to_official(
        seg in arb_segment(),
        use_expired in any::<bool>(),
    ) {
        let ns = LogicalGraphId::new([0x44; 32]);
        let now = 1_000u64;
        let Ok(query) = NamePath::new(["apps", seg.as_str()], ComparisonProfile::Exact) else {
            prop_assert!(false, "valid query path");
            return Ok(());
        };

        let official_allow = allowlist(&[31]);
        let local_allow = if use_expired {
            allowlist(&[32])
        } else {
            NamespaceStack::empty_allowlist()
        };
        let local_expiry = if use_expired { now - 1 } else { now + 500 };

        let Some(local_b) = sign_test_binding(32, ns, &seg, BindingComparison::Exact, 0xCC, local_expiry) else {
            prop_assert!(false, "local binding must sign");
            return Ok(());
        };
        let Some(official_b) = sign_test_binding(31, ns, &seg, BindingComparison::Exact, 0xAA, now + 500) else {
            prop_assert!(false, "official binding must sign");
            return Ok(());
        };

        let local_slice = [local_b];
        let official_slice = [official_b];
        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                bindings: &local_slice,
                authorized_publishers: &local_allow,
            }),
            None,
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_slice,
                authorized_publishers: &official_allow,
            },
        );

        let res = stack.resolve(&ns, &query, now, None, PinPolicy::StrictPin);
        prop_assert!(res.is_ok());
        if let Ok(Some(resolved)) = res {
            prop_assert_eq!(resolved.source, StackSource::Tier(StackTier::OfficialChannel));
            prop_assert_eq!(resolved.target, LogicalObjectId::new([0xAA; 32]));
            prop_assert_eq!(resolved.channel_update, ChannelUpdateStatus::UpToDate);
        } else {
            prop_assert!(false, "expected fallthrough to official channel");
        }
    }
}
