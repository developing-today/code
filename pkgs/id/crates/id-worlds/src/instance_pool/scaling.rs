//! Load-driven multi-instance scaling, spectator read-replica routing, and
//! authenticated `SpillPool` spillover orchestrator (`#6285`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};

use crate::capacity_honesty::{CapacityCurve, CapacityLevel, capacity_report};
use crate::world::ReplicaFreshness;
use crate::world::overload::OverloadLevel;
use crate::world::spill_controller::{CursorAuthenticator as _, SignedCursorAuthenticator};
use crate::world::spill_pool::{FailoverCause, SpillPool};

use super::{
    DrainCheckpointHook, GameInstanceDescriptor, HostingShape, InstancePersistenceClass,
    InstancePoolConfig, LanGameRegistration,
};

/// Role of a participant requesting placement into a game/utility instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantRole {
    /// Active player requiring write access on an authoritative instance.
    Player,
    /// Read-only observer eligible for fresh read-replica offload.
    Spectator,
}

/// Authenticated single-writer spillover cursor proof bound via
/// [`SignedCursorAuthenticator`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpillCursorProof {
    /// Spillover peer host identity.
    pub holder: String,
    /// Write lease epoch authenticated by `proof`.
    pub epoch: u64,
    /// Contiguous replayed journal position authenticated by `proof`.
    pub replayed_position: u64,
    /// 64-byte Ed25519 signature bytes minted by `sign_cursor_proof`.
    pub proof: Vec<u8>,
}

/// Deterministic scaling action emitted by [`InstancePoolOrchestrator::evaluate_scaling`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ScaleDecision {
    /// Pool is healthy and balanced; no scaling mutation needed.
    Hold,
    /// Spawn an additional local instance of `app_id`.
    SpawnLocal {
        /// Packaged application identifier.
        app_id: String,
        /// Human-readable trigger reason.
        reason: String,
    },
    /// Offload spectators of `instance_id` onto its verified read replica.
    RouteSpectatorsToReplica {
        /// Authoritative local instance identifier.
        instance_id: String,
        /// Read-replica host identity.
        replica_host: String,
        /// Exact verified replica sequence watermark.
        verified_through_sequence: u64,
    },
    /// Spill overflow traffic for `app_id` onto an authenticated `SpillPool` peer.
    SpillToPeer {
        /// Packaged application identifier.
        app_id: String,
        /// Selected healthy peer host identity.
        target_host: String,
        /// Verified single-writer cursor proof for `target_host`.
        cursor_proof: SpillCursorProof,
    },
    /// Drain an idle non-permanent instance, emitting `checkpoint_hook` for `AutoSaved`.
    DrainIdle {
        /// Idle instance identifier.
        instance_id: String,
        /// Present iff the instance is [`InstancePersistenceClass::AutoSaved`].
        checkpoint_hook: Option<DrainCheckpointHook>,
    },
}

/// Concrete placement decision returned by [`InstancePoolOrchestrator::route_participant`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "target", rename_all = "snake_case")]
pub enum RouteTarget {
    /// Placed onto an existing local authoritative instance.
    LocalInstance {
        /// Target instance identifier.
        instance_id: String,
        /// Bound world identifier.
        world_id: String,
    },
    /// Placed onto a freshly spawned local authoritative instance.
    SpawnedLocalInstance {
        /// Newly spawned instance identifier.
        instance_id: String,
        /// Bound world identifier.
        world_id: String,
    },
    /// Offloaded onto a verified read replica meeting the freshness lag bound.
    ReadReplica {
        /// Primary instance identifier mirrored by this replica.
        instance_id: String,
        /// Read-replica host identity.
        replica_host: String,
        /// Verified staleness watermark.
        freshness: ReplicaFreshness,
    },
    /// Spilled onto an authenticated healthy online peer node.
    SpilledPeer {
        /// Packaged application identifier.
        app_id: String,
        /// Selected spillover peer identity.
        target_host: String,
        /// Verified single-writer cursor proof.
        cursor_proof: SpillCursorProof,
    },
}

/// Errors produced by [`InstancePoolOrchestrator`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PoolError {
    /// Application slug is not registered with the pool.
    #[error("game/app `{0}` is not registered in instance pool")]
    UnregisteredApp(String),
    /// Referenced instance ID does not exist.
    #[error("instance `{0}` not found in pool")]
    InstanceNotFound(String),
    /// Local per-app instance cap reached and no eligible spillover peer exists.
    #[error("pool at capacity for `{app_id}` and no authenticated spill peer is eligible")]
    PoolSaturated {
        /// Application slug that could not be placed.
        app_id: String,
    },
    /// App does not allow spectator participants.
    #[error("app `{0}` does not support spectators")]
    SpectatorsNotSupported(String),
    /// Spill cursor proof failed [`SignedCursorAuthenticator`] verification.
    #[error("spill cursor proof authentication failed for holder `{0}`")]
    InvalidSpillCursorProof(String),
    /// Attempted to force-drain a [`InstancePersistenceClass::PinnedPermanent`] instance.
    #[error("instance `{0}` is pinned permanent and cannot be drained")]
    PinnedPermanentProtected(String),
    /// Attempted to restore a descriptor whose `instance_id` already exists in the pool.
    #[error("instance `{0}` already exists in pool")]
    DuplicateInstanceId(String),
}

/// Orchestrates `1..N` live game/utility instances per `app_id` across the
/// local node and online `SpillPool` peers (`#6285`).
#[derive(Clone, Debug)]
pub struct InstancePoolOrchestrator {
    local_node_id: String,
    config: InstancePoolConfig,
    registrations: BTreeMap<String, LanGameRegistration>,
    instances: BTreeMap<String, GameInstanceDescriptor>,
    spill_pool: SpillPool,
    configured_spill_peers: BTreeSet<String>,
    cursor_auth: SignedCursorAuthenticator,
    peer_cursor_proofs: BTreeMap<String, SpillCursorProof>,
    overload_level: OverloadLevel,
    capacity_curves: Vec<CapacityCurve>,
    next_instance_seq: u64,
}

fn parse_instance_seq_suffix(instance_id: &str) -> Option<u64> {
    let (_, tail) = instance_id.rsplit_once("-inst-")?;
    tail.parse::<u64>().ok()
}

impl InstancePoolOrchestrator {
    /// Creates an empty pool orchestrator owned by `local_node_id`.
    #[must_use]
    pub fn new(local_node_id: impl Into<String>, config: InstancePoolConfig) -> Self {
        Self {
            local_node_id: local_node_id.into(),
            config,
            registrations: BTreeMap::new(),
            instances: BTreeMap::new(),
            spill_pool: SpillPool::default(),
            configured_spill_peers: BTreeSet::new(),
            cursor_auth: SignedCursorAuthenticator::new(),
            peer_cursor_proofs: BTreeMap::new(),
            overload_level: OverloadLevel::Healthy,
            capacity_curves: Vec::new(),
            next_instance_seq: 1,
        }
    }

    /// Returns the next monotonic instance sequence number to allocate.
    #[must_use]
    pub const fn next_instance_seq(&self) -> u64 {
        self.next_instance_seq
    }

    /// Advances the next monotonic instance sequence number to at least `seq`
    /// (clamped to `>= 1` and never regressed below the current watermark).
    pub fn set_next_instance_seq(&mut self, seq: u64) {
        self.next_instance_seq = self.next_instance_seq.max(seq.max(1));
    }

    /// Local host node identity.
    #[must_use]
    pub fn local_node_id(&self) -> &str {
        &self.local_node_id
    }

    /// Active pool configuration.
    #[must_use]
    pub const fn config(&self) -> &InstancePoolConfig {
        &self.config
    }

    /// Current host overload level.
    #[must_use]
    pub const fn overload_level(&self) -> OverloadLevel {
        self.overload_level
    }

    /// Updates the current host [`OverloadLevel`].
    pub const fn set_overload_level(&mut self, level: OverloadLevel) {
        self.overload_level = level;
    }

    /// Updates the measured [`CapacityCurve`]s evaluated during scaling.
    pub fn set_capacity_curves(&mut self, curves: Vec<CapacityCurve>) {
        self.capacity_curves = curves;
    }

    /// Registers a game or utility application descriptor.
    pub fn register_game(&mut self, registration: LanGameRegistration) {
        self.registrations
            .insert(registration.app_id.clone(), registration);
    }

    /// Looks up a registered game or utility.
    #[must_use]
    pub fn registration(&self, app_id: &str) -> Option<&LanGameRegistration> {
        self.registrations.get(app_id)
    }

    /// Configures an online spillover peer in [`SpillPool`] and pins its
    /// Ed25519 verifying key in [`SignedCursorAuthenticator`].
    pub fn configure_spill_peer(&mut self, identity: impl Into<String>, key: VerifyingKey) {
        let identity = identity.into();
        let _ = self.spill_pool.configure(identity.clone());
        self.configured_spill_peers.insert(identity.clone());
        self.cursor_auth.pin(identity, key);
    }

    /// Records one authenticated renewal-cycle observation for a configured
    /// spillover peer.
    pub fn observe_spill_peer(
        &mut self,
        identity: &str,
        renewal_cycle: u64,
        authenticated: bool,
        reachable: bool,
        healthy: bool,
        replay_position: u64,
        journal_tip: u64,
        holder_count: u32,
    ) -> bool {
        self.spill_pool.observe(
            identity,
            renewal_cycle,
            authenticated,
            reachable,
            healthy,
            replay_position,
            journal_tip,
            self.config.max_spill_catch_up_lag,
            holder_count,
        )
    }

    /// Authenticates and stores a single-writer [`SpillCursorProof`] for a
    /// spillover peer using [`SignedCursorAuthenticator`]. Fails closed on any
    /// forged, unpinned, or mismatched proof.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::InvalidSpillCursorProof`] if the cursor proof fails
    /// cryptographic authentication.
    pub fn register_peer_cursor_proof(&mut self, proof: SpillCursorProof) -> Result<(), PoolError> {
        let ok = self.cursor_auth.authenticate_cursor(
            &proof.holder,
            proof.epoch,
            proof.replayed_position,
            &proof.proof,
        );
        if !ok {
            return Err(PoolError::InvalidSpillCursorProof(proof.holder));
        }
        self.peer_cursor_proofs.insert(proof.holder.clone(), proof);
        Ok(())
    }

    /// Spawns a new local authoritative instance of `app_id`.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::UnregisteredApp`] if `app_id` is not registered, or
    /// [`PoolError::PoolSaturated`] if the local per-app instance cap is reached.
    pub fn spawn_local_instance(
        &mut self,
        app_id: &str,
        world_id: Option<String>,
        shape: HostingShape,
        persistence: Option<InstancePersistenceClass>,
        now_ms: u64,
    ) -> Result<GameInstanceDescriptor, PoolError> {
        let reg = self
            .registrations
            .get(app_id)
            .cloned()
            .ok_or_else(|| PoolError::UnregisteredApp(app_id.to_owned()))?;
        let current_count = self
            .instances
            .values()
            .filter(|inst| inst.app_id == app_id && !inst.draining)
            .count();
        if current_count >= self.config.max_local_instances_per_app {
            return Err(PoolError::PoolSaturated {
                app_id: app_id.to_owned(),
            });
        }
        let seq = self.next_instance_seq;
        self.next_instance_seq = self.next_instance_seq.saturating_add(1);
        let instance_id = format!("{app_id}-inst-{seq:04}");
        let world_id = world_id.unwrap_or_else(|| format!("world-{instance_id}"));
        let persistence = persistence.unwrap_or(reg.default_persistence);
        let graph_head = *blake3::hash(format!("{world_id}:{instance_id}:0").as_bytes()).as_bytes();

        let descriptor = GameInstanceDescriptor {
            instance_id: instance_id.clone(),
            world_id,
            app_id: reg.app_id,
            title: reg.title,
            host_node: self.local_node_id.clone(),
            hosting_shape: shape,
            persistence,
            active_players: 0,
            max_players: reg.max_players.max(1),
            active_spectators: 0,
            last_sequence: 0,
            graph_head,
            last_activity_ms: now_ms,
            replica_host: None,
            replica_verified_through_sequence: None,
            draining: false,
        };
        self.instances.insert(instance_id, descriptor.clone());
        Ok(descriptor)
    }

    /// Restores a previously persisted [`GameInstanceDescriptor`] into the pool
    /// while preserving its exact `instance_id`, `world_id`, `replica_host`,
    /// `replica_verified_through_sequence`, `persistence`, and load metadata.
    ///
    /// Rejects duplicate `instance_id`s fail-closed and advances
    /// `next_instance_seq` strictly past any `-inst-NNNN` numeric suffix.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::DuplicateInstanceId`] if an instance with the same
    /// identifier already exists in the pool.
    pub fn restore_instance(
        &mut self,
        descriptor: GameInstanceDescriptor,
    ) -> Result<(), PoolError> {
        if self.instances.contains_key(&descriptor.instance_id) {
            return Err(PoolError::DuplicateInstanceId(descriptor.instance_id));
        }
        if !self.registrations.contains_key(&descriptor.app_id) {
            self.registrations.insert(
                descriptor.app_id.clone(),
                LanGameRegistration {
                    app_id: descriptor.app_id.clone(),
                    title: descriptor.title.clone(),
                    max_players: descriptor.max_players.max(1),
                    supports_spectators: true,
                    default_persistence: descriptor.persistence.clone(),
                    requires_cross_world_write: false,
                },
            );
        }
        if let Some(suffix_seq) = parse_instance_seq_suffix(&descriptor.instance_id) {
            self.set_next_instance_seq(suffix_seq.saturating_add(1));
        }
        self.instances
            .insert(descriptor.instance_id.clone(), descriptor);
        Ok(())
    }

    /// Attaches or refreshes a verified read replica on `instance_id` for
    /// spectator offload.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::InstanceNotFound`] if `instance_id` does not exist.
    pub fn attach_replica(
        &mut self,
        instance_id: &str,
        replica_host: impl Into<String>,
        freshness: ReplicaFreshness,
    ) -> Result<(), PoolError> {
        let inst = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| PoolError::InstanceNotFound(instance_id.to_owned()))?;
        inst.replica_host = Some(replica_host.into());
        inst.replica_verified_through_sequence = Some(freshness.verified_through_sequence);
        Ok(())
    }

    /// Updates player/spectator counts and journal progress on `instance_id`.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::InstanceNotFound`] if `instance_id` does not exist.
    pub fn update_instance_load(
        &mut self,
        instance_id: &str,
        active_players: u32,
        active_spectators: u32,
        last_sequence: u64,
        graph_head: [u8; 32],
        now_ms: u64,
    ) -> Result<(), PoolError> {
        let inst = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| PoolError::InstanceNotFound(instance_id.to_owned()))?;
        inst.active_players = active_players;
        inst.active_spectators = active_spectators;
        inst.last_sequence = last_sequence;
        inst.graph_head = graph_head;
        if active_players > 0 || active_spectators > 0 {
            inst.last_activity_ms = now_ms;
        }
        Ok(())
    }

    /// Updates hosting shape of an existing instance (used during zero-downtime
    /// shape graduation).
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::InstanceNotFound`] if `instance_id` does not exist.
    pub fn set_instance_shape(
        &mut self,
        instance_id: &str,
        shape: HostingShape,
    ) -> Result<&GameInstanceDescriptor, PoolError> {
        let inst = self
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| PoolError::InstanceNotFound(instance_id.to_owned()))?;
        inst.hosting_shape = shape;
        Ok(inst)
    }

    /// Returns a snapshot of all live instances.
    #[must_use]
    pub fn instances(&self) -> Vec<&GameInstanceDescriptor> {
        self.instances.values().collect()
    }

    /// Looks up one instance by ID.
    #[must_use]
    pub fn instance(&self, instance_id: &str) -> Option<&GameInstanceDescriptor> {
        self.instances.get(instance_id)
    }

    /// Looks up instances belonging to `app_id`.
    #[must_use]
    pub fn instances_for_app(&self, app_id: &str) -> Vec<&GameInstanceDescriptor> {
        self.instances
            .values()
            .filter(|inst| inst.app_id == app_id)
            .collect()
    }

    /// Returns the list of all configured spillover peer identities and their
    /// current eligibility at `journal_tip`.
    #[must_use]
    pub fn spill_peer_status(&self, journal_tip: u64) -> Vec<(String, bool)> {
        self.configured_spill_peers
            .iter()
            .map(|id| {
                let eligible =
                    self.spill_pool.member(id).is_some_and(|m| {
                        m.eligible(journal_tip, self.config.max_spill_catch_up_lag)
                    }) && self.peer_cursor_proofs.get(id).is_some_and(|proof| {
                        self.cursor_auth.authenticate_cursor(
                            &proof.holder,
                            proof.epoch,
                            proof.replayed_position,
                            &proof.proof,
                        ) && proof.replayed_position <= journal_tip
                            && journal_tip.saturating_sub(proof.replayed_position)
                                <= self.config.max_spill_catch_up_lag
                    });
                (id.clone(), eligible)
            })
            .collect()
    }

    fn capacity_pressure_urgent(&self, now_unix: u64) -> bool {
        if self.capacity_curves.is_empty() {
            return false;
        }
        let report = capacity_report(
            &self.capacity_curves,
            now_unix,
            &self.config.capacity_thresholds,
        );
        report
            .most_urgent()
            .and_then(crate::capacity_honesty::DimensionForecast::level)
            .is_some_and(|level| level >= CapacityLevel::Warn)
    }

    fn select_authenticated_spill_peer(
        &self,
        journal_tip: u64,
    ) -> Option<(String, SpillCursorProof)> {
        let member = self.spill_pool.select_successor(
            journal_tip,
            self.config.max_spill_catch_up_lag,
            Some(&self.local_node_id),
            FailoverCause::Recovery,
        )?;
        let proof = self.peer_cursor_proofs.get(&member.identity)?;
        let valid = self.cursor_auth.authenticate_cursor(
            &proof.holder,
            proof.epoch,
            proof.replayed_position,
            &proof.proof,
        );
        (valid
            && proof.replayed_position <= journal_tip
            && journal_tip.saturating_sub(proof.replayed_position)
                <= self.config.max_spill_catch_up_lag)
            .then(|| (member.identity.clone(), proof.clone()))
    }

    fn replica_is_fresh(
        &self,
        inst: &GameInstanceDescriptor,
    ) -> Option<(String, ReplicaFreshness)> {
        let host = inst.replica_host.as_ref()?;
        let freshness = inst.replica_freshness()?;
        // Fail closed on diverged/ahead replicas claiming a sequence beyond primary.
        if freshness.verified_through_sequence > inst.last_sequence {
            return None;
        }
        let lag = inst
            .last_sequence
            .saturating_sub(freshness.verified_through_sequence);
        (lag <= self.config.max_replica_lag_sequences).then(|| (host.clone(), freshness))
    }

    /// Evaluates current load, [`CapacityCurve`] forecasts, [`OverloadLevel`],
    /// replica freshness, [`SpillPool`] eligibility, and idle timers to return
    /// deterministic [`ScaleDecision`]s for `app_id`.
    #[must_use]
    pub fn evaluate_scaling(
        &self,
        app_id: &str,
        journal_tip: u64,
        now_unix: u64,
        now_ms: u64,
    ) -> Vec<ScaleDecision> {
        let mut decisions = Vec::new();
        let app_instances: Vec<&GameInstanceDescriptor> = self.instances_for_app(app_id);

        // 1. Offload spectators onto fresh read replicas when lag is within bound.
        for inst in &app_instances {
            if inst.active_spectators > 0
                && let Some((replica_host, freshness)) = self.replica_is_fresh(inst)
            {
                decisions.push(ScaleDecision::RouteSpectatorsToReplica {
                    instance_id: inst.instance_id.clone(),
                    replica_host,
                    verified_through_sequence: freshness.verified_through_sequence,
                });
            }
        }

        // 2. Check overload / capacity pressure vs local headroom.
        let overloaded = self.overload_level >= OverloadLevel::Warning;
        let capacity_urgent = self.capacity_pressure_urgent(now_unix);
        let all_hot = !app_instances.is_empty()
            && app_instances.iter().all(|inst| {
                inst.utilization_permille() >= self.config.scale_out_utilization_permille
            });

        if overloaded || capacity_urgent {
            if let Some((target_host, cursor_proof)) =
                self.select_authenticated_spill_peer(journal_tip)
            {
                decisions.push(ScaleDecision::SpillToPeer {
                    app_id: app_id.to_owned(),
                    target_host,
                    cursor_proof,
                });
            }
        } else if all_hot {
            if app_instances.len() < self.config.max_local_instances_per_app {
                decisions.push(ScaleDecision::SpawnLocal {
                    app_id: app_id.to_owned(),
                    reason: format!(
                        "all {} instance(s) at or above {} permille utilization",
                        app_instances.len(),
                        self.config.scale_out_utilization_permille
                    ),
                });
            } else if let Some((target_host, cursor_proof)) =
                self.select_authenticated_spill_peer(journal_tip)
            {
                decisions.push(ScaleDecision::SpillToPeer {
                    app_id: app_id.to_owned(),
                    target_host,
                    cursor_proof,
                });
            }
        }

        // 3. Propose draining idle non-permanent instances (NEVER PinnedPermanent!).
        for inst in &app_instances {
            if inst.persistence.is_pinned_permanent() {
                continue;
            }
            if inst.is_idle_for_drain(now_ms, self.config.idle_drain_after_ms) {
                let checkpoint_hook = match &inst.persistence {
                    InstancePersistenceClass::AutoSaved { .. } => Some(DrainCheckpointHook {
                        world_name: inst.world_id.clone(),
                        instance_id: inst.instance_id.clone(),
                        last_sequence: inst.last_sequence,
                        graph_head: inst.graph_head,
                    }),
                    InstancePersistenceClass::Ephemeral => None,
                    InstancePersistenceClass::PinnedPermanent { .. } => continue,
                };
                decisions.push(ScaleDecision::DrainIdle {
                    instance_id: inst.instance_id.clone(),
                    checkpoint_hook,
                });
            }
        }

        if decisions.is_empty() {
            decisions.push(ScaleDecision::Hold);
        }
        decisions
    }

    /// Routes one incoming participant (`Player` or `Spectator`) to the best
    /// local instance, freshly spawned instance, fresh read replica, or
    /// authenticated spillover peer.
    pub fn route_participant(
        &mut self,
        app_id: &str,
        role: ParticipantRole,
        journal_tip: u64,
        now_unix: u64,
        now_ms: u64,
    ) -> Result<RouteTarget, PoolError> {
        let reg = self
            .registrations
            .get(app_id)
            .cloned()
            .ok_or_else(|| PoolError::UnregisteredApp(app_id.to_owned()))?;

        match role {
            ParticipantRole::Spectator => {
                if !reg.supports_spectators {
                    return Err(PoolError::SpectatorsNotSupported(app_id.to_owned()));
                }
                // Prefer a fresh read replica first to keep primary write loops free.
                let fresh_replica = self
                    .instances
                    .values()
                    .filter(|inst| inst.app_id == app_id && !inst.draining)
                    .find_map(|inst| {
                        let (host, freshness) = self.replica_is_fresh(inst)?;
                        Some((inst.instance_id.clone(), host, freshness))
                    });
                if let Some((instance_id, replica_host, freshness)) = fresh_replica {
                    return Ok(RouteTarget::ReadReplica {
                        instance_id,
                        replica_host,
                        freshness,
                    });
                }
                // Otherwise place on an active local instance.
                let local_id = self
                    .instances
                    .values()
                    .filter(|inst| inst.app_id == app_id && !inst.draining)
                    .min_by_key(|inst| inst.active_spectators)
                    .map(|inst| inst.instance_id.clone());
                if let Some(id) = local_id
                    && let Some(inst) = self.instances.get_mut(&id)
                {
                    inst.active_spectators = inst.active_spectators.saturating_add(1);
                    inst.last_activity_ms = now_ms;
                    return Ok(RouteTarget::LocalInstance {
                        instance_id: inst.instance_id.clone(),
                        world_id: inst.world_id.clone(),
                    });
                }
            }
            ParticipantRole::Player => {
                let overloaded = self.overload_level >= OverloadLevel::Critical
                    || self.capacity_pressure_urgent(now_unix);
                if overloaded
                    && let Some((target_host, cursor_proof)) =
                        self.select_authenticated_spill_peer(journal_tip)
                {
                    return Ok(RouteTarget::SpilledPeer {
                        app_id: app_id.to_owned(),
                        target_host,
                        cursor_proof,
                    });
                }

                // Choose least-loaded local instance with open player slot.
                if self.overload_level < OverloadLevel::RefusingNewWork {
                    let chosen_id = self
                        .instances
                        .values()
                        .filter(|inst| {
                            inst.app_id == app_id
                                && !inst.draining
                                && inst.active_players < inst.max_players
                        })
                        .min_by_key(|inst| inst.active_players)
                        .map(|inst| inst.instance_id.clone());
                    if let Some(id) = chosen_id
                        && let Some(inst) = self.instances.get_mut(&id)
                    {
                        inst.active_players = inst.active_players.saturating_add(1);
                        inst.last_activity_ms = now_ms;
                        return Ok(RouteTarget::LocalInstance {
                            instance_id: inst.instance_id.clone(),
                            world_id: inst.world_id.clone(),
                        });
                    }

                    // No local slot free: spawn a new local instance only below Critical overload.
                    if self.overload_level < OverloadLevel::Critical
                        && let Ok(spawned) = self.spawn_local_instance(
                            app_id,
                            None,
                            HostingShape::CommunityHub,
                            None,
                            now_ms,
                        )
                    {
                        if let Some(inst) = self.instances.get_mut(&spawned.instance_id) {
                            inst.active_players = 1;
                            inst.last_activity_ms = now_ms;
                        }
                        return Ok(RouteTarget::SpawnedLocalInstance {
                            instance_id: spawned.instance_id,
                            world_id: spawned.world_id,
                        });
                    }
                }

                // Local cap reached or RefusingNewWork -> spill to authenticated peer.
                if let Some((target_host, cursor_proof)) =
                    self.select_authenticated_spill_peer(journal_tip)
                {
                    return Ok(RouteTarget::SpilledPeer {
                        app_id: app_id.to_owned(),
                        target_host,
                        cursor_proof,
                    });
                }
            }
        }
        Err(PoolError::PoolSaturated {
            app_id: app_id.to_owned(),
        })
    }

    /// Drains all idle non-permanent instances across the pool.
    ///
    /// **Invariant:** [`InstancePersistenceClass::PinnedPermanent`] instances
    /// are NEVER evicted. Every [`InstancePersistenceClass::AutoSaved`]
    /// instance emits a [`DrainCheckpointHook`] before removal.
    pub fn drain_idle(&mut self, now_ms: u64) -> Vec<(String, Option<DrainCheckpointHook>)> {
        let victims: Vec<(String, Option<DrainCheckpointHook>)> = self
            .instances
            .values()
            .filter(|inst| {
                !inst.persistence.is_pinned_permanent()
                    && inst.is_idle_for_drain(now_ms, self.config.idle_drain_after_ms)
            })
            .map(|inst| {
                let hook = match &inst.persistence {
                    InstancePersistenceClass::AutoSaved { .. } => Some(DrainCheckpointHook {
                        world_name: inst.world_id.clone(),
                        instance_id: inst.instance_id.clone(),
                        last_sequence: inst.last_sequence,
                        graph_head: inst.graph_head,
                    }),
                    InstancePersistenceClass::Ephemeral
                    | InstancePersistenceClass::PinnedPermanent { .. } => None,
                };
                (inst.instance_id.clone(), hook)
            })
            .collect();

        for (id, _) in &victims {
            self.instances.remove(id);
        }
        victims
    }

    /// Explicitly drains one named instance, refusing `PinnedPermanent`
    /// instances fail-closed.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError::InstanceNotFound`] if `instance_id` does not exist, or
    /// [`PoolError::PinnedPermanentProtected`] if the instance is pinned permanent.
    pub fn drain_instance(
        &mut self,
        instance_id: &str,
    ) -> Result<Option<DrainCheckpointHook>, PoolError> {
        let inst = self
            .instances
            .get(instance_id)
            .ok_or_else(|| PoolError::InstanceNotFound(instance_id.to_owned()))?;
        if inst.persistence.is_pinned_permanent() {
            return Err(PoolError::PinnedPermanentProtected(instance_id.to_owned()));
        }
        let hook = match &inst.persistence {
            InstancePersistenceClass::AutoSaved { .. } => Some(DrainCheckpointHook {
                world_name: inst.world_id.clone(),
                instance_id: inst.instance_id.clone(),
                last_sequence: inst.last_sequence,
                graph_head: inst.graph_head,
            }),
            InstancePersistenceClass::Ephemeral
            | InstancePersistenceClass::PinnedPermanent { .. } => None,
        };
        self.instances.remove(instance_id);
        Ok(hook)
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn test_registration(app_id: &str, max_players: u32) -> LanGameRegistration {
        LanGameRegistration {
            app_id: app_id.to_owned(),
            title: format!("Title {app_id}"),
            max_players,
            supports_spectators: true,
            default_persistence: InstancePersistenceClass::Ephemeral,
            requires_cross_world_write: false,
        }
    }

    proptest! {
        #[test]
        fn prop_parse_instance_seq_suffix_roundtrip(
            prefix in "[a-z][a-z0-9_-]{0,12}",
            seq in 0u64..1_000_000u64,
        ) {
            let instance_id = format!("{prefix}-inst-{seq:04}");
            prop_assert_eq!(parse_instance_seq_suffix(&instance_id), Some(seq));
        }

        #[test]
        fn prop_parse_instance_seq_suffix_rejects_non_numeric(
            prefix in "[a-z]{1,8}",
            bad_suffix in "[a-zA-Z]{1,6}",
        ) {
            let instance_id = format!("{prefix}-inst-{bad_suffix}");
            prop_assert_eq!(parse_instance_seq_suffix(&instance_id), None);
        }

        #[test]
        fn prop_set_next_instance_seq_is_monotonic_and_clamped_to_one(
            first in 0u64..10_000u64,
            second in 0u64..10_000u64,
        ) {
            let mut orch = InstancePoolOrchestrator::new("node-a", InstancePoolConfig::default());
            orch.register_game(test_registration("chess", 4));
            orch.set_next_instance_seq(first);
            orch.set_next_instance_seq(second);
            let expected = first.max(second).max(1);
            let spawned = orch
                .spawn_local_instance("chess", None, HostingShape::SoloLan, None, 1_000)
                .unwrap();
            prop_assert_eq!(parse_instance_seq_suffix(&spawned.instance_id), Some(expected));
        }

        #[test]
        fn prop_spawn_enforces_cap_and_monotonic_ids(
            cap in 1usize..=6usize,
            attempts in 1usize..=10usize,
            max_players in 0u32..=16u32,
        ) {
            let config = InstancePoolConfig {
                max_local_instances_per_app: cap,
                ..InstancePoolConfig::default()
            };
            let mut orch = InstancePoolOrchestrator::new("node-a", config);
            orch.register_game(test_registration("arcade", max_players));

            let mut last_seq = 0u64;
            let mut spawned_count = 0usize;
            for step in 0..attempts {
                let res = orch.spawn_local_instance(
                    "arcade",
                    None,
                    HostingShape::SoloLan,
                    None,
                    step as u64 * 100,
                );
                if spawned_count < cap {
                    let inst = res.unwrap();
                    let seq = parse_instance_seq_suffix(&inst.instance_id).unwrap();
                    prop_assert!(seq > last_seq);
                    prop_assert_eq!(inst.max_players, max_players.max(1));
                    last_seq = seq;
                    spawned_count += 1;
                } else {
                    prop_assert!(
                        matches!(res, Err(PoolError::PoolSaturated { .. })),
                        "expected PoolSaturated"
                    );
                }
            }
            prop_assert_eq!(orch.instances_for_app("arcade").len(), cap.min(attempts));
        }

        #[test]
        fn prop_restore_rejects_duplicate_and_advances_watermark(
            suffix_seq in 1u64..50_000u64,
            now_ms in 0u64..100_000u64,
        ) {
            let mut orch = InstancePoolOrchestrator::new("node-a", InstancePoolConfig::default());
            let descriptor = GameInstanceDescriptor {
                instance_id: format!("chess-inst-{suffix_seq:04}"),
                world_id: format!("world-chess-{suffix_seq}"),
                app_id: "chess".to_owned(),
                title: "Chess".to_owned(),
                host_node: "node-a".to_owned(),
                hosting_shape: HostingShape::SoloLan,
                persistence: InstancePersistenceClass::Ephemeral,
                active_players: 0,
                max_players: 4,
                active_spectators: 0,
                last_sequence: 10,
                graph_head: [0u8; 32],
                last_activity_ms: now_ms,
                replica_host: None,
                replica_verified_through_sequence: None,
                draining: false,
            };

            orch.restore_instance(descriptor.clone()).unwrap();
            prop_assert!(matches!(
                orch.restore_instance(descriptor),
                Err(PoolError::DuplicateInstanceId(_))
            ));

            let next = orch
                .spawn_local_instance("chess", None, HostingShape::SoloLan, None, now_ms)
                .unwrap();
            let next_seq = parse_instance_seq_suffix(&next.instance_id).unwrap();
            prop_assert!(next_seq > suffix_seq);
        }

        #[test]
        fn prop_drain_protects_pinned_and_emits_autosaved_hook(
            idle_after_ms in 1u64..10_000u64,
            extra_ms in 0u64..10_000u64,
            checkpoint_interval_secs in 1u64..3600u64,
        ) {
            let config = InstancePoolConfig {
                idle_drain_after_ms: idle_after_ms,
                max_local_instances_per_app: 4,
                ..InstancePoolConfig::default()
            };
            let mut orch = InstancePoolOrchestrator::new("node-a", config);
            orch.register_game(test_registration("world", 4));

            let pinned = orch
                .spawn_local_instance(
                    "world",
                    None,
                    HostingShape::SoloLan,
                    Some(InstancePersistenceClass::PinnedPermanent {
                        gc_pin_id: "pin-1".to_owned(),
                        lease_id: None,
                    }),
                    0,
                )
                .unwrap();
            let autosaved = orch
                .spawn_local_instance(
                    "world",
                    None,
                    HostingShape::SoloLan,
                    Some(InstancePersistenceClass::AutoSaved {
                        checkpoint_interval_secs,
                    }),
                    0,
                )
                .unwrap();

            let drained = orch.drain_idle(idle_after_ms.saturating_add(extra_ms));
            prop_assert_eq!(drained.len(), 1);
            prop_assert_eq!(&drained[0].0, &autosaved.instance_id);
            prop_assert!(drained[0].1.is_some());
            prop_assert!(orch.instance(&pinned.instance_id).is_some());
            prop_assert!(matches!(
                orch.drain_instance(&pinned.instance_id),
                Err(PoolError::PinnedPermanentProtected(_))
            ));
        }

        #[test]
        fn prop_spill_cursor_proof_json_roundtrip(
            holder in "[a-z0-9-]{1,16}",
            epoch in any::<u64>(),
            replayed_position in any::<u64>(),
            proof in proptest::collection::vec(any::<u8>(), 0..64),
        ) {
            let item = SpillCursorProof {
                holder,
                epoch,
                replayed_position,
                proof,
            };
            let encoded = serde_json::to_string(&item).unwrap();
            let decoded: SpillCursorProof = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, item);
        }
    }

    #[test]
    fn spill_cursor_proof_rejects_unknown_fields() {
        let proof = SpillCursorProof {
            holder: "instance-a".to_owned(),
            epoch: 3,
            replayed_position: 42,
            proof: vec![0xAB, 0xCD],
        };
        let mut value = serde_json::to_value(&proof).expect("serialize SpillCursorProof");
        let roundtrip: SpillCursorProof =
            serde_json::from_value(value.clone()).expect("roundtrip SpillCursorProof");
        assert_eq!(roundtrip, proof);

        value
            .as_object_mut()
            .expect("json object")
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<SpillCursorProof>(value)
            .expect_err("unknown field must be rejected");
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
