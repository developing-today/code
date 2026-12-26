//! Multi-instance online scaling pool, hosting-shape contracts (`#6285`,
//! `IDEA-0520`), and LAN game host controller.
//!
//! Connects existing single-world building blocks (`CapacityCurve`,
//! `OverloadLevel`, `SpillPool`, `SignedCursorAuthenticator`,
//! `ReplicaFreshness`, and `Shape2Ticket` / `LanGameDirectory`) into a
//! unified pool orchestrator that:
//!
//! 1. Hosts any game/utility on LAN in one call (`lan_host::LanGameHostController`)
//!    with signed Shape 2 tickets and validated encrypted custom relays.
//! 2. Graduates worlds across [`HostingShape`]s (`SoloLan -> FriendTicket ->
//!    CommunityHub -> HostedBackstop`) while enforcing that `world_id`,
//!    journal schema, and capabilities remain invariant.
//! 3. Scales `1..N` live instances per `app_id` across local + peer/hosted
//!    nodes, routes players and spectators (offloading spectators to fresh
//!    read replicas), spills overflow to authenticated `SpillPool` peers,
//!    protects `PinnedPermanent` instances from eviction, and emits
//!    [`DrainCheckpointHook`] before draining `AutoSaved` instances (M2 hook).

use std::collections::BTreeSet;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::capacity_honesty::HonestyThresholds;
use crate::world::ReplicaFreshness;

pub mod lan_host;
pub mod scaling;

pub use lan_host::{HostedLanGame, LanGameHostController, LanHostError, LanHostRequest};
pub use scaling::{
    InstancePoolOrchestrator, ParticipantRole, PoolError, RouteTarget, ScaleDecision,
    SpillCursorProof,
};

/// The four hosting shapes from `book/design/hosting-shapes.md` (`IDEA-0520`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum HostingShape {
    /// Solo host running locally or on a private LAN.
    #[default]
    SoloLan,
    /// Friend-to-friend hosting joined via a signed Shape 2 ticket + encrypted relay.
    FriendTicket,
    /// Community hub operating a shared pool of game/utility instances.
    CommunityHub,
    /// Central hosted backstop providing online scaling, backup, and custody.
    HostedBackstop,
}

impl HostingShape {
    /// Stable lowercase wire/CLI spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SoloLan => "solo_lan",
            Self::FriendTicket => "friend_ticket",
            Self::CommunityHub => "community_hub",
            Self::HostedBackstop => "hosted_backstop",
        }
    }

    /// Returns the concrete operational obligations of this hosting shape.
    #[must_use]
    pub const fn obligations(self) -> ShapeObligations {
        match self {
            Self::SoloLan => ShapeObligations {
                shape: self,
                requires_endpoint_ticket: false,
                allows_custom_encrypted_relay: true,
                supports_multi_instance_pool: false,
                requires_central_hosted_custody: false,
                preserves_world_id_on_graduation: true,
            },
            Self::FriendTicket => ShapeObligations {
                shape: self,
                requires_endpoint_ticket: true,
                allows_custom_encrypted_relay: true,
                supports_multi_instance_pool: false,
                requires_central_hosted_custody: false,
                preserves_world_id_on_graduation: true,
            },
            Self::CommunityHub => ShapeObligations {
                shape: self,
                requires_endpoint_ticket: true,
                allows_custom_encrypted_relay: true,
                supports_multi_instance_pool: true,
                requires_central_hosted_custody: false,
                preserves_world_id_on_graduation: true,
            },
            Self::HostedBackstop => ShapeObligations {
                shape: self,
                requires_endpoint_ticket: true,
                allows_custom_encrypted_relay: true,
                supports_multi_instance_pool: true,
                requires_central_hosted_custody: true,
                preserves_world_id_on_graduation: true,
            },
        }
    }
}

impl FromStr for HostingShape {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "solo_lan" | "solo-lan" | "lan" => Ok(Self::SoloLan),
            "friend_ticket" | "friend-ticket" | "ticket" => Ok(Self::FriendTicket),
            "community_hub" | "community-hub" | "community" => Ok(Self::CommunityHub),
            "hosted_backstop" | "hosted-backstop" | "hosted" => Ok(Self::HostedBackstop),
            other => Err(format!(
                "unknown hosting shape `{other}`; expected solo-lan|friend-ticket|community-hub|hosted-backstop"
            )),
        }
    }
}

/// Declarative per-shape obligations verified across shape graduations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeObligations {
    /// Hosting shape described by this contract.
    pub shape: HostingShape,
    /// Whether external joiners require a signed Shape 2 endpoint ticket.
    pub requires_endpoint_ticket: bool,
    /// Whether self-hosted/community encrypted relay URLs may be attached.
    pub allows_custom_encrypted_relay: bool,
    /// Whether multi-instance scaling and peer spillover are enabled.
    pub supports_multi_instance_pool: bool,
    /// Whether central hosted graph custody tracking is obligatory.
    pub requires_central_hosted_custody: bool,
    /// Invariant: `world_id`, journal schema, and capability set stay unchanged.
    pub preserves_world_id_on_graduation: bool,
}

/// Snapshot of world invariants captured before and after a hosting-shape
/// graduation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraduationSnapshot {
    /// Immutable world identifier.
    pub world_id: String,
    /// Immutable journal schema identifier (e.g. `id.journal/v1`).
    pub journal_schema: String,
    /// Immutable capability set granted to the world.
    pub capabilities: BTreeSet<String>,
    /// Hosting shape at this point in the world's lifecycle.
    pub shape: HostingShape,
}

/// Errors returned when a hosting-shape graduation violates world invariants.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GraduationError {
    /// A required invariant field was empty.
    #[error("graduation invariant field `{field}` must not be empty")]
    EmptyField {
        /// Missing field name.
        field: &'static str,
    },
    /// `world_id` mutated during graduation.
    #[error("graduation violated world_id invariance: `{before}` -> `{after}`")]
    WorldIdChanged {
        /// Prior world ID.
        before: String,
        /// Post-graduation world ID.
        after: String,
    },
    /// `journal_schema` mutated during graduation.
    #[error("graduation violated journal_schema invariance: `{before}` -> `{after}`")]
    JournalSchemaChanged {
        /// Prior schema.
        before: String,
        /// Post-graduation schema.
        after: String,
    },
    /// Capability set drifted during graduation.
    #[error("graduation violated capability-set invariance")]
    CapabilitiesChanged,
}

/// Verifies that graduating a world between [`HostingShape`]s preserves
/// `world_id`, `journal_schema`, and the capability set identically.
///
/// # Errors
///
/// Returns [`GraduationError`] if `world_id` or `journal_schema` is empty, or
/// if `world_id`, `journal_schema`, or `capabilities` changed between `before`
/// and `after`.
pub fn verify_graduation_invariants(
    before: &GraduationSnapshot,
    after: &GraduationSnapshot,
) -> Result<(), GraduationError> {
    if before.world_id.trim().is_empty() || after.world_id.trim().is_empty() {
        return Err(GraduationError::EmptyField { field: "world_id" });
    }
    if before.journal_schema.trim().is_empty() || after.journal_schema.trim().is_empty() {
        return Err(GraduationError::EmptyField {
            field: "journal_schema",
        });
    }
    if before.world_id != after.world_id {
        return Err(GraduationError::WorldIdChanged {
            before: before.world_id.clone(),
            after: after.world_id.clone(),
        });
    }
    if before.journal_schema != after.journal_schema {
        return Err(GraduationError::JournalSchemaChanged {
            before: before.journal_schema.clone(),
            after: after.journal_schema.clone(),
        });
    }
    if before.capabilities != after.capabilities {
        return Err(GraduationError::CapabilitiesChanged);
    }
    Ok(())
}

/// Persistence lifecycle contract for a game/utility instance (M1 -> M2 seam).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstancePersistenceClass {
    /// Evictable once idle and drained.
    #[default]
    Ephemeral,
    /// Periodically checkpointed & auto-saved to local + hosted graph.
    AutoSaved {
        /// Target auto-save checkpoint interval in seconds.
        checkpoint_interval_secs: u64,
    },
    /// Protected from pool scale-in / eviction; anchored by M2 GC pin + lease.
    PinnedPermanent {
        /// Stable GC pin identifier.
        gc_pin_id: String,
        /// Optional Jini lease identifier for live writer coordination.
        lease_id: Option<String>,
    },
}

impl InstancePersistenceClass {
    /// Returns `true` when this instance MUST NEVER be evicted by idle drain.
    #[must_use]
    pub const fn is_pinned_permanent(&self) -> bool {
        matches!(self, Self::PinnedPermanent { .. })
    }

    /// Stable lowercase class label.
    #[must_use]
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Ephemeral => "ephemeral",
            Self::AutoSaved { .. } => "auto_saved",
            Self::PinnedPermanent { .. } => "pinned_permanent",
        }
    }
}

/// Typed checkpoint hook emitted before draining any [`InstancePersistenceClass::AutoSaved`]
/// instance so M2's auto-save engine commits final state cleanly before teardown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrainCheckpointHook {
    /// World name / identifier being checkpointed.
    pub world_name: String,
    /// Instance identifier being drained.
    pub instance_id: String,
    /// Last committed world sequence number.
    pub last_sequence: u64,
    /// BLAKE3 digest of the instance's latest graph head.
    pub graph_head: [u8; 32],
}

/// Pure metadata descriptor registering any packaged game or utility app with
/// [`LanGameHostController`] and [`InstancePoolOrchestrator`] (M1 -> M3/M4 seam).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanGameRegistration {
    /// Packaged app slug (e.g. `chess`, `roguelike`, `kanban`).
    pub app_id: String,
    /// Human-readable title.
    pub title: String,
    /// Maximum concurrent active players per instance.
    pub max_players: u32,
    /// Whether read-only spectators can join or offload to read replicas.
    pub supports_spectators: bool,
    /// Default persistence class for newly spawned instances.
    pub default_persistence: InstancePersistenceClass,
    /// Whether this app requires cross-world writes under `#20629`.
    pub requires_cross_world_write: bool,
}

/// Runtime descriptor for one live instance tracked by the pool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameInstanceDescriptor {
    /// Unique instance identifier within the pool.
    pub instance_id: String,
    /// World identifier bound to this instance.
    pub world_id: String,
    /// Packaged game or utility identifier.
    pub app_id: String,
    /// Display title.
    pub title: String,
    /// Host node identity currently running this instance.
    pub host_node: String,
    /// Active hosting shape.
    pub hosting_shape: HostingShape,
    /// Persistence lifecycle policy.
    pub persistence: InstancePersistenceClass,
    /// Active players currently attached.
    pub active_players: u32,
    /// Player capacity cap for this instance.
    pub max_players: u32,
    /// Active spectators currently attached.
    pub active_spectators: u32,
    /// Latest committed world sequence number.
    pub last_sequence: u64,
    /// Latest graph head digest.
    pub graph_head: [u8; 32],
    /// Timestamp of last player/spectator activity in milliseconds.
    pub last_activity_ms: u64,
    /// Optional read-replica host attached for spectator offload.
    pub replica_host: Option<String>,
    /// Verified replica sequence watermark (`ReplicaFreshness::verified_through_sequence`).
    pub replica_verified_through_sequence: Option<u64>,
    /// Whether this instance is currently draining.
    pub draining: bool,
}

impl GameInstanceDescriptor {
    /// Returns the attached [`ReplicaFreshness`] watermark, if any.
    #[must_use]
    pub const fn replica_freshness(&self) -> Option<ReplicaFreshness> {
        match self.replica_verified_through_sequence {
            Some(verified_through_sequence) => Some(ReplicaFreshness {
                verified_through_sequence,
            }),
            None => None,
        }
    }

    /// Current player utilization in permille (`0..=1000+`).
    #[must_use]
    pub fn utilization_permille(&self) -> u32 {
        if self.max_players == 0 {
            return 1000;
        }
        u32::try_from(u64::from(self.active_players) * 1000 / u64::from(self.max_players))
            .unwrap_or(u32::MAX)
    }

    /// Returns `true` when the instance has zero players and zero spectators
    /// and has been idle for at least `idle_drain_after_ms`.
    #[must_use]
    pub const fn is_idle_for_drain(&self, now_ms: u64, idle_drain_after_ms: u64) -> bool {
        self.active_players == 0
            && self.active_spectators == 0
            && now_ms.saturating_sub(self.last_activity_ms) >= idle_drain_after_ms
    }
}

/// Configuration knobs for [`InstancePoolOrchestrator`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstancePoolConfig {
    /// Maximum number of concurrent local instances per `app_id`.
    pub max_local_instances_per_app: usize,
    /// Utilization threshold in permille (`800` = 80%) triggering scale-out.
    pub scale_out_utilization_permille: u32,
    /// Idle duration in milliseconds before ephemeral/autosaved instances drain.
    pub idle_drain_after_ms: u64,
    /// Maximum tolerated sequence lag for spectator read-replica offload.
    pub max_replica_lag_sequences: u64,
    /// Maximum catch-up lag accepted for `SpillPool` spillover peers.
    pub max_spill_catch_up_lag: u64,
    /// Capacity honesty thresholds used when evaluating `CapacityCurve`s.
    #[serde(skip, default)]
    pub capacity_thresholds: HonestyThresholds,
}

impl Default for InstancePoolConfig {
    fn default() -> Self {
        Self {
            max_local_instances_per_app: 16,
            scale_out_utilization_permille: 800,
            idle_drain_after_ms: 300_000,
            max_replica_lag_sequences: 16,
            max_spill_catch_up_lag: 16,
            capacity_thresholds: HonestyThresholds::default(),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_shape() -> impl Strategy<Value = HostingShape> {
        prop_oneof![
            Just(HostingShape::SoloLan),
            Just(HostingShape::FriendTicket),
            Just(HostingShape::CommunityHub),
            Just(HostingShape::HostedBackstop),
        ]
    }

    fn arb_persistence() -> impl Strategy<Value = InstancePersistenceClass> {
        prop_oneof![
            Just(InstancePersistenceClass::Ephemeral),
            any::<u64>().prop_map(|checkpoint_interval_secs| {
                InstancePersistenceClass::AutoSaved {
                    checkpoint_interval_secs,
                }
            }),
            ("[a-z0-9_-]{1,16}", prop::option::of("[a-z0-9_-]{1,16}")).prop_map(
                |(gc_pin_id, lease_id)| InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id,
                    lease_id,
                }
            ),
        ]
    }

    fn sample_descriptor(
        active_players: u32,
        max_players: u32,
        active_spectators: u32,
        last_activity_ms: u64,
    ) -> GameInstanceDescriptor {
        GameInstanceDescriptor {
            instance_id: "inst-1".to_owned(),
            world_id: "world-1".to_owned(),
            app_id: "chess".to_owned(),
            title: "Chess".to_owned(),
            host_node: "node-a".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players,
            max_players,
            active_spectators,
            last_sequence: 1,
            graph_head: [0_u8; 32],
            last_activity_ms,
            replica_host: None,
            replica_verified_through_sequence: None,
            draining: false,
        }
    }

    proptest! {
        #[test]
        fn hosting_shape_str_json_and_obligations_round_trip(shape in arb_shape()) {
            let parsed: HostingShape = shape.as_str().parse().unwrap();
            prop_assert_eq!(parsed, shape);

            let padded = format!("  {}  ", shape.as_str().to_ascii_uppercase());
            prop_assert_eq!(padded.parse::<HostingShape>().unwrap(), shape);

            let json = serde_json::to_string(&shape).unwrap();
            let decoded: HostingShape = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, shape);

            let obl = shape.obligations();
            prop_assert_eq!(obl.shape, shape);
            prop_assert!(obl.allows_custom_encrypted_relay);
            prop_assert!(obl.preserves_world_id_on_graduation);
            let obl_json = serde_json::to_string(&obl).unwrap();
            let obl_decoded: ShapeObligations = serde_json::from_str(&obl_json).unwrap();
            prop_assert_eq!(obl_decoded, obl);
        }

        #[test]
        fn verify_graduation_invariants_accepts_identical_and_rejects_drift(
            world_id in "[a-z0-9_-]{1,16}",
            other_world in "[a-z0-9_-]{1,16}",
            schema in "[a-z0-9./_-]{1,16}",
            caps in prop::collection::btree_set("[a-z.]{1,12}", 0..=6),
            before_shape in arb_shape(),
            after_shape in arb_shape(),
        ) {
            let before = GraduationSnapshot {
                world_id: world_id.clone(),
                journal_schema: schema.clone(),
                capabilities: caps.clone(),
                shape: before_shape,
            };
            let after_same = GraduationSnapshot {
                world_id: world_id.clone(),
                journal_schema: schema.clone(),
                capabilities: caps.clone(),
                shape: after_shape,
            };
            prop_assert_eq!(verify_graduation_invariants(&before, &after_same), Ok(()));

            if other_world != world_id {
                let after_diff = GraduationSnapshot {
                    world_id: other_world.clone(),
                    journal_schema: schema,
                    capabilities: caps,
                    shape: after_shape,
                };
                prop_assert_eq!(
                    verify_graduation_invariants(&before, &after_diff),
                    Err(GraduationError::WorldIdChanged {
                        before: world_id,
                        after: other_world,
                    })
                );
            }
        }

        #[test]
        fn persistence_class_json_and_predicates(class in arb_persistence()) {
            let json = serde_json::to_string(&class).unwrap();
            let decoded: InstancePersistenceClass = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, &class);
            prop_assert_eq!(
                class.is_pinned_permanent(),
                class.kind_str() == "pinned_permanent"
            );
        }

        #[test]
        fn utilization_permille_handles_zero_cap_and_is_monotonic(
            p1 in any::<u32>(),
            p2 in any::<u32>(),
            max_players in any::<u32>(),
        ) {
            let d1 = sample_descriptor(p1, max_players, 0, 0);
            let d2 = sample_descriptor(p2, max_players, 0, 0);
            if max_players == 0 {
                prop_assert_eq!(d1.utilization_permille(), 1000);
            } else if p1 <= p2 {
                prop_assert!(d1.utilization_permille() <= d2.utilization_permille());
            }
        }

        #[test]
        fn is_idle_for_drain_requires_zero_occupants_and_elapsed_window(
            active_players in 0_u32..=4,
            active_spectators in 0_u32..=4,
            last_activity_ms in any::<u64>(),
            now_ms in any::<u64>(),
            idle_after_ms in any::<u64>(),
        ) {
            let desc = sample_descriptor(active_players, 10, active_spectators, last_activity_ms);
            let expected = active_players == 0
                && active_spectators == 0
                && now_ms.saturating_sub(last_activity_ms) >= idle_after_ms;
            prop_assert_eq!(desc.is_idle_for_drain(now_ms, idle_after_ms), expected);
        }

        #[test]
        fn drain_checkpoint_hook_and_pool_config_json_round_trip(
            world_name in "[a-z0-9_-]{1,16}",
            instance_id in "[a-z0-9_-]{1,16}",
            last_sequence in any::<u64>(),
            graph_head in any::<[u8; 32]>(),
            max_local in 1_usize..=128,
            scale_out in 1_u32..=1000,
            idle_ms in any::<u64>(),
        ) {
            let hook = DrainCheckpointHook {
                world_name,
                instance_id,
                last_sequence,
                graph_head,
            };
            let hook_json = serde_json::to_string(&hook).unwrap();
            let hook_dec: DrainCheckpointHook = serde_json::from_str(&hook_json).unwrap();
            prop_assert_eq!(hook_dec, hook);

            let cfg = InstancePoolConfig {
                max_local_instances_per_app: max_local,
                scale_out_utilization_permille: scale_out,
                idle_drain_after_ms: idle_ms,
                ..InstancePoolConfig::default()
            };
            let cfg_json = serde_json::to_string(&cfg).unwrap();
            let cfg_dec: InstancePoolConfig = serde_json::from_str(&cfg_json).unwrap();
            prop_assert_eq!(cfg_dec, cfg);
        }
    }

    #[test]
    fn instance_pool_types_reject_unknown_fields() {
        let mut cfg_val = serde_json::to_value(InstancePoolConfig::default()).unwrap();
        cfg_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<InstancePoolConfig>(cfg_val).is_err());

        let obligations = ShapeObligations {
            shape: HostingShape::FriendTicket,
            requires_endpoint_ticket: true,
            allows_custom_encrypted_relay: false,
            supports_multi_instance_pool: false,
            requires_central_hosted_custody: false,
            preserves_world_id_on_graduation: true,
        };
        let mut ob_val = serde_json::to_value(obligations).unwrap();
        ob_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ShapeObligations>(ob_val).is_err());
    }
}
