//! Read-only admission for a future partition-local world-blob adapter.
//!
//! No transport or blob store is enabled here. A successful resolution proves
//! current JOIN authority, not that a particular hash belongs to the world.

use crate::world::JoinCapability;
use crate::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use crate::world_hub::WorldHub;

/// Point-in-time world admission, not a cacheable grant or a blob reference.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorldBlobAuthorization {
    world_id: String,
    jurisdiction: WorldCallerJurisdiction,
    participant_id: u64,
}

impl WorldBlobAuthorization {
    /// The actor's immutable identity, never a hub alias or hosted binding id.
    #[must_use]
    pub fn world_id(&self) -> &str {
        &self.world_id
    }

    /// The server-configured partition which admitted this caller.
    #[must_use]
    pub const fn jurisdiction(&self) -> WorldCallerJurisdiction {
        self.jurisdiction
    }

    /// The current participant authorized by the world's capability ledger.
    #[must_use]
    pub const fn participant_id(&self) -> u64 {
        self.participant_id
    }
}

/// Uniform refusal: callers must not learn which admission check failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("world blob access denied")]
pub struct WorldBlobAccessDenied;

/// Resolve an existing world after checking trusted caller jurisdiction.
///
/// Caller evidence must come from the hosted context verifier, not request
/// fields. Legacy/unassigned hubs and cross-jurisdiction guests are refused.
/// No admin credential is accepted, so this path never creates a world.
///
/// Each blob operation must resolve afresh, then enforce world-owned references
/// and partition-local storage. Revocation can occur immediately after this
/// check; this result must not be retained as a session or download grant.
///
/// # Errors
/// Returns the same refusal for missing/foreign caller, unassigned partition,
/// unknown world, failed actor, or invalid/revoked/insufficient capability.
pub async fn resolve_world_blob_authorization(
    hub: &WorldHub,
    caller: Option<&VerifiedWorldCaller>,
    name: &str,
    capability: JoinCapability,
) -> Result<WorldBlobAuthorization, WorldBlobAccessDenied> {
    let caller = caller.ok_or(WorldBlobAccessDenied)?;
    // Legacy hubs deliberately admit every partition in their other APIs.
    // Blob admission must require an explicitly configured partition instead.
    if hub.partition().is_none()
        || !hub.admits_caller_jurisdiction(Some(caller.jurisdiction.as_str()))
    {
        return Err(WorldBlobAccessDenied);
    }
    let lease = hub
        .lease(Some(name), None)
        .await
        .map_err(|_| WorldBlobAccessDenied)?;
    let world = lease.service().world();
    let participant_id = world
        .participant_id(capability)
        .await
        .map_err(|_| WorldBlobAccessDenied)?;
    Ok(WorldBlobAuthorization {
        world_id: world.world_id().to_owned(),
        // The exact configured partition match above makes this server-owned,
        // not a routing hint. Never substitute the caller's binding identity.
        jurisdiction: caller.jurisdiction,
        participant_id,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use proptest::prelude::*;

    use super::*;
    use crate::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
    use crate::world_hub::{HubLimits, OpenFuture, WorldOpener};
    use crate::world_session::WorldService;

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

    fn fixture(partition: Option<&'static str>) -> (WorldHub, Arc<CountingOpener>, WorldHandle) {
        let world = WorldHandle::spawn(
            WorldCore::new("immutable-world-id", WorldLimits::default()).unwrap(),
        );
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

    fn caller(jurisdiction: WorldCallerJurisdiction) -> VerifiedWorldCaller {
        VerifiedWorldCaller {
            binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
            jurisdiction,
        }
    }

    /// Oracle: live actor JOIN ledger + immutable actor identity; hub aliases
    /// and hosted bindings never become world identities or participant ids.
    #[tokio::test]
    async fn test_authoritative_identity_and_live_revocation() {
        let (hub, opener, world) = fixture(Some("us"));
        let issued = world
            .issue("member".to_owned(), WorldScopes::JOIN)
            .await
            .unwrap();
        let caller = caller(WorldCallerJurisdiction::Us);
        let resolved =
            resolve_world_blob_authorization(&hub, Some(&caller), "alias", issued.1.clone())
                .await
                .unwrap();
        assert_eq!(resolved.world_id(), "immutable-world-id");
        assert_ne!(resolved.world_id(), caller.binding_id);
        assert_eq!(resolved.jurisdiction(), WorldCallerJurisdiction::Us);
        assert_eq!(resolved.participant_id(), issued.0.id);
        assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
        world.revoke(issued.0.id).await.unwrap();
        assert_eq!(
            resolve_world_blob_authorization(&hub, Some(&caller), "alias", issued.1).await,
            Err(WorldBlobAccessDenied)
        );
        world.shutdown().await.unwrap();
    }

    /// Oracle: only the target actor's current JOIN ledger grants admission;
    /// absent names and wrong-world capabilities share the uniform refusal.
    #[tokio::test]
    async fn test_unknown_wrong_world_and_insufficient_capabilities() {
        let (hub, opener, world) = fixture(Some("us"));
        let other =
            WorldHandle::spawn(WorldCore::new("other-world", WorldLimits::default()).unwrap());
        let foreign = other
            .issue("member".to_owned(), WorldScopes::JOIN)
            .await
            .unwrap();
        // A capability without JOIN is never minted, so it can never admit.
        assert!(
            world
                .issue("writer".to_owned(), WorldScopes::INPUT)
                .await
                .is_err()
        );
        let caller = caller(WorldCallerJurisdiction::Us);
        for (name, token) in [("absent", foreign.1.clone()), ("alias", foreign.1)] {
            assert_eq!(
                resolve_world_blob_authorization(&hub, Some(&caller), name, token).await,
                Err(WorldBlobAccessDenied)
            );
        }
        assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
        assert_eq!(hub.open_count(), 1);
        world.shutdown().await.unwrap();
        other.shutdown().await.unwrap();
    }

    proptest! {
        /// Oracle: for every name and nonmatching/missing caller or unassigned
        /// hub, admission refuses before *any* opener lookup, open or creation.
        #[test]
        fn test_jurisdiction_denial_precedes_lookup(name in "[a-z0-9_-]{1,40}", choice in 0u8..5) {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let (partition, caller) = match choice {
                    0 => (Some("us"), None),
                    1 => (Some("us"), Some(caller(WorldCallerJurisdiction::Eu))),
                    2 => (Some("us"), Some(caller(WorldCallerJurisdiction::Fedramp))),
                    3 => (None, Some(caller(WorldCallerJurisdiction::Us))),
                    _ => (Some("unsupported"), Some(caller(WorldCallerJurisdiction::Us))),
                };
                let (hub, opener, world) = fixture(partition);
                let issued = world.issue("member".to_owned(), WorldScopes::JOIN).await.unwrap();
                prop_assert_eq!(resolve_world_blob_authorization(&hub, caller.as_ref(), &name, issued.1).await, Err(WorldBlobAccessDenied));
                prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
                prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
                prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
                prop_assert_eq!(hub.open_count(), 0);
                world.shutdown().await.unwrap();
                Ok(())
            })?;
        }
    }
}
