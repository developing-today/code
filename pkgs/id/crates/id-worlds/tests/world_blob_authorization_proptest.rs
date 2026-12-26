//! Property-based tests for `id_worlds::world_blob_authorization` (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldOpener, WorldHub};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct CountingOpener {
    partition: Option<&'static str>,
    service: WorldService,
    lookups: AtomicUsize,
    opens: AtomicUsize,
    creates: AtomicUsize,
}

impl WorldOpener for CountingOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async move { Ok((name == "alias").then(|| self.service.clone())) })
    }

    fn exists(&self, name: &str) -> bool {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        name == "alias"
    }

    fn list(&self) -> Vec<String> {
        vec!["alias".to_owned()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn fixture(
    partition: Option<&'static str>,
    world_id: &str,
) -> (WorldHub, Arc<CountingOpener>, WorldHandle) {
    let world = WorldHandle::spawn(WorldCore::new(world_id, WorldLimits::default()).unwrap());
    let opener = Arc::new(CountingOpener {
        partition,
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        lookups: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        opener.clone(),
        Some("admin".to_owned()),
        "alias",
        HubLimits::default(),
    );
    (hub, opener, world)
}

fn jurisdiction_pair(idx: u8) -> (&'static str, WorldCallerJurisdiction) {
    match idx % 3 {
        0 => ("us", WorldCallerJurisdiction::Us),
        1 => ("eu", WorldCallerJurisdiction::Eu),
        _ => ("fedramp", WorldCallerJurisdiction::Fedramp),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Matching server partition and verified caller jurisdiction always resolves
    /// to the actor's immutable world_id (never the hub alias or binding_id) and
    /// never triggers world creation.
    #[test]
    fn matching_jurisdiction_admits_authoritative_identity(
        j_idx in 0u8..3,
        binding_hex in "[0-9a-f]{32}",
        label in "[a-z0-9_-]{1,24}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (part_str, jurisdiction) = jurisdiction_pair(j_idx);
            let (hub, opener, world) = fixture(Some(part_str), "immutable-world-id");
            let issued = world.issue(label, WorldScopes::JOIN).await.unwrap();
            let caller = VerifiedWorldCaller {
                binding_id: binding_hex.clone(),
                jurisdiction,
            };

            let auth = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                "alias",
                issued.1,
            )
            .await
            .unwrap();

            prop_assert_eq!(auth.world_id(), "immutable-world-id");
            prop_assert_ne!(auth.world_id(), "alias");
            prop_assert_ne!(auth.world_id(), binding_hex.as_str());
            prop_assert_eq!(auth.jurisdiction(), jurisdiction);
            prop_assert_eq!(auth.participant_id(), issued.0.id);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.shutdown().await.unwrap();
            Ok(())
        })?;
    }

    /// Any missing caller, unassigned hub partition, unsupported partition, or
    /// cross-jurisdiction mismatch refuses uniformly before any opener lookup or open.
    #[test]
    fn mismatch_or_unassigned_refuses_before_any_opener_call(
        world_name in "[a-z0-9_-]{1,32}",
        hub_j in 0u8..5,
        caller_j in 0u8..4,
    ) {
        let hub_part = match hub_j {
            0 => Some("us"),
            1 => Some("eu"),
            2 => Some("fedramp"),
            3 => None,
            _ => Some("unsupported"),
        };
        let caller = match caller_j {
            0 => Some(VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Us,
            }),
            1 => Some(VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Eu,
            }),
            2 => Some(VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: WorldCallerJurisdiction::Fedramp,
            }),
            _ => None,
        };
        let is_match = matches!(
            (hub_part, caller.as_ref().map(|c| c.jurisdiction.as_str())),
            (Some(p), Some(c)) if p == c
        );
        prop_assume!(!is_match);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (hub, opener, world) = fixture(hub_part, "immutable-world-id");
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .unwrap();

            let res = resolve_world_blob_authorization(
                &hub,
                caller.as_ref(),
                &world_name,
                issued.1,
            )
            .await;

            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            prop_assert_eq!(hub.open_count(), 0);

            world.shutdown().await.unwrap();
            Ok(())
        })?;
    }

    /// Revoking a participant's capability immediately denies subsequent blob
    /// authorization with the same uniform error as a foreign-world capability,
    /// while unrevoked participants remain admitted.
    #[test]
    fn revocation_and_foreign_world_share_uniform_refusal(
        j_idx in 0u8..3,
        revoke_first in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (part_str, jurisdiction) = jurisdiction_pair(j_idx);
            let (hub, opener, world) = fixture(Some(part_str), "primary-world");
            let foreign_world = WorldHandle::spawn(
                WorldCore::new("foreign-world", WorldLimits::default()).unwrap(),
            );

            let p1 = world
                .issue("alice".to_owned(), WorldScopes::JOIN)
                .await
                .unwrap();
            let p2 = world
                .issue("bob".to_owned(), WorldScopes::JOIN)
                .await
                .unwrap();
            let foreign = foreign_world
                .issue("mallory".to_owned(), WorldScopes::JOIN)
                .await
                .unwrap();

            let caller = VerifiedWorldCaller {
                binding_id: "abcdef0123456789abcdef0123456789".to_owned(),
                jurisdiction,
            };

            let (revoked, kept) = if revoke_first { (p1, p2) } else { (p2, p1) };
            world.revoke(revoked.0.id).await.unwrap();

            let revoked_res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                "alias",
                revoked.1,
            )
            .await;
            let foreign_res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                "alias",
                foreign.1,
            )
            .await;
            let kept_res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                "alias",
                kept.1,
            )
            .await;

            prop_assert_eq!(revoked_res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(foreign_res, Err(WorldBlobAccessDenied));
            let auth = kept_res.unwrap();
            prop_assert_eq!(auth.participant_id(), kept.0.id);
            prop_assert_eq!(auth.world_id(), "primary-world");
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.shutdown().await.unwrap();
            foreign_world.shutdown().await.unwrap();
            Ok(())
        })?;
    }

    /// Unknown aliases never create a world and return the uniform refusal.
    #[test]
    fn unknown_alias_never_creates_world(
        unknown_name in "[a-z0-9_-]{1,24}",
        j_idx in 0u8..3,
    ) {
        prop_assume!(unknown_name != "alias");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (part_str, jurisdiction) = jurisdiction_pair(j_idx);
            let (hub, opener, world) = fixture(Some(part_str), "primary-world");
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .unwrap();
            let caller = VerifiedWorldCaller {
                binding_id: "fedcba9876543210fedcba9876543210".to_owned(),
                jurisdiction,
            };

            let res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                &unknown_name,
                issued.1,
            )
            .await;

            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            world.shutdown().await.unwrap();
            Ok(())
        })?;
    }
}
