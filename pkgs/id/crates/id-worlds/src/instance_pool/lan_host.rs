//! One-call LAN game host controller with signed Shape 2 tickets, validated
//! custom encrypted relays, path telemetry, and zero-downtime shape graduation.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;

use ed25519_dalek::SigningKey;
use id_core::connectivity::{
    ConnectionPathKind, PathTelemetrySnapshot, PathTelemetryTracker, RelayUrlError,
    validate_relay_url,
};
use id_sync::lan_ticket::{LanGameDirectory, LanTicketError, Shape2Ticket, Shape2TicketPayload};
use serde::{Deserialize, Serialize};

use super::{
    GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator, LanGameRegistration,
    PoolError, verify_graduation_invariants,
};

/// Errors produced by [`LanGameHostController`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LanHostError {
    /// Custom relay URL failed fail-closed validation.
    #[error(transparent)]
    InvalidRelayUrl(#[from] RelayUrlError),
    /// Shape 2 ticket minting or directory admission failed.
    #[error(transparent)]
    Ticket(#[from] LanTicketError),
    /// Underlying instance pool operation failed.
    #[error(transparent)]
    Pool(#[from] PoolError),
    /// Hosting-shape graduation violated world invariance.
    #[error(transparent)]
    Graduation(#[from] GraduationError),
    /// No graduation snapshot was recorded for the requested instance.
    #[error("hosted LAN game instance `{0}` not found")]
    HostedInstanceNotFound(String),
}

/// Request parameters for one-call [`LanGameHostController::host_game_on_lan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanHostRequest {
    /// Game or utility registration metadata.
    pub registration: LanGameRegistration,
    /// Stable world identifier preserved across any future shape graduations.
    pub world_id: String,
    /// Immutable journal schema identifier (e.g. `id.journal/v1`).
    pub journal_schema: String,
    /// Immutable capability set granted to the world.
    pub capabilities: BTreeSet<String>,
    /// Canonical `iroh_tickets::endpoint::EndpointTicket` string for this host.
    pub endpoint_ticket: String,
    /// Validated encrypted home/community relay URLs.
    pub home_relay_urls: Vec<String>,
    /// Local LAN direct socket hints.
    pub lan_addrs: Vec<SocketAddr>,
    /// Content-addressed digest of world/app facts.
    pub facts_hash: [u8; 32],
    /// Initial hosting shape.
    pub hosting_shape: HostingShape,
    /// Optional persistence override (defaults to `registration.default_persistence`).
    pub persistence: Option<InstancePersistenceClass>,
    /// Ticket validity window in milliseconds.
    pub ttl_ms: u64,
    /// Initial connection path classification (e.g. `EncryptedRelay` or `LanDirect`).
    pub initial_path: ConnectionPathKind,
}

/// Result of hosting or graduating a game instance on LAN.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostedLanGame {
    /// Spawned/updated instance descriptor in the pool.
    pub instance: GameInstanceDescriptor,
    /// Signed Shape 2 ticket advertising this instance.
    pub ticket: Shape2Ticket,
    /// Compact `id-ticket://v2/...` URI encoding of `ticket`.
    pub ticket_uri: String,
    /// Recorded graduation invariant snapshot.
    pub graduation_snapshot: GraduationSnapshot,
    /// Live path telemetry snapshot for this hosted instance.
    pub telemetry: PathTelemetrySnapshot,
}

/// Unified LAN game host controller bridging [`InstancePoolOrchestrator`],
/// [`LanGameDirectory`], [`Shape2Ticket`], and [`PathTelemetryTracker`].
#[derive(Clone, Debug)]
pub struct LanGameHostController {
    pool: InstancePoolOrchestrator,
    directory: LanGameDirectory,
    hosted: BTreeMap<String, HostedLanGame>,
    trackers: BTreeMap<String, PathTelemetryTracker>,
}

impl LanGameHostController {
    /// Creates a controller for `local_node_id` with default LAN directory bounds.
    #[must_use]
    pub fn new(local_node_id: impl Into<String>, config: InstancePoolConfig) -> Self {
        Self::from_pool(InstancePoolOrchestrator::new(local_node_id, config))
    }

    /// Creates a controller hydrated from an existing [`InstancePoolOrchestrator`].
    #[must_use]
    pub fn from_pool(pool: InstancePoolOrchestrator) -> Self {
        Self {
            pool,
            directory: LanGameDirectory::default(),
            hosted: BTreeMap::new(),
            trackers: BTreeMap::new(),
        }
    }

    /// Advances the underlying pool's next monotonic instance sequence number.
    pub fn set_next_instance_seq(&mut self, seq: u64) {
        self.pool.set_next_instance_seq(seq);
    }

    /// Restores a previously persisted [`HostedLanGame`] into the controller
    /// and its underlying pool, preserving the exact `instance_id`.
    ///
    /// # Errors
    ///
    /// Returns [`LanHostError::Pool`] if the underlying pool rejects restoring
    /// the instance descriptor.
    pub fn restore_hosted_game(&mut self, hosted: HostedLanGame) -> Result<(), LanHostError> {
        self.pool.restore_instance(hosted.instance.clone())?;
        self.hosted
            .insert(hosted.instance.instance_id.clone(), hosted);
        Ok(())
    }

    /// Read-only view of the underlying [`InstancePoolOrchestrator`].
    #[must_use]
    pub const fn pool(&self) -> &InstancePoolOrchestrator {
        &self.pool
    }

    /// Mutable access to the underlying [`InstancePoolOrchestrator`].
    pub const fn pool_mut(&mut self) -> &mut InstancePoolOrchestrator {
        &mut self.pool
    }

    /// Read-only view of the verified [`LanGameDirectory`].
    #[must_use]
    pub const fn directory(&self) -> &LanGameDirectory {
        &self.directory
    }

    /// Mutable access to the verified [`LanGameDirectory`].
    pub const fn directory_mut(&mut self) -> &mut LanGameDirectory {
        &mut self.directory
    }

    /// One-call LAN game hosting: validates custom encrypted relay URLs,
    /// `world_id`, `journal_schema`, spawns the instance in the pool, mints a
    /// signed [`Shape2Ticket`] and compact URI, publishes it into
    /// [`LanGameDirectory`], and initializes [`PathTelemetryTracker`].
    ///
    /// Strictly atomic: any validation, pool, signing, or directory error
    /// leaves `self` completely unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`LanHostError::Graduation`] if `world_id` or `journal_schema`
    /// is blank, [`LanHostError::InvalidRelayUrl`] if any custom relay URL
    /// fails validation, [`LanHostError::Pool`] if spawning the instance fails,
    /// or [`LanHostError::Ticket`] if ticket signing, URI encoding, or
    /// directory admission fails.
    pub fn host_game_on_lan(
        &mut self,
        req: LanHostRequest,
        signing_key: &SigningKey,
        now_ms: u64,
    ) -> Result<HostedLanGame, LanHostError> {
        if req.world_id.trim().is_empty() {
            return Err(LanHostError::Graduation(GraduationError::EmptyField {
                field: "world_id",
            }));
        }
        if req.journal_schema.trim().is_empty() {
            return Err(LanHostError::Graduation(GraduationError::EmptyField {
                field: "journal_schema",
            }));
        }
        for relay in &req.home_relay_urls {
            let _ = validate_relay_url(relay)?;
        }

        let mut staged_pool = self.pool.clone();
        let app_id = req.registration.app_id.clone();
        staged_pool.register_game(req.registration);
        let instance = staged_pool.spawn_local_instance(
            &app_id,
            Some(req.world_id.clone()),
            req.hosting_shape,
            req.persistence,
            now_ms,
        )?;

        let mut tracker = PathTelemetryTracker::new();
        let initial_remote = req
            .lan_addrs
            .first()
            .map(ToString::to_string)
            .or_else(|| req.home_relay_urls.first().cloned());
        let _ = tracker.observe_path(req.initial_path, None, initial_remote, now_ms);

        let ticket = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: req.endpoint_ticket,
                world_id: instance.world_id.clone(),
                app_id: instance.app_id.clone(),
                instance_id: instance.instance_id.clone(),
                hosting_shape: req.hosting_shape.as_str().to_owned(),
                home_relay_urls: req.home_relay_urls,
                lan_addrs: req.lan_addrs,
                facts_hash: req.facts_hash,
                path_status: req.initial_path,
                issued_at_ms: now_ms,
                ttl_ms: req.ttl_ms,
            },
            signing_key,
        )?;
        let ticket_uri = ticket.to_uri()?;

        let mut staged_directory = self.directory.clone();
        staged_directory.upsert_ticket(
            ticket.clone(),
            instance.title.clone(),
            instance.active_players,
            instance.max_players,
            now_ms,
        )?;

        let graduation_snapshot = GraduationSnapshot {
            world_id: instance.world_id.clone(),
            journal_schema: req.journal_schema,
            capabilities: req.capabilities,
            shape: req.hosting_shape,
        };
        let telemetry = tracker.snapshot();
        let hosted = HostedLanGame {
            instance: instance.clone(),
            ticket,
            ticket_uri,
            graduation_snapshot,
            telemetry,
        };

        // All validations and cryptographic steps succeeded: commit atomically.
        self.pool = staged_pool;
        self.directory = staged_directory;
        self.trackers.insert(instance.instance_id.clone(), tracker);
        self.hosted.insert(instance.instance_id, hosted.clone());
        Ok(hosted)
    }

    /// Performs zero-downtime hosting-shape graduation (for example,
    /// `SoloLan -> FriendTicket -> CommunityHub -> HostedBackstop`),
    /// enforcing that `world_id`, `journal_schema`, `capabilities`, and
    /// `persistence` class remain strictly invariant while re-minting a fresh
    /// signed [`Shape2Ticket`] and updating [`LanGameDirectory`].
    ///
    /// Strictly atomic: any validation, signing, or directory error leaves
    /// `self.pool`, `self.directory`, and `self.hosted` completely unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`LanHostError::InvalidRelayUrl`] if any updated relay URL
    /// fails validation, [`LanHostError::HostedInstanceNotFound`] if
    /// `instance_id` is unknown, [`LanHostError::Graduation`] if graduation
    /// invariants are violated, [`LanHostError::Pool`] if updating the pool
    /// shape fails, or [`LanHostError::Ticket`] if re-minting or publishing
    /// the ticket fails.
    pub fn graduate_instance_shape(
        &mut self,
        instance_id: &str,
        target_shape: HostingShape,
        updated_relay_urls: Vec<String>,
        ttl_ms: u64,
        signing_key: &SigningKey,
        now_ms: u64,
    ) -> Result<HostedLanGame, LanHostError> {
        for relay in &updated_relay_urls {
            let _ = validate_relay_url(relay)?;
        }
        let existing = self
            .hosted
            .get(instance_id)
            .cloned()
            .ok_or_else(|| LanHostError::HostedInstanceNotFound(instance_id.to_owned()))?;

        let after_snapshot = GraduationSnapshot {
            world_id: existing.graduation_snapshot.world_id.clone(),
            journal_schema: existing.graduation_snapshot.journal_schema.clone(),
            capabilities: existing.graduation_snapshot.capabilities.clone(),
            shape: target_shape,
        };
        verify_graduation_invariants(&existing.graduation_snapshot, &after_snapshot)?;

        let mut staged_pool = self.pool.clone();
        let updated_instance = staged_pool
            .set_instance_shape(instance_id, target_shape)?
            .clone();
        let current_path = self
            .trackers
            .get(instance_id)
            .and_then(PathTelemetryTracker::current_path)
            .unwrap_or(existing.ticket.path_status);

        let new_ticket = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: existing.ticket.endpoint_ticket,
                world_id: updated_instance.world_id.clone(),
                app_id: updated_instance.app_id.clone(),
                instance_id: updated_instance.instance_id.clone(),
                hosting_shape: target_shape.as_str().to_owned(),
                home_relay_urls: updated_relay_urls,
                lan_addrs: existing.ticket.lan_addrs,
                facts_hash: existing.ticket.facts_hash,
                path_status: current_path,
                issued_at_ms: now_ms,
                ttl_ms,
            },
            signing_key,
        )?;
        let ticket_uri = new_ticket.to_uri()?;

        let mut staged_directory = self.directory.clone();
        staged_directory.upsert_ticket(
            new_ticket.clone(),
            updated_instance.title.clone(),
            updated_instance.active_players,
            updated_instance.max_players,
            now_ms,
        )?;

        let telemetry = self
            .trackers
            .get(instance_id)
            .map(PathTelemetryTracker::snapshot)
            .unwrap_or(existing.telemetry);
        let updated = HostedLanGame {
            instance: updated_instance,
            ticket: new_ticket,
            ticket_uri,
            graduation_snapshot: after_snapshot,
            telemetry,
        };

        // All validations and signing succeeded: commit atomically.
        self.pool = staged_pool;
        self.directory = staged_directory;
        self.hosted.insert(instance_id.to_owned(), updated.clone());
        Ok(updated)
    }

    /// Records a live path upgrade or fallback (for example,
    /// `EncryptedRelay -> LanDirect`) for a hosted instance.
    ///
    /// # Errors
    ///
    /// Returns [`LanHostError::HostedInstanceNotFound`] if `instance_id` is
    /// not managed by this controller.
    pub fn observe_instance_path(
        &mut self,
        instance_id: &str,
        new_path: ConnectionPathKind,
        rtt_ms: Option<u64>,
        remote_addr: Option<String>,
        now_ms: u64,
    ) -> Result<PathTelemetrySnapshot, LanHostError> {
        let hosted = self
            .hosted
            .get_mut(instance_id)
            .ok_or_else(|| LanHostError::HostedInstanceNotFound(instance_id.to_owned()))?;
        let tracker = self.trackers.entry(instance_id.to_owned()).or_default();
        let _ = tracker.observe_path(new_path, rtt_ms, remote_addr.clone(), now_ms);
        let snap = tracker.snapshot();
        hosted.telemetry = snap.clone();
        let _ = self.directory.record_path_upgrade(
            &hosted.instance.world_id,
            instance_id,
            new_path,
            rtt_ms,
            remote_addr,
            now_ms,
        );
        Ok(snap)
    }

    /// Looks up a hosted game record by `instance_id`.
    #[must_use]
    pub fn hosted_game(&self, instance_id: &str) -> Option<&HostedLanGame> {
        self.hosted.get(instance_id)
    }

    /// Lists all hosted games managed by this controller.
    #[must_use]
    pub fn hosted_games(&self) -> Vec<&HostedLanGame> {
        self.hosted.values().collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use ed25519_dalek::SigningKey;
    use id_core::connectivity::ConnectionPathKind;
    use id_sync::lan_ticket::{Shape2Ticket, endpoint_ticket_for_addr};
    use iroh::{EndpointAddr, TransportAddr};
    use iroh_base::SecretKey;
    use proptest::prelude::*;

    use super::*;

    fn arb_hosting_shape() -> impl Strategy<Value = HostingShape> {
        prop_oneof![
            Just(HostingShape::SoloLan),
            Just(HostingShape::FriendTicket),
            Just(HostingShape::CommunityHub),
            Just(HostingShape::HostedBackstop),
        ]
    }

    fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
        prop_oneof![
            Just(ConnectionPathKind::LanDirect),
            Just(ConnectionPathKind::WanDirectHolePunched),
            Just(ConnectionPathKind::EncryptedRelay),
        ]
    }

    fn arb_persistence() -> impl Strategy<Value = InstancePersistenceClass> {
        prop_oneof![
            Just(InstancePersistenceClass::Ephemeral),
            (1u64..=3600).prop_map(|secs| InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: secs,
            }),
            ("[a-z0-9_-]{3,16}", prop::option::of("[a-z0-9_-]{3,16}")).prop_map(
                |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id,
                    lease_id,
                }
            ),
        ]
    }

    fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
        let secret = SecretKey::from_bytes(&[seed; 32]);
        let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)), port);
        let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
        endpoint_ticket_for_addr(addr)
    }

    fn make_request(
        app_id: &str,
        world_id: String,
        journal_schema: String,
        capabilities: BTreeSet<String>,
        home_relay_urls: Vec<String>,
        hosting_shape: HostingShape,
        persistence: InstancePersistenceClass,
        initial_path: ConnectionPathKind,
        ttl_ms: u64,
        seed: u8,
    ) -> LanHostRequest {
        LanHostRequest {
            registration: LanGameRegistration {
                app_id: app_id.to_owned(),
                title: format!("Title {app_id}"),
                max_players: 4,
                supports_spectators: true,
                default_persistence: persistence.clone(),
                requires_cross_world_write: false,
            },
            world_id,
            journal_schema,
            capabilities,
            endpoint_ticket: sample_endpoint_ticket(seed, 4433),
            home_relay_urls,
            lan_addrs: vec![SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)),
                4433,
            )],
            facts_hash: [seed; 32],
            hosting_shape,
            persistence: Some(persistence),
            ttl_ms,
            initial_path,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn host_game_on_lan_mints_verifiable_ticket_and_json_roundtrips(
            world_id in "[a-z][a-z0-9_-]{2,20}",
            journal_schema in "[a-z][a-z0-9./_-]{2,20}",
            caps in prop::collection::btree_set("[a-z][a-z0-9._-]{1,12}", 0..4),
            shape in arb_hosting_shape(),
            persistence in arb_persistence(),
            path in arb_path_kind(),
            now_ms in 1_000u64..10_000_000,
            ttl_ms in 1_000u64..3_600_000,
            seed in 1u8..=250,
        ) {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let mut ctrl = LanGameHostController::new("node-prop", InstancePoolConfig::default());
            let req = make_request(
                "chess",
                world_id.clone(),
                journal_schema.clone(),
                caps.clone(),
                vec!["https://relay.example.com".to_owned()],
                shape,
                persistence.clone(),
                path,
                ttl_ms,
                seed,
            );
            let hosted = ctrl.host_game_on_lan(req, &key, now_ms).expect("valid host request");

            // Ticket URI round-trips and verifies strictly under the signing key.
            let decoded = Shape2Ticket::from_uri(&hosted.ticket_uri, Some(now_ms))
                .expect("ticket URI decodes and verifies");
            prop_assert_eq!(&decoded, &hosted.ticket);
            prop_assert!(hosted.ticket.verify(Some(now_ms)).is_ok());

            // Graduation snapshot and controller lookups reflect the exact hosted state.
            prop_assert_eq!(&hosted.graduation_snapshot.world_id, &world_id);
            prop_assert_eq!(&hosted.graduation_snapshot.journal_schema, &journal_schema);
            prop_assert_eq!(&hosted.graduation_snapshot.capabilities, &caps);
            prop_assert_eq!(hosted.graduation_snapshot.shape, shape);
            prop_assert_eq!(&hosted.instance.persistence, &persistence);
            prop_assert_eq!(ctrl.hosted_game(&hosted.instance.instance_id), Some(&hosted));
            prop_assert_eq!(ctrl.hosted_games().len(), 1);

            // HostedLanGame JSON serialization round-trips losslessly.
            let json = serde_json::to_string(&hosted).expect("serialize HostedLanGame");
            let back: HostedLanGame = serde_json::from_str(&json).expect("deserialize HostedLanGame");
            prop_assert_eq!(back, hosted);
        }

        #[test]
        fn host_game_on_lan_rejects_empty_fields_or_plaintext_relays_atomically(
            bad_kind in 0u8..3,
            ws in "[ \t\n]{0,6}",
            seed in 1u8..=250,
        ) {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let mut ctrl = LanGameHostController::new("node-atomic", InstancePoolConfig::default());
            let (world_id, schema, relays) = match bad_kind {
                0 => (ws, "id.journal/v1".to_owned(), vec!["https://relay.example.com".to_owned()]),
                1 => ("world-ok".to_owned(), ws, vec!["https://relay.example.com".to_owned()]),
                _ => (
                    "world-ok".to_owned(),
                    "id.journal/v1".to_owned(),
                    vec!["http://insecure-relay.example.com".to_owned()],
                ),
            };
            let req = make_request(
                "chess",
                world_id,
                schema,
                BTreeSet::new(),
                relays,
                HostingShape::FriendTicket,
                InstancePersistenceClass::Ephemeral,
                ConnectionPathKind::EncryptedRelay,
                60_000,
                seed,
            );
            let err = ctrl.host_game_on_lan(req, &key, 10_000);
            prop_assert!(err.is_err());
            prop_assert!(ctrl.hosted_games().is_empty());
            prop_assert!(ctrl.pool().instances_for_app("chess").is_empty());
            prop_assert!(ctrl.directory().is_empty());
        }

        #[test]
        fn graduate_instance_shape_preserves_world_invariants_and_is_atomic_on_error(
            world_id in "[a-z][a-z0-9_-]{2,16}",
            journal_schema in "[a-z][a-z0-9./_-]{2,16}",
            caps in prop::collection::btree_set("[a-z][a-z0-9._-]{1,10}", 0..4),
            initial_shape in arb_hosting_shape(),
            target_shape in arb_hosting_shape(),
            persistence in arb_persistence(),
            seed in 1u8..=250,
        ) {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let mut ctrl = LanGameHostController::new("node-grad", InstancePoolConfig::default());
            let req = make_request(
                "go",
                world_id.clone(),
                journal_schema.clone(),
                caps.clone(),
                vec!["https://relay-a.example.com".to_owned()],
                initial_shape,
                persistence.clone(),
                ConnectionPathKind::LanDirect,
                60_000,
                seed,
            );
            let before = ctrl.host_game_on_lan(req, &key, 10_000).expect("initial host");
            let id = before.instance.instance_id.clone();

            // Invalid relay URL during graduation must fail closed and leave state untouched.
            let bad = ctrl.graduate_instance_shape(
                &id,
                target_shape,
                vec!["http://plaintext.example.com".to_owned()],
                60_000,
                &key,
                11_000,
            );
            prop_assert!(matches!(bad, Err(LanHostError::InvalidRelayUrl(_))));
            prop_assert_eq!(ctrl.hosted_game(&id), Some(&before));

            // Valid graduation preserves world_id, journal_schema, capabilities, and persistence.
            let after = ctrl
                .graduate_instance_shape(
                    &id,
                    target_shape,
                    vec!["https://relay-b.example.com".to_owned()],
                    120_000,
                    &key,
                    12_000,
                )
                .expect("valid graduation");
            prop_assert_eq!(&after.instance.world_id, &world_id);
            prop_assert_eq!(&after.graduation_snapshot.world_id, &world_id);
            prop_assert_eq!(&after.graduation_snapshot.journal_schema, &journal_schema);
            prop_assert_eq!(&after.graduation_snapshot.capabilities, &caps);
            prop_assert_eq!(&after.instance.persistence, &persistence);
            prop_assert_eq!(after.instance.hosting_shape, target_shape);
            prop_assert_eq!(after.graduation_snapshot.shape, target_shape);
            prop_assert!(after.ticket.verify(Some(12_000)).is_ok());
        }

        #[test]
        fn observe_instance_path_updates_hosted_and_rejects_unknown(
            unknown_id in "[a-z][a-z0-9_-]{3,16}",
            new_path in arb_path_kind(),
            rtt_ms in prop::option::of(1u64..500),
            seed in 1u8..=250,
        ) {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let mut ctrl = LanGameHostController::new("node-path", InstancePoolConfig::default());
            prop_assert!(matches!(
                ctrl.observe_instance_path(&unknown_id, new_path, rtt_ms, None, 1_000),
                Err(LanHostError::HostedInstanceNotFound(_))
            ));

            let req = make_request(
                "tetris",
                "world-path".to_owned(),
                "id.journal/v1".to_owned(),
                BTreeSet::new(),
                vec!["https://relay.example.com".to_owned()],
                HostingShape::SoloLan,
                InstancePersistenceClass::Ephemeral,
                ConnectionPathKind::EncryptedRelay,
                60_000,
                seed,
            );
            let hosted = ctrl.host_game_on_lan(req, &key, 1_000).expect("host");
            let snap = ctrl
                .observe_instance_path(
                    &hosted.instance.instance_id,
                    new_path,
                    rtt_ms,
                    Some("192.168.1.99:4433".to_owned()),
                    2_000,
                )
                .expect("observe path");
            prop_assert_eq!(snap.current_path, Some(new_path));
            prop_assert_eq!(
                ctrl.hosted_game(&hosted.instance.instance_id)
                    .expect("hosted exists")
                    .telemetry
                    .current_path,
                Some(new_path)
            );
        }
    }
}
