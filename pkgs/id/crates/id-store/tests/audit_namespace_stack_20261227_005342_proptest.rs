//! Property-based audit tests for `id_store::namespace_stack`.
//!
//! Producer batch: `id-store-audit-namespace-stack-20261227-005342-v1` (Refs #27695).
//! Covers `PinnedBuildManifest` idempotence/conflict/ordering invariants,
//! `pin_binding` namespace scoping and version fallback, the full 3-tier x
//! `PinPolicy` precedence matrix, lease-expiry and publisher-allowlist
//! fallthrough, `inspect_channel_updates` classification, and ambiguous
//! multi-signer collision preservation.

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

fn allow_seeds(seeds: &[u8]) -> BTreeSet<[u8; 32]> {
    seeds.iter().map(|&seed| signer_bytes(seed)).collect()
}

fn make_envelope_id(tag: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [tag; 32]))
}

fn make_target(tag: u8) -> LogicalObjectId {
    LogicalObjectId::new([tag; 32])
}

fn make_ns(tag: u8) -> LogicalGraphId {
    LogicalGraphId::new([tag; 32])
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

fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    path: &[String],
    comparison: BindingComparison,
    target: LogicalObjectId,
    pinned_version: Option<EnvelopeId>,
    lease_expires_at: u64,
) -> Result<OpenedNamespaceBinding, TestCaseError> {
    let mode = if pinned_version.is_some() {
        BindingMode::Pinned
    } else {
        BindingMode::FollowCurrent
    };
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        path.to_vec(),
        comparison,
        target,
        mode,
        pinned_version,
        lease_expires_at,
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

fn arb_path() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(arb_segment(), 1..=3)
}

fn arb_comparison() -> impl Strategy<Value = BindingComparison> {
    prop_oneof![
        Just(BindingComparison::Exact),
        Just(BindingComparison::NfkcCaseFold),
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
    /// Inserting distinct entries into `PinnedBuildManifest` in forward vs reverse
    /// order produces identical deterministic `iter()` order; identical re-insertion
    /// is idempotent; conflicting target or version returns `ConflictingPin` without
    /// mutating the stored entry; opposite-profile lookup on a lowercase key returns
    /// `ProfileMismatch`.
    #[test]
    fn prop_pinned_manifest_idempotence_conflict_and_deterministic_order(
        ns_tag in any::<u8>(),
        raw_paths in prop::collection::btree_set(arb_path(), 1..=6),
        comparison in arb_comparison(),
        target_seed in 1u8..200u8,
        version_seed in 1u8..200u8,
    ) {
        let ns = make_ns(ns_tag);
        let profile = comparison_to_profile(comparison);
        let paths: Vec<Vec<String>> = raw_paths.into_iter().collect();

        let mut forward = PinnedBuildManifest::new(ns);
        let mut reverse = PinnedBuildManifest::new(ns);
        prop_assert!(forward.is_empty());
        prop_assert_eq!(forward.namespace_id(), &ns);

        let mut entries = Vec::with_capacity(paths.len());
        for (idx, segments) in paths.iter().enumerate() {
            let offset = u8::try_from(idx).unwrap_or(0);
            let path = NamePath::new(segments.clone(), profile)
                .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
            let entry = PinnedBuildEntry::new(
                path,
                make_target(target_seed.wrapping_add(offset)),
                make_envelope_id(version_seed.wrapping_add(offset)),
            );
            entries.push(entry);
        }

        for entry in &entries {
            forward
                .insert(entry.clone())
                .map_err(|err| TestCaseError::fail(format!("forward insert failed: {err}")))?;
        }
        for entry in entries.iter().rev() {
            reverse
                .insert(entry.clone())
                .map_err(|err| TestCaseError::fail(format!("reverse insert failed: {err}")))?;
        }

        prop_assert_eq!(forward.len(), entries.len());
        prop_assert!(!forward.is_empty());
        prop_assert_eq!(&forward, &reverse);

        // Iteration order is strictly sorted by comparison_key.
        let keys: Vec<Vec<String>> = forward.iter().map(|e| e.path.comparison_key()).collect();
        let mut sorted_keys = keys.clone();
        sorted_keys.sort();
        prop_assert_eq!(keys, sorted_keys);

        if let Some(first) = entries.first() {
            // Re-inserting identical entry is idempotent.
            prop_assert!(forward.insert(first.clone()).is_ok());
            prop_assert_eq!(forward.len(), entries.len());

            // Conflicting target fails without mutating stored entry.
            let bad_target = PinnedBuildEntry::new(
                first.path.clone(),
                make_target(target_seed.wrapping_add(250)),
                first.pinned_version,
            );
            let err_target = forward.insert(bad_target);
            prop_assert!(matches!(err_target, Err(NamespaceStackError::ConflictingPin { .. })), "expected the asserted condition to hold");

            // Conflicting version fails without mutating stored entry.
            let bad_version = PinnedBuildEntry::new(
                first.path.clone(),
                first.target,
                make_envelope_id(version_seed.wrapping_add(250)),
            );
            let err_version = forward.insert(bad_version);
            prop_assert!(matches!(err_version, Err(NamespaceStackError::ConflictingPin { .. })), "expected the asserted condition to hold");

            // Stored entry remains intact.
            let fetched = forward
                .get(&first.path)
                .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
            prop_assert_eq!(fetched, Some(first));

            // Opposite profile on the same lowercase key returns ProfileMismatch.
            let opp_path = NamePath::new(first.path.components().to_vec(), opposite_profile(profile))
                .map_err(|err| TestCaseError::fail(format!("opp NamePath failed: {err}")))?;
            let opp_res = forward.get(&opp_path);
            prop_assert_eq!(
                opp_res,
                Err(NamespaceStackError::ProfileMismatch {
                    requested: opposite_profile(profile),
                    stored: profile,
                })
            );
        }
    }

    /// `pin_binding` rejects bindings from another namespace, locks to
    /// `record.pinned_version` when present or falls back to `binding.id()`, and
    /// `resolve` rejects mismatched manifests unless `PinPolicy::IgnorePins`.
    #[test]
    fn prop_pin_binding_namespace_scope_and_version_fallback(
        ns_tag in any::<u8>(),
        path in arb_path(),
        comparison in arb_comparison(),
        target_tag in any::<u8>(),
        explicit_pin in prop::option::of(any::<u8>()),
        now in 1u64..10_000u64,
    ) {
        let ns = make_ns(ns_tag);
        let other_ns = make_ns(ns_tag.wrapping_add(1));
        let target = make_target(target_tag);
        let pin_opt = explicit_pin.map(make_envelope_id);
        let expires_at = now.saturating_add(500);

        let same_ns_binding = sign_binding(1, ns, &path, comparison, target, pin_opt, expires_at)?;
        let other_ns_binding =
            sign_binding(1, other_ns, &path, comparison, target, pin_opt, expires_at)?;

        let mut manifest = PinnedBuildManifest::new(ns);
        prop_assert_eq!(
            manifest.pin_binding(&other_ns_binding),
            Err(NamespaceStackError::NamespaceMismatch {
                expected: ns,
                found: other_ns,
            })
        );
        prop_assert!(manifest.is_empty());

        manifest
            .pin_binding(&same_ns_binding)
            .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;
        prop_assert_eq!(manifest.len(), 1);

        let query = NamePath::new(path, comparison_to_profile(comparison))
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
        let stored = manifest
            .get(&query)
            .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
        let expected_version = pin_opt.unwrap_or_else(|| same_ns_binding.id());
        prop_assert_eq!(stored.map(|e| (e.target, e.pinned_version)), Some((target, expected_version)));

        // Stack resolve against `other_ns` using `manifest` scoped to `ns`:
        let allow = allow_seeds(&[1]);
        let official_bindings = [other_ns_binding];
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            bindings: &official_bindings,
            authorized_publishers: &allow,
        });

        for strict_policy in [PinPolicy::StrictPin, PinPolicy::LocalOverrideWins] {
            let err = stack.resolve(&other_ns, &query, now, Some(&manifest), strict_policy);
            prop_assert_eq!(
                err,
                Err(NamespaceStackError::NamespaceMismatch {
                    expected: other_ns,
                    found: ns,
                })
            );
        }

        // IgnorePins bypasses the mismatched manifest and resolves via official channel.
        let ignored = stack
            .resolve(&other_ns, &query, now, Some(&manifest), PinPolicy::IgnorePins)
            .map_err(|err| TestCaseError::fail(format!("IgnorePins resolve failed: {err}")))?;
        prop_assert!(ignored.is_some());
        if let Some(res) = ignored {
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::OfficialChannel));
            prop_assert_eq!(res.target, target);
        }
    }

    /// Full 3-tier x `PinPolicy` precedence matrix across all 16 presence masks
    /// `(has_pin, has_local, has_server, has_official)`.
    #[test]
    fn prop_three_tier_precedence_matrix_across_pin_policies(
        ns_tag in any::<u8>(),
        path in arb_path(),
        comparison in arb_comparison(),
        has_pin in any::<bool>(),
        has_local in any::<bool>(),
        has_server in any::<bool>(),
        has_official in any::<bool>(),
        policy in arb_pin_policy(),
        now in 1u64..10_000u64,
    ) {
        let ns = make_ns(ns_tag);
        let profile = comparison_to_profile(comparison);
        let query = NamePath::new(path.clone(), profile)
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;
        let expires_at = now.saturating_add(1_000);

        let pin_target = make_target(0x10);
        let local_target = make_target(0x20);
        let server_target = make_target(0x30);
        let official_target = make_target(0x40);

        let mut manifest = PinnedBuildManifest::new(ns);
        if has_pin {
            manifest
                .insert(PinnedBuildEntry::new(
                    query.clone(),
                    pin_target,
                    make_envelope_id(0xAA),
                ))
                .map_err(|err| TestCaseError::fail(format!("manifest insert failed: {err}")))?;
        }

        let local_allow = allow_seeds(&[11]);
        let server_allow = allow_seeds(&[12]);
        let official_allow = allow_seeds(&[13]);

        let local_vec = if has_local {
            vec![sign_binding(11, ns, &path, comparison, local_target, None, expires_at)?]
        } else {
            Vec::new()
        };
        let server_vec = if has_server {
            vec![sign_binding(12, ns, &path, comparison, server_target, None, expires_at)?]
        } else {
            Vec::new()
        };
        let official_vec = if has_official {
            vec![sign_binding(13, ns, &path, comparison, official_target, None, expires_at)?]
        } else {
            Vec::new()
        };

        let stack = NamespaceStack::new(
            Some(BindingUpstream {
                authority: "local-override",
                bindings: &local_vec,
                authorized_publishers: &local_allow,
            }),
            Some(BindingUpstream {
                authority: "server-override",
                bindings: &server_vec,
                authorized_publishers: &server_allow,
            }),
            BindingUpstream {
                authority: "official-channel",
                bindings: &official_vec,
                authorized_publishers: &official_allow,
            },
        );

        let res = stack
            .resolve(&ns, &query, now, Some(&manifest), policy)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;

        let expected: Option<(StackSource, LogicalObjectId)> = match policy {
            PinPolicy::StrictPin => {
                if has_pin {
                    Some((StackSource::PinnedBuild, pin_target))
                } else if has_local {
                    Some((StackSource::Tier(StackTier::LocalOverride), local_target))
                } else if has_server {
                    Some((StackSource::Tier(StackTier::ServerOverride), server_target))
                } else if has_official {
                    Some((StackSource::Tier(StackTier::OfficialChannel), official_target))
                } else {
                    None
                }
            }
            PinPolicy::LocalOverrideWins => {
                if has_local {
                    Some((StackSource::Tier(StackTier::LocalOverride), local_target))
                } else if has_pin {
                    Some((StackSource::PinnedBuild, pin_target))
                } else if has_server {
                    Some((StackSource::Tier(StackTier::ServerOverride), server_target))
                } else if has_official {
                    Some((StackSource::Tier(StackTier::OfficialChannel), official_target))
                } else {
                    None
                }
            }
            PinPolicy::IgnorePins => {
                if has_local {
                    Some((StackSource::Tier(StackTier::LocalOverride), local_target))
                } else if has_server {
                    Some((StackSource::Tier(StackTier::ServerOverride), server_target))
                } else if has_official {
                    Some((StackSource::Tier(StackTier::OfficialChannel), official_target))
                } else {
                    None
                }
            }
        };

        prop_assert_eq!(res.as_ref().map(|r| (r.source, r.target)), expected);
        if let Some(r) = res {
            prop_assert_eq!(r.source.to_string(), r.source.as_str());
            if r.source == StackSource::PinnedBuild {
                prop_assert!(r.candidates.is_empty());
                prop_assert!(r.primary_candidate().is_none());
            } else {
                prop_assert_eq!(r.candidates.len(), 1);
                prop_assert!(!r.is_ambiguous());
            }
        }
        prop_assert!(StackTier::LocalOverride < StackTier::ServerOverride);
        prop_assert!(StackTier::ServerOverride < StackTier::OfficialChannel);
    }

    /// Expired bindings (`lease_expires_at <= now`) and unauthorized signers
    /// (including `NamespaceStack::empty_allowlist()`) fall through cleanly to
    /// the next live, authorized tier.
    #[test]
    fn prop_lease_expiry_and_unauthorized_publisher_fallthrough(
        ns_tag in any::<u8>(),
        path in arb_path(),
        comparison in arb_comparison(),
        now in 2u64..100_000u64,
        local_live in any::<bool>(),
        local_authorized in any::<bool>(),
        server_live in any::<bool>(),
    ) {
        let ns = make_ns(ns_tag);
        let query = NamePath::new(path.clone(), comparison_to_profile(comparison))
            .map_err(|err| TestCaseError::fail(format!("NamePath::new failed: {err}")))?;

        // Boundary check: `now < lease_expires_at` is live; `lease_expires_at == now` is expired.
        let local_exp = if local_live { now.saturating_add(1) } else { now };
        let server_exp = if server_live { now.saturating_add(1) } else { now.saturating_sub(1).max(1) };
        let official_exp = u64::MAX;

        let local_target = make_target(0x51);
        let server_target = make_target(0x52);
        let official_target = make_target(0x53);

        let local_binding = sign_binding(21, ns, &path, comparison, local_target, None, local_exp)?;
        let server_binding = sign_binding(22, ns, &path, comparison, server_target, None, server_exp)?;
        let official_binding = sign_binding(23, ns, &path, comparison, official_target, None, official_exp)?;

        let local_allow = if local_authorized {
            allow_seeds(&[21])
        } else {
            NamespaceStack::empty_allowlist()
        };
        let server_allow = allow_seeds(&[22]);
        let official_allow = allow_seeds(&[23]);

        let local_slice = [local_binding];
        let server_slice = [server_binding];
        let official_slice = [official_binding];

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

        let resolved = stack
            .resolve(&ns, &query, now, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;
        let Some(res) = resolved else {
            return Err(TestCaseError::fail("expected live official fallback"));
        };

        if local_live && local_authorized {
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::LocalOverride));
            prop_assert_eq!(res.target, local_target);
        } else if server_live {
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::ServerOverride));
            prop_assert_eq!(res.target, server_target);
        } else {
            prop_assert_eq!(res.source, StackSource::Tier(StackTier::OfficialChannel));
            prop_assert_eq!(res.target, official_target);
        }
    }

    /// `inspect_channel_updates` classifies every pinned entry accurately as
    /// `NoChannelBinding`, `UpToDate`, or `UpdateAvailable` (including when the
    /// official channel has colliding signers) in deterministic manifest order.
    #[test]
    fn prop_inspect_channel_updates_classification_and_ordering(
        ns_tag in any::<u8>(),
        raw_paths in prop::collection::btree_set(arb_path(), 3..=5),
        comparison in arb_comparison(),
        now in 1u64..10_000u64,
    ) {
        let ns = make_ns(ns_tag);
        let profile = comparison_to_profile(comparison);
        let paths: Vec<Vec<String>> = raw_paths.into_iter().collect();
        let expires_at = now.saturating_add(500);

        let mut manifest = PinnedBuildManifest::new(ns);
        let mut official_bindings = Vec::new();
        let official_allow = allow_seeds(&[31, 32]);

        for (idx, segments) in paths.iter().enumerate() {
            let offset = u8::try_from(idx).unwrap_or(0);
            let target = make_target(0x70u8.wrapping_add(offset));
            let name_path = NamePath::new(segments.clone(), profile)
                .map_err(|err| TestCaseError::fail(format!("NamePath failed: {err}")))?;

            match idx % 3 {
                0 => {
                    // Case 0: No official channel binding at all.
                    manifest
                        .insert(PinnedBuildEntry::new(
                            name_path,
                            target,
                            make_envelope_id(0x80u8.wrapping_add(offset)),
                        ))
                        .map_err(|err| TestCaseError::fail(format!("insert failed: {err}")))?;
                }
                1 => {
                    // Case 1: Official binding matches pinned binding exactly -> UpToDate.
                    let official = sign_binding(31, ns, segments, comparison, target, None, expires_at)?;
                    manifest
                        .pin_binding(&official)
                        .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;
                    official_bindings.push(official);
                }
                _ => {
                    // Case 2: Official channel has two colliding signers -> UpdateAvailable.
                    let b1 = sign_binding(31, ns, segments, comparison, target, None, expires_at)?;
                    let b2 = sign_binding(32, ns, segments, comparison, target, None, expires_at)?;
                    manifest
                        .pin_binding(&b1)
                        .map_err(|err| TestCaseError::fail(format!("pin_binding failed: {err}")))?;
                    official_bindings.push(b1);
                    official_bindings.push(b2);
                }
            }
        }

        let snapshot = manifest.clone();
        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            bindings: &official_bindings,
            authorized_publishers: &official_allow,
        });

        let reports = stack
            .inspect_channel_updates(&manifest, now)
            .map_err(|err| TestCaseError::fail(format!("inspect_channel_updates failed: {err}")))?;

        // Manifest is never mutated and report order matches manifest.iter().
        prop_assert_eq!(&manifest, &snapshot);
        prop_assert_eq!(reports.len(), manifest.len());

        let manifest_entries: Vec<PinnedBuildEntry> = manifest.iter().cloned().collect();
        for (report, expected_entry) in reports.iter().zip(manifest_entries.iter()) {
            prop_assert_eq!(&report.entry, expected_entry);
            let idx = paths
                .iter()
                .position(|p| p == expected_entry.path.components())
                .ok_or_else(|| TestCaseError::fail("entry path not found in source set"))?;
            match idx % 3 {
                0 => prop_assert_eq!(&report.channel_update, &ChannelUpdateStatus::NoChannelBinding),
                1 => prop_assert_eq!(&report.channel_update, &ChannelUpdateStatus::UpToDate),
                _ => prop_assert!(matches!(
                    &report.channel_update,
                    ChannelUpdateStatus::UpdateAvailable(m) if m.candidates.len() == 2
                )),
            }
        }
    }

    /// Ambiguous multi-signer collisions inside the winning tier are preserved
    /// in deterministic `EnvelopeId` order, with `is_ambiguous() == true` and
    /// `primary_candidate()` matching `candidates[0]`.
    #[test]
    fn prop_ambiguous_tier_collision_preservation_and_primary_candidate(
        ns_tag in any::<u8>(),
        path in arb_path(),
        comparison in arb_comparison(),
        target_a_tag in any::<u8>(),
        target_b_tag in any::<u8>(),
        now in 1u64..10_000u64,
    ) {
        let ns = make_ns(ns_tag);
        let query = NamePath::new(path.clone(), comparison_to_profile(comparison))
            .map_err(|err| TestCaseError::fail(format!("NamePath failed: {err}")))?;
        let expires_at = now.saturating_add(500);

        let b1 = sign_binding(41, ns, &path, comparison, make_target(target_a_tag), None, expires_at)?;
        let b2 = sign_binding(42, ns, &path, comparison, make_target(target_b_tag), None, expires_at)?;
        let allow = allow_seeds(&[41, 42]);

        let forward_bindings = [b1.clone(), b2.clone()];
        let reverse_bindings = [b2, b1];

        let stack_fwd = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            bindings: &forward_bindings,
            authorized_publishers: &allow,
        });
        let stack_rev = NamespaceStack::official_only(BindingUpstream {
            authority: "official",
            bindings: &reverse_bindings,
            authorized_publishers: &allow,
        });

        let res_fwd = stack_fwd
            .resolve(&ns, &query, now, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("fwd resolve failed: {err}")))?;
        let res_rev = stack_rev
            .resolve(&ns, &query, now, None, PinPolicy::StrictPin)
            .map_err(|err| TestCaseError::fail(format!("rev resolve failed: {err}")))?;

        prop_assert_eq!(&res_fwd, &res_rev);
        let Some(res) = res_fwd else {
            return Err(TestCaseError::fail("expected ambiguous resolution"));
        };
        prop_assert!(res.is_ambiguous());
        prop_assert_eq!(res.candidates.len(), 2);
        let Some(primary) = res.primary_candidate() else {
            return Err(TestCaseError::fail("expected primary_candidate"));
        };
        prop_assert_eq!(res.target, primary.binding().target);
        if let (Some(first), Some(second)) = (res.candidates.first(), res.candidates.get(1)) {
            prop_assert!(first.id().digest() <= second.id().digest());
        }
    }
}
