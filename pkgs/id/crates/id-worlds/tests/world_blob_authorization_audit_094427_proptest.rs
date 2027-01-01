//! Additive property-based and boundary tests for `id_worlds::world_blob_authorization`.
//!
//! Static audit batch `id-worlds-world-blob-authorization-audit-094427-v1` (Refs #20785).

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct AuditOpener {
    alias: String,
    partition: Option<String>,
    service: WorldService,
    lookups: AtomicUsize,
    opens: AtomicUsize,
    creates: AtomicUsize,
}

impl WorldOpener for AuditOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let matched = name == self.alias;
        let service = self.service.clone();
        Box::pin(async move { Ok(matched.then_some(service)) })
    }

    fn exists(&self, name: &str) -> bool {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        name == self.alias
    }

    fn list(&self) -> Vec<String> {
        vec![self.alias.clone()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }
}

fn jurisdiction_from_idx(idx: u8) -> WorldCallerJurisdiction {
    match idx % 3 {
        0 => WorldCallerJurisdiction::Us,
        1 => WorldCallerJurisdiction::Eu,
        _ => WorldCallerJurisdiction::Fedramp,
    }
}

fn build_fixture(
    world_id: &str,
    alias: &str,
    partition: Option<&str>,
) -> Option<(WorldHub, Arc<AuditOpener>, WorldHandle)> {
    let core = WorldCore::new(world_id, WorldLimits::default()).ok()?;
    let world = WorldHandle::spawn(core);
    let opener = Arc::new(AuditOpener {
        alias: alias.to_owned(),
        partition: partition.map(str::to_owned),
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        lookups: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        opener.clone(),
        Some("admin".to_owned()),
        alias,
        HubLimits::default(),
    );
    Some((hub, opener, world))
}

proptest! {
    #[test]
    fn prop_matching_jurisdiction_admits_all_valid_partitions_and_preserves_world_identity(
        world_id in "[a-z][a-z0-9_-]{2,20}",
        alias in "[a-z][a-z0-9_-]{1,16}",
        binding_id in "[0-9a-f]{32}",
        jurisdiction_idx in 0u8..=2u8,
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        let jurisdiction = jurisdiction_from_idx(jurisdiction_idx);
        rt.block_on(async {
            let Some((hub, opener, world)) =
                build_fixture(&world_id, &alias, Some(jurisdiction.as_str()))
            else {
                return Err(TestCaseError::fail("failed to build world fixture"));
            };
            let Ok(issued) = world.issue("member".to_owned(), WorldScopes::JOIN).await else {
                let _ = world.shutdown().await;
                return Err(TestCaseError::fail("failed to issue JOIN capability"));
            };
            let caller = VerifiedWorldCaller {
                binding_id,
                jurisdiction,
            };
            let resolved =
                resolve_world_blob_authorization(&hub, Some(&caller), &alias, issued.1).await;
            prop_assert!(resolved.is_ok(), "matching jurisdiction must admit: {resolved:?}");
            if let Ok(auth) = resolved {
                prop_assert_eq!(auth.world_id(), world_id.as_str());
                prop_assert_eq!(auth.jurisdiction(), jurisdiction);
                prop_assert_eq!(auth.participant_id(), issued.0.id);
            }
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn prop_mismatched_jurisdiction_or_unassigned_partition_denies_before_opener(
        alias in "[a-z][a-z0-9_-]{1,16}",
        hub_part_idx in 0u8..=4u8,
        caller_idx in 0u8..=3u8,
    ) {
        let partition = match hub_part_idx {
            0 => None,
            1 => Some("us"),
            2 => Some("eu"),
            3 => Some("fedramp"),
            _ => Some("other-region"),
        };
        let caller = match caller_idx {
            0 => None,
            1 => Some(VerifiedWorldCaller {
                binding_id: "00112233445566778899aabbccddeeff".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Us,
            }),
            2 => Some(VerifiedWorldCaller {
                binding_id: "00112233445566778899aabbccddeeff".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Eu,
            }),
            _ => Some(VerifiedWorldCaller {
                binding_id: "00112233445566778899aabbccddeeff".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Fedramp,
            }),
        };
        let should_deny = match (&partition, &caller) {
            (Some(part), Some(c)) => *part != c.jurisdiction.as_str(),
            _ => true,
        };
        prop_assume!(should_deny);

        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Some((hub, opener, world)) = build_fixture("world-fixed", &alias, partition) else {
                return Err(TestCaseError::fail("failed to build fixture"));
            };
            let Ok(issued) = world.issue("member".to_owned(), WorldScopes::JOIN).await else {
                let _ = world.shutdown().await;
                return Err(TestCaseError::fail("failed to issue capability"));
            };
            let res =
                resolve_world_blob_authorization(&hub, caller.as_ref(), &alias, issued.1).await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            prop_assert_eq!(hub.open_count(), 0);
            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn prop_multi_participant_isolation_and_selective_revocation(
        count in 2usize..=5,
        revoke_raw in 0usize..5,
    ) {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        rt.block_on(async {
            let Some((hub, _opener, world)) = build_fixture("world-multi", "multi", Some("eu"))
            else {
                return Err(TestCaseError::fail("failed to build fixture"));
            };
            let caller = VerifiedWorldCaller {
                binding_id: "fedcba9876543210fedcba9876543210".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Eu,
            };

            let mut issued_list = Vec::with_capacity(count);
            for i in 0..count {
                let Ok(pair) = world.issue(format!("member-{i}"), WorldScopes::JOIN).await else {
                    let _ = world.shutdown().await;
                    return Err(TestCaseError::fail("failed to issue capability"));
                };
                issued_list.push(pair);
            }

            let revoke_pos = revoke_raw % count;
            if let Some((participant, _)) = issued_list.get(revoke_pos) {
                let revoke_res = world.revoke(participant.id).await;
                prop_assert!(revoke_res.is_ok());
            }

            for (idx, (participant, cap)) in issued_list.iter().enumerate() {
                let res =
                    resolve_world_blob_authorization(&hub, Some(&caller), "multi", cap.clone())
                        .await;
                if idx == revoke_pos {
                    prop_assert_eq!(res, Err(WorldBlobAccessDenied));
                } else {
                    prop_assert!(res.is_ok());
                    if let Ok(auth) = res {
                        prop_assert_eq!(auth.participant_id(), participant.id);
                        prop_assert_eq!(auth.world_id(), "world-multi");
                        prop_assert_eq!(auth.jurisdiction(), WorldCallerJurisdiction::Eu);
                    }
                }
            }

            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn prop_unknown_world_alias_never_creates_and_uniformly_denies(
        known_alias in "[a-z][a-z0-9-]{2,12}",
        probe_alias in "[a-z][a-z0-9-]{2,12}",
        jurisdiction_idx in 0u8..=2u8,
    ) {
        prop_assume!(known_alias != probe_alias);
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };
        let jurisdiction = jurisdiction_from_idx(jurisdiction_idx);
        rt.block_on(async {
            let Some((hub, opener, world)) =
                build_fixture("world-known", &known_alias, Some(jurisdiction.as_str()))
            else {
                return Err(TestCaseError::fail("failed to build fixture"));
            };
            let Ok(issued) = world.issue("member".to_owned(), WorldScopes::JOIN).await else {
                let _ = world.shutdown().await;
                return Err(TestCaseError::fail("failed to issue capability"));
            };
            let caller = VerifiedWorldCaller {
                binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                jurisdiction,
            };
            let res =
                resolve_world_blob_authorization(&hub, Some(&caller), &probe_alias, issued.1).await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            let _ = world.shutdown().await;
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn boundary_shutdown_actor_refuses_previously_valid_capability() {
    let Some((hub, _opener, world)) = build_fixture("world-shutdown", "shut", Some("fedramp"))
    else {
        return;
    };
    let Ok(issued) = world.issue("member".to_owned(), WorldScopes::JOIN).await else {
        let _ = world.shutdown().await;
        return;
    };
    let caller = VerifiedWorldCaller {
        binding_id: "11112222333344445555666677778888".to_owned(),
        jurisdiction: WorldCallerJurisdiction::Fedramp,
    };

    let before =
        resolve_world_blob_authorization(&hub, Some(&caller), "shut", issued.1.clone()).await;
    assert!(before.is_ok());

    let _ = world.shutdown().await;

    let after = resolve_world_blob_authorization(&hub, Some(&caller), "shut", issued.1).await;
    assert_eq!(after, Err(WorldBlobAccessDenied));
}

#[tokio::test]
async fn boundary_access_denied_display_and_authorization_clone_eq_debug() {
    let err = WorldBlobAccessDenied;
    let copied = err;
    assert_eq!(err, copied);
    assert_eq!(format!("{err}"), "world blob access denied");
    assert!(!format!("{err:?}").is_empty());

    let Some((hub, _opener, world)) = build_fixture("world-traits", "traits", Some("us")) else {
        return;
    };
    let Ok(issued) = world.issue("member".to_owned(), WorldScopes::JOIN).await else {
        let _ = world.shutdown().await;
        return;
    };
    let caller = VerifiedWorldCaller {
        binding_id: "abcdef0123456789abcdef0123456789".to_owned(),
        jurisdiction: WorldCallerJurisdiction::Us,
    };

    let resolved = resolve_world_blob_authorization(&hub, Some(&caller), "traits", issued.1).await;
    assert!(resolved.is_ok());
    if let Ok(auth) = resolved {
        let cloned = auth.clone();
        assert_eq!(auth, cloned);
        assert_eq!(auth.world_id(), "world-traits");
        assert_eq!(auth.jurisdiction(), WorldCallerJurisdiction::Us);
        assert_eq!(auth.participant_id(), issued.0.id);
        assert!(!format!("{auth:?}").is_empty());
    }
    let _ = world.shutdown().await;
}
