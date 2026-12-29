//! Property-based tests for `id_store::namespace_stack` (audit run 235326).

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

const NOW: u64 = 1_000;
const NS: LogicalGraphId = LogicalGraphId::new([0x11; 32]);
const OTHER_NS: LogicalGraphId = LogicalGraphId::new([0x99; 32]);

fn signer_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn allow_set(seed: u8) -> BTreeSet<[u8; 32]> {
    BTreeSet::from([signer_bytes(seed)])
}

fn make_path(seg: &str, profile: ComparisonProfile) -> Result<NamePath, TestCaseError> {
    NamePath::new(["apps", seg], profile)
        .map_err(|e| TestCaseError::fail(format!("NamePath::new failed: {e}")))
}

fn sign_binding(
    seed: u8,
    namespace_id: LogicalGraphId,
    seg: &str,
    target_byte: u8,
    pinned_version: Option<EnvelopeId>,
    expires_at: u64,
) -> Result<OpenedNamespaceBinding, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let binding = NamespaceBinding::new(
        namespace_id,
        vec!["apps".to_owned(), seg.to_owned()],
        BindingComparison::Exact,
        LogicalObjectId::new([target_byte; 32]),
        BindingMode::FollowCurrent,
        pinned_version,
        expires_at,
        None,
    )
    .map_err(|e| TestCaseError::fail(format!("NamespaceBinding::new failed: {e}")))?;
    binding
        .sign(&format!("signer-{seed}"), &key)
        .map_err(|e| TestCaseError::fail(format!("NamespaceBinding::sign failed: {e}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_pinned_build_manifest_insert_idempotence_and_conflict_detection(
        seg in "[a-z]{2,10}",
        target_a in 1u8..=100u8,
        target_b in 101u8..=200u8,
        ver_a in 1u8..=100u8,
        ver_b in 101u8..=200u8,
    ) {
        let mut manifest = PinnedBuildManifest::new(NS);
        prop_assert!(manifest.is_empty());

        let exact_path = make_path(&seg, ComparisonProfile::Exact)?;
        let fold_path = make_path(&seg, ComparisonProfile::NfkcCaseFold)?;
        let entry = PinnedBuildEntry::new(
            exact_path.clone(),
            LogicalObjectId::new([target_a; 32]),
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [ver_a; 32])),
        );

        prop_assert_eq!(manifest.insert(entry.clone()), Ok(()));
        // Idempotent re-insert succeeds.
        prop_assert_eq!(manifest.insert(entry.clone()), Ok(()));
        prop_assert_eq!(manifest.len(), 1);
        prop_assert_eq!(manifest.get(&exact_path), Ok(Some(&entry)));

        // Conflicting target or version returns ConflictingPin.
        let diff_target = PinnedBuildEntry::new(
            exact_path.clone(),
            LogicalObjectId::new([target_b; 32]),
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [ver_a; 32])),
        );
        prop_assert!(matches!(
            manifest.insert(diff_target),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected Err");
        let diff_ver = PinnedBuildEntry::new(
            exact_path,
            LogicalObjectId::new([target_a; 32]),
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [ver_b; 32])),
        );
        prop_assert!(matches!(
            manifest.insert(diff_ver),
            Err(NamespaceStackError::ConflictingPin { .. })
        ), "expected Err");

        // Profile mismatch on insert and lookup.
        let wrong_profile = PinnedBuildEntry::new(
            fold_path.clone(),
            LogicalObjectId::new([target_a; 32]),
            EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [ver_a; 32])),
        );
        prop_assert!(matches!(
            manifest.insert(wrong_profile),
            Err(NamespaceStackError::ProfileMismatch { .. })
        ), "expected Err");
        prop_assert!(matches!(
            manifest.get(&fold_path),
            Err(NamespaceStackError::ProfileMismatch { .. })
        ), "expected Err");

        // pin_binding rejects mismatched namespace.
        let foreign = sign_binding(1, OTHER_NS, &seg, target_a, None, NOW + 100)?;
        prop_assert!(matches!(
            manifest.pin_binding(&foreign),
            Err(NamespaceStackError::NamespaceMismatch { .. })
        ), "expected Err");
    }

    #[test]
    fn prop_stack_resolve_precedence_across_pin_policies(
        has_pin in any::<bool>(),
        has_local in any::<bool>(),
        has_server in any::<bool>(),
        has_official in any::<bool>(),
        policy_idx in 0u8..3u8,
    ) {
        let policy = match policy_idx {
            0 => PinPolicy::StrictPin,
            1 => PinPolicy::LocalOverrideWins,
            _ => PinPolicy::IgnorePins,
        };
        let query = make_path("widget", ComparisonProfile::Exact)?;

        let official_allow = allow_set(1);
        let server_allow = allow_set(2);
        let local_allow = allow_set(3);

        let official_vec = if has_official {
            vec![sign_binding(1, NS, "widget", 0xA1, None, NOW + 100)?]
        } else {
            vec![]
        };
        let server_vec = if has_server {
            vec![sign_binding(2, NS, "widget", 0xB1, None, NOW + 100)?]
        } else {
            vec![]
        };
        let local_vec = if has_local {
            vec![sign_binding(3, NS, "widget", 0xC1, None, NOW + 100)?]
        } else {
            vec![]
        };

        let mut manifest = PinnedBuildManifest::new(NS);
        if has_pin {
            let entry = PinnedBuildEntry::new(
                query.clone(),
                LogicalObjectId::new([0xD1; 32]),
                EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0xE1; 32])),
            );
            if manifest.insert(entry).is_err() {
                return Err(TestCaseError::fail("manifest insert failed"));
            }
        }
        let manifest_opt = has_pin.then_some(&manifest);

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

        let Ok(resolved) = stack.resolve(&NS, &query, NOW, manifest_opt, policy) else {
            return Err(TestCaseError::fail("stack.resolve errored unexpectedly"));
        };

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
    }

    #[test]
    fn prop_channel_update_status_and_inspect_channel_updates(
        same_target in any::<bool>(),
        official_live in any::<bool>(),
    ) {
        let official_allow = allow_set(1);
        let v1 = sign_binding(1, NS, "tool", 0xA1, None, NOW + 100)?;
        let mut manifest = PinnedBuildManifest::new(NS);
        if manifest.pin_binding(&v1).is_err() {
            return Err(TestCaseError::fail("pin_binding failed"));
        }

        let official_vec = if !official_live {
            vec![]
        } else if same_target {
            vec![v1]
        } else {
            vec![sign_binding(1, NS, "tool", 0xA2, None, NOW + 200)?]
        };

        let stack = NamespaceStack::official_only(BindingUpstream {
            authority: "official-channel",
            bindings: &official_vec,
            authorized_publishers: &official_allow,
        });

        let Ok(reports) = stack.inspect_channel_updates(&manifest, NOW) else {
            return Err(TestCaseError::fail("inspect_channel_updates failed"));
        };
        prop_assert_eq!(reports.len(), 1);
        if !official_live {
            prop_assert_eq!(&reports[0].channel_update, &ChannelUpdateStatus::NoChannelBinding);
        } else if same_target {
            prop_assert_eq!(&reports[0].channel_update, &ChannelUpdateStatus::UpToDate);
        } else {
            prop_assert!(matches!(
                reports[0].channel_update,
                ChannelUpdateStatus::UpdateAvailable(_)
            ));
        }
    }
}
