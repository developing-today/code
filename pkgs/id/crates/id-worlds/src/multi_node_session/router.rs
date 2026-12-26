//! Per-world multi-node session router with strict authority isolation
//! (`#20629`).
//!
//! Each world registered in [`MultiNodeSessionRouter`] owns its own join
//! capabilities, F12.11 resume tokens, carrier policy, and cross-world write
//! flag. No central coordinator exists: a capability or resume token minted
//! for World A can never authorize World B, and dropping or resuming World A
//! never disturbs sibling worlds B or C.

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::journal_batch::validate_ed25519_public_key;
use serde::{Deserialize, Serialize};

use crate::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};

use super::trust::{CrossHostTrustError, CrossHostTrustStore, CrossWorldFrame};

/// Errors produced by [`MultiNodeSessionRouter`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MultiNodeSessionError {
    /// Attempted to register a world ID that is already registered.
    #[error("world authority `{0}` is already registered")]
    WorldAlreadyRegistered(String),
    /// Referenced world ID is not registered.
    #[error("world authority `{0}` not found")]
    WorldNotFound(String),
    /// Attempted to reuse a join capability or resume token from another world.
    #[error(
        "cross-world credential reuse refused: minted for `{minted_for}`, presented for `{presented_for}`"
    )]
    CrossWorldCapabilityReuse {
        /// World the credential was presented to.
        presented_for: String,
        /// World the credential was actually minted for.
        minted_for: String,
    },
    /// Join capability digest is not recognized by the target world.
    #[error("join capability is not admitted by world `{world_id}`")]
    InvalidJoinCapability {
        /// Target world identifier.
        world_id: String,
    },
    /// F12.11 resume token does not match the participant's link on this world.
    #[error("invalid F12.11 resume token for world `{world_id}`")]
    InvalidResumeToken {
        /// Target world identifier.
        world_id: String,
    },
    /// Participant link for the specified world does not exist.
    #[error("participant `{participant_id}` has no link to world `{world_id}`")]
    LinkNotFound {
        /// Participant identifier.
        participant_id: String,
        /// World identifier.
        world_id: String,
    },
    /// Source attestation host key does not match the registered authoritative
    /// host for `world_id`.
    #[error("source host key does not match registered authority for world `{world_id}`")]
    HostAuthorityMismatch {
        /// Registered world identifier whose authority was impersonated.
        world_id: String,
    },
    /// Cross-host trust or attestation check failed.
    #[error(transparent)]
    Trust(#[from] CrossHostTrustError),
    /// Transport carrier policy check failed.
    #[error(transparent)]
    Transport(#[from] TransportError),
}

/// Independent per-world authority record (strictly NO central coordinator).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldAuthorityRecord {
    /// World identifier.
    pub world_id: String,
    /// Host verifying key authoritative for this world.
    pub host_key: [u8; 32],
    /// Whether this world admits verified cross-world effect frames.
    pub cross_world_write_allowed: bool,
    /// Carrier security policy enforced by this world.
    pub route_policy: AsymmetricRoutePolicy,
    /// Join capability digests minted exclusively by this world.
    pub admitted_join_caps: BTreeSet<[u8; 32]>,
}

/// Independent per-world link held by one participant across multiple hosts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticipantWorldLink {
    /// Participant identifier.
    pub participant_id: String,
    /// Target world identifier.
    pub world_id: String,
    /// Authoritative host verifying key for `world_id`.
    pub host_key: [u8; 32],
    /// Join capability digest validated by `world_id`.
    pub join_cap_digest: [u8; 32],
    /// Per-world F12.11 resume token scoped exclusively to `(participant_id, world_id)`.
    pub resume_token: String,
    /// Active transport carrier for this world link.
    pub carrier: CarrierKind,
    /// Route policy enforced on this world link.
    pub route_policy: AsymmetricRoutePolicy,
    /// Whether this world link is currently connected.
    pub connected: bool,
    /// Number of F12.11 resumes completed on this world link.
    pub resume_count: u64,
}

/// Record of a cryptographically verified cross-world effect frame delivered
/// to its target world.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveredCrossWorldEffect {
    /// Source world identifier from the verified [`super::HostAttestation`].
    pub source_world_id: String,
    /// Target world identifier that admitted the effect.
    pub target_world_id: String,
    /// Source host verifying key.
    pub source_host_key: [u8; 32],
    /// Participant initiating the cross-world effect.
    pub source_participant_id: String,
    /// Verified strictly monotonic frame nonce.
    pub nonce: u64,
    /// Opaque effect payload bytes.
    pub payload: Vec<u8>,
    /// Timestamp when delivered in milliseconds.
    pub delivered_at_ms: u64,
}

/// Multi-node session router wiring independent per-world links and verified
/// cross-world effect frames across hosts (`#20629`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultiNodeSessionRouter {
    trust_store: CrossHostTrustStore,
    worlds: BTreeMap<String, WorldAuthorityRecord>,
    links: BTreeMap<(String, String), ParticipantWorldLink>,
    cap_owner_world: BTreeMap<[u8; 32], String>,
    resume_token_owner: BTreeMap<String, (String, String)>,
    delivered_effects: Vec<DeliveredCrossWorldEffect>,
}

impl MultiNodeSessionRouter {
    /// Creates a new router backed by `trust_store`.
    #[must_use]
    pub const fn new(trust_store: CrossHostTrustStore) -> Self {
        Self {
            trust_store,
            worlds: BTreeMap::new(),
            links: BTreeMap::new(),
            cap_owner_world: BTreeMap::new(),
            resume_token_owner: BTreeMap::new(),
            delivered_effects: Vec::new(),
        }
    }

    /// Read-only access to the underlying [`CrossHostTrustStore`].
    #[must_use]
    pub const fn trust_store(&self) -> &CrossHostTrustStore {
        &self.trust_store
    }

    /// Mutable access to the underlying [`CrossHostTrustStore`].
    pub const fn trust_store_mut(&mut self) -> &mut CrossHostTrustStore {
        &mut self.trust_store
    }

    /// Registers an independent world authority.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError`] if `world_id` is empty/whitespace,
    /// `host_key` is not a valid canonical Ed25519 public key, `route_policy`
    /// is invalid, or `world_id` is already registered.
    pub fn register_world_authority(
        &mut self,
        world_id: impl Into<String>,
        host_key: [u8; 32],
        cross_world_write_allowed: bool,
        route_policy: AsymmetricRoutePolicy,
    ) -> Result<(), MultiNodeSessionError> {
        let world_id = world_id.into();
        if world_id.trim().is_empty() {
            return Err(MultiNodeSessionError::Trust(
                CrossHostTrustError::EmptyField { field: "world_id" },
            ));
        }
        let _ = validate_ed25519_public_key(&host_key, "host_key")
            .map_err(|err| CrossHostTrustError::InvalidPublicKey(err.to_string()))?;
        route_policy.validate()?;
        if self.worlds.contains_key(&world_id) {
            return Err(MultiNodeSessionError::WorldAlreadyRegistered(world_id));
        }
        self.worlds.insert(
            world_id.clone(),
            WorldAuthorityRecord {
                world_id,
                host_key,
                cross_world_write_allowed,
                route_policy,
                admitted_join_caps: BTreeSet::new(),
            },
        );
        Ok(())
    }

    /// Mints a join capability digest scoped exclusively to `world_id`.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError::CrossWorldCapabilityReuse`] if
    /// `cap_digest` is already owned by a different world, or
    /// [`MultiNodeSessionError::WorldNotFound`] if `world_id` is unregistered.
    pub fn mint_world_join_cap(
        &mut self,
        world_id: &str,
        cap_digest: [u8; 32],
    ) -> Result<(), MultiNodeSessionError> {
        if let Some(owner) = self.cap_owner_world.get(&cap_digest)
            && owner != world_id
        {
            return Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_id.to_owned(),
                minted_for: owner.clone(),
            });
        }
        let world = self
            .worlds
            .get_mut(world_id)
            .ok_or_else(|| MultiNodeSessionError::WorldNotFound(world_id.to_owned()))?;
        world.admitted_join_caps.insert(cap_digest);
        self.cap_owner_world.insert(cap_digest, world_id.to_owned());
        Ok(())
    }

    /// Attaches `participant_id` to `world_id` using a join capability minted
    /// specifically by `world_id` and assigns its independent F12.11 resume
    /// token.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError`] if the capability or resume token
    /// belongs to another world/participant, `world_id` is unregistered, the
    /// capability is not admitted by `world_id`, or `carrier` violates the
    /// world's [`AsymmetricRoutePolicy`].
    pub fn attach_participant(
        &mut self,
        participant_id: impl Into<String>,
        world_id: &str,
        join_cap_digest: [u8; 32],
        carrier: CarrierKind,
        resume_token: impl Into<String>,
    ) -> Result<ParticipantWorldLink, MultiNodeSessionError> {
        let participant_id = participant_id.into();
        let resume_token = resume_token.into();

        if let Some(owner) = self.cap_owner_world.get(&join_cap_digest)
            && owner != world_id
        {
            return Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_id.to_owned(),
                minted_for: owner.clone(),
            });
        }
        if let Some((owner_participant, owner_world)) = self.resume_token_owner.get(&resume_token)
            && (owner_world != world_id || owner_participant != &participant_id)
        {
            return Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_id.to_owned(),
                minted_for: owner_world.clone(),
            });
        }

        let world = self
            .worlds
            .get(world_id)
            .ok_or_else(|| MultiNodeSessionError::WorldNotFound(world_id.to_owned()))?;
        if !world.admitted_join_caps.contains(&join_cap_digest) {
            return Err(MultiNodeSessionError::InvalidJoinCapability {
                world_id: world_id.to_owned(),
            });
        }
        world.route_policy.authorize_write(carrier)?;

        let link = ParticipantWorldLink {
            participant_id: participant_id.clone(),
            world_id: world_id.to_owned(),
            host_key: world.host_key,
            join_cap_digest,
            resume_token: resume_token.clone(),
            carrier,
            route_policy: world.route_policy.clone(),
            connected: true,
            resume_count: 0,
        };
        self.resume_token_owner
            .insert(resume_token, (participant_id.clone(), world_id.to_owned()));
        self.links
            .insert((participant_id, world_id.to_owned()), link.clone());
        Ok(link)
    }

    /// Updates the carrier on one participant's world link, strictly enforcing
    /// [`AsymmetricRoutePolicy`] non-downgrade.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError::LinkNotFound`] if the link does not
    /// exist, or [`MultiNodeSessionError::Transport`] if `new_carrier`
    /// violates the link's [`AsymmetricRoutePolicy`].
    pub fn update_link_carrier(
        &mut self,
        participant_id: &str,
        world_id: &str,
        new_carrier: CarrierKind,
    ) -> Result<(), MultiNodeSessionError> {
        let link = self
            .links
            .get_mut(&(participant_id.to_owned(), world_id.to_owned()))
            .ok_or_else(|| MultiNodeSessionError::LinkNotFound {
                participant_id: participant_id.to_owned(),
                world_id: world_id.to_owned(),
            })?;
        link.route_policy.authorize_write(new_carrier)?;
        link.carrier = new_carrier;
        Ok(())
    }

    /// Disconnects a participant from ONE world without affecting any sibling
    /// world links.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError::LinkNotFound`] if `(participant_id,
    /// world_id)` has no registered link.
    pub fn disconnect_world_link(
        &mut self,
        participant_id: &str,
        world_id: &str,
    ) -> Result<(), MultiNodeSessionError> {
        let link = self
            .links
            .get_mut(&(participant_id.to_owned(), world_id.to_owned()))
            .ok_or_else(|| MultiNodeSessionError::LinkNotFound {
                participant_id: participant_id.to_owned(),
                world_id: world_id.to_owned(),
            })?;
        link.connected = false;
        Ok(())
    }

    /// Resumes a dropped world link via its own F12.11 resume token.
    ///
    /// Strictly refuses presenting a resume token belonging to another world
    /// or another participant, and never disturbs sibling worlds.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError`] if `resume_token` belongs to another
    /// world, the link does not exist, `resume_token` does not match the
    /// link's token, or `carrier` violates the link's [`AsymmetricRoutePolicy`].
    pub fn resume_world_link(
        &mut self,
        participant_id: &str,
        world_id: &str,
        resume_token: &str,
        carrier: CarrierKind,
    ) -> Result<ParticipantWorldLink, MultiNodeSessionError> {
        if let Some((_, owner_world)) = self.resume_token_owner.get(resume_token)
            && owner_world != world_id
        {
            return Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_id.to_owned(),
                minted_for: owner_world.clone(),
            });
        }
        let link = self
            .links
            .get_mut(&(participant_id.to_owned(), world_id.to_owned()))
            .ok_or_else(|| MultiNodeSessionError::LinkNotFound {
                participant_id: participant_id.to_owned(),
                world_id: world_id.to_owned(),
            })?;
        if link.resume_token != resume_token {
            return Err(MultiNodeSessionError::InvalidResumeToken {
                world_id: world_id.to_owned(),
            });
        }
        link.route_policy.authorize_write(carrier)?;
        link.carrier = carrier;
        link.connected = true;
        link.resume_count = link.resume_count.saturating_add(1);
        Ok(link.clone())
    }

    /// Dispatches a signed [`CrossWorldFrame`] to its independent target world
    /// after verifying source host attestation, pinned trust, target policy,
    /// carrier non-downgrade, strict signature, and nonce monotonicity.
    ///
    /// # Errors
    ///
    /// Returns [`MultiNodeSessionError`] if the source host key mismatches
    /// the registered authority, source or target disallows cross-world
    /// writes, `target_world_id` is unregistered, or trust/signature/replay/
    /// carrier verification fails.
    pub fn dispatch_cross_world_frame(
        &mut self,
        frame: &CrossWorldFrame,
        carrier: CarrierKind,
        now_ms: u64,
    ) -> Result<DeliveredCrossWorldEffect, MultiNodeSessionError> {
        if let Some(source) = self.worlds.get(&frame.source_attestation.world_id) {
            if source.host_key != frame.source_attestation.host_key {
                return Err(MultiNodeSessionError::HostAuthorityMismatch {
                    world_id: frame.source_attestation.world_id.clone(),
                });
            }
            if !source.cross_world_write_allowed {
                return Err(MultiNodeSessionError::Trust(
                    CrossHostTrustError::CrossWorldWriteForbidden {
                        world_id: frame.source_attestation.world_id.clone(),
                    },
                ));
            }
        }
        let target = self
            .worlds
            .get(&frame.target_world_id)
            .ok_or_else(|| MultiNodeSessionError::WorldNotFound(frame.target_world_id.clone()))?;
        let target_allowed = target.cross_world_write_allowed;
        let target_route_policy = target.route_policy.clone();

        self.trust_store.verify_cross_world_frame(
            frame,
            target_allowed,
            carrier,
            &target_route_policy,
            now_ms,
        )?;

        let effect = DeliveredCrossWorldEffect {
            source_world_id: frame.source_attestation.world_id.clone(),
            target_world_id: frame.target_world_id.clone(),
            source_host_key: frame.source_attestation.host_key,
            source_participant_id: frame.source_participant_id.clone(),
            nonce: frame.nonce,
            payload: frame.payload.clone(),
            delivered_at_ms: now_ms,
        };
        self.delivered_effects.push(effect.clone());
        Ok(effect)
    }

    /// Lists all world links held by `participant_id`.
    #[must_use]
    pub fn links_for_participant(&self, participant_id: &str) -> Vec<&ParticipantWorldLink> {
        self.links
            .iter()
            .filter(|((pid, _), _)| pid == participant_id)
            .map(|(_, link)| link)
            .collect()
    }

    /// Looks up one participant's link to `world_id`.
    #[must_use]
    pub fn link(&self, participant_id: &str, world_id: &str) -> Option<&ParticipantWorldLink> {
        self.links
            .get(&(participant_id.to_owned(), world_id.to_owned()))
    }

    /// Lists all registered world authorities.
    #[must_use]
    pub fn worlds(&self) -> Vec<&WorldAuthorityRecord> {
        self.worlds.values().collect()
    }

    /// Returns all verified cross-world effects delivered so far.
    #[must_use]
    pub fn delivered_effects(&self) -> &[DeliveredCrossWorldEffect] {
        &self.delivered_effects
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use super::*;
    use crate::multi_node_session::CrossHostTrustPolicy;

    fn strict_quic_policy() -> AsymmetricRoutePolicy {
        AsymmetricRoutePolicy {
            min_carrier: CarrierKind::IrohQuic,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        }
    }

    fn https_policy() -> AsymmetricRoutePolicy {
        AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::Https,
        }
    }

    fn arb_id() -> impl Strategy<Value = String> {
        "[a-z][a-z0-9_-]{1,15}"
    }

    proptest! {
        #[test]
        fn cross_world_capability_cannot_be_reminted_or_reused(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            cap_digest in any::<[u8; 32]>(),
            world_a in arb_id(),
            world_b in arb_id(),
            participant in arb_id(),
            token in "[a-zA-Z0-9_-]{8,24}",
        ) {
            prop_assume!(world_a != world_b);
            let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
            let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

            let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
                CrossHostTrustPolicy::default(),
            ));
            router
                .register_world_authority(&world_a, key_a, true, strict_quic_policy())
                .unwrap();
            router
                .register_world_authority(&world_b, key_b, true, strict_quic_policy())
                .unwrap();
            router.mint_world_join_cap(&world_a, cap_digest).unwrap();

            let remint = router.mint_world_join_cap(&world_b, cap_digest);
            prop_assert_eq!(
                remint,
                Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                    presented_for: world_b.clone(),
                    minted_for: world_a.clone(),
                })
            );

            let attach_wrong = router.attach_participant(
                &participant,
                &world_b,
                cap_digest,
                CarrierKind::IrohQuic,
                &token,
            );
            prop_assert_eq!(
                attach_wrong,
                Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                    presented_for: world_b,
                    minted_for: world_a,
                })
            );
        }

        #[test]
        fn disconnect_and_resume_isolate_sibling_worlds_and_refuse_cross_world_tokens(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
            cap_a in any::<[u8; 32]>(),
            cap_b in any::<[u8; 32]>(),
            world_a in arb_id(),
            world_b in arb_id(),
            participant in arb_id(),
            token_a in "[a-zA-Z0-9]{8,20}",
            token_b in "[a-zA-Z0-9]{8,20}",
            resumes in 1usize..=5,
        ) {
            prop_assume!(world_a != world_b);
            prop_assume!(cap_a != cap_b);
            prop_assume!(token_a != token_b);

            let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
            let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

            let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
                CrossHostTrustPolicy::default(),
            ));
            router
                .register_world_authority(&world_a, key_a, true, https_policy())
                .unwrap();
            router
                .register_world_authority(&world_b, key_b, true, https_policy())
                .unwrap();
            router.mint_world_join_cap(&world_a, cap_a).unwrap();
            router.mint_world_join_cap(&world_b, cap_b).unwrap();

            router
                .attach_participant(&participant, &world_a, cap_a, CarrierKind::Https, &token_a)
                .unwrap();
            router
                .attach_participant(&participant, &world_b, cap_b, CarrierKind::Https, &token_b)
                .unwrap();

            for step in 1..=resumes {
                router.disconnect_world_link(&participant, &world_a).unwrap();
                prop_assert!(!router.link(&participant, &world_a).unwrap().connected);
                prop_assert!(router.link(&participant, &world_b).unwrap().connected);

                let cross = router.resume_world_link(
                    &participant,
                    &world_b,
                    &token_a,
                    CarrierKind::Https,
                );
                prop_assert_eq!(
                    cross,
                    Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                        presented_for: world_b.clone(),
                        minted_for: world_a.clone(),
                    })
                );

                let resumed = router
                    .resume_world_link(&participant, &world_a, &token_a, CarrierKind::IrohQuic)
                    .unwrap();
                prop_assert!(resumed.connected);
                prop_assert_eq!(resumed.resume_count, step as u64);
                prop_assert_eq!(router.link(&participant, &world_b).unwrap().resume_count, 0);
            }
        }

        #[test]
        fn carrier_downgrade_is_refused_across_attach_update_and_resume(
            seed in any::<[u8; 32]>(),
            cap in any::<[u8; 32]>(),
            world in arb_id(),
            participant in arb_id(),
            token in "[a-zA-Z0-9]{8,20}",
            downgraded in prop_oneof![
                Just(CarrierKind::Telnet),
                Just(CarrierKind::SneakernetBundle),
            ],
        ) {
            let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
            let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
                CrossHostTrustPolicy::default(),
            ));
            router
                .register_world_authority(&world, key, true, https_policy())
                .unwrap();
            router.mint_world_join_cap(&world, cap).unwrap();

            prop_assert!(matches!(
                router.attach_participant(&participant, &world, cap, downgraded, &token),
                Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade { .. }))
            ), "expected CarrierDowngrade");

            router
                .attach_participant(&participant, &world, cap, CarrierKind::Https, &token)
                .unwrap();
            prop_assert!(matches!(
                router.update_link_carrier(&participant, &world, downgraded),
                Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade { .. }))
            ), "expected CarrierDowngrade");
            router.disconnect_world_link(&participant, &world).unwrap();
            prop_assert!(matches!(
                router.resume_world_link(&participant, &world, &token, downgraded),
                Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade { .. }))
            ), "expected CarrierDowngrade");
            prop_assert!(!router.link(&participant, &world).unwrap().connected);
        }

        #[test]
        fn router_records_json_and_full_router_postcard_round_trip(
            seed in any::<[u8; 32]>(),
            cap in any::<[u8; 32]>(),
            world in arb_id(),
            participant in arb_id(),
            token in "[a-zA-Z0-9]{8,20}",
            nonce in any::<u64>(),
            delivered_at_ms in any::<u64>(),
            payload in proptest::collection::vec(any::<u8>(), 0..=64),
        ) {
            let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
            let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
                CrossHostTrustPolicy::default(),
            ));
            router
                .register_world_authority(&world, key, true, strict_quic_policy())
                .unwrap();
            router.mint_world_join_cap(&world, cap).unwrap();
            let link = router
                .attach_participant(&participant, &world, cap, CarrierKind::IrohQuic, &token)
                .unwrap();

            let link_json = serde_json::to_string(&link).unwrap();
            let decoded_link: ParticipantWorldLink = serde_json::from_str(&link_json).unwrap();
            prop_assert_eq!(decoded_link, link);

            let authority = router.worlds()[0].clone();
            let auth_json = serde_json::to_string(&authority).unwrap();
            let decoded_auth: WorldAuthorityRecord = serde_json::from_str(&auth_json).unwrap();
            prop_assert_eq!(decoded_auth, authority);

            let effect = DeliveredCrossWorldEffect {
                source_world_id: world.clone(),
                target_world_id: world,
                source_host_key: key,
                source_participant_id: participant,
                nonce,
                payload,
                delivered_at_ms,
            };
            let effect_json = serde_json::to_string(&effect).unwrap();
            let decoded_effect: DeliveredCrossWorldEffect =
                serde_json::from_str(&effect_json).unwrap();
            prop_assert_eq!(decoded_effect, effect);

            let bytes = postcard::to_allocvec(&router).unwrap();
            let decoded_router: MultiNodeSessionRouter = postcard::from_bytes(&bytes).unwrap();
            prop_assert_eq!(decoded_router, router);
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    fn sample_route_policy() -> AsymmetricRoutePolicy {
        AsymmetricRoutePolicy {
            min_carrier: CarrierKind::IrohQuic,
            read_carrier: CarrierKind::IrohQuic,
            write_carrier: CarrierKind::IrohQuic,
        }
    }

    #[test]
    fn world_authority_record_rejects_unknown_fields() {
        let mut admitted = BTreeSet::new();
        admitted.insert([7u8; 32]);
        let record = WorldAuthorityRecord {
            world_id: "world-alpha".to_owned(),
            host_key: [1u8; 32],
            cross_world_write_allowed: false,
            route_policy: sample_route_policy(),
            admitted_join_caps: admitted,
        };
        let mut value = serde_json::to_value(&record).unwrap();
        let round_tripped: WorldAuthorityRecord =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, record);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), serde_json::json!(true));
        let err = serde_json::from_value::<WorldAuthorityRecord>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn participant_world_link_rejects_unknown_fields() {
        let link = ParticipantWorldLink {
            participant_id: "peer-1".to_owned(),
            world_id: "world-alpha".to_owned(),
            host_key: [2u8; 32],
            join_cap_digest: [3u8; 32],
            resume_token: "resume-tok-1".to_owned(),
            carrier: CarrierKind::IrohQuic,
            route_policy: sample_route_policy(),
            connected: true,
            resume_count: 1,
        };
        let mut value = serde_json::to_value(&link).unwrap();
        let round_tripped: ParticipantWorldLink =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, link);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), serde_json::json!("x"));
        let err = serde_json::from_value::<ParticipantWorldLink>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn delivered_cross_world_effect_rejects_unknown_fields() {
        let effect = DeliveredCrossWorldEffect {
            source_world_id: "world-a".to_owned(),
            target_world_id: "world-b".to_owned(),
            source_host_key: [4u8; 32],
            source_participant_id: "peer-2".to_owned(),
            nonce: 42,
            payload: vec![1, 2, 3],
            delivered_at_ms: 1_700_000_000_000,
        };
        let mut value = serde_json::to_value(&effect).unwrap();
        let round_tripped: DeliveredCrossWorldEffect =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, effect);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), serde_json::json!(99));
        let err = serde_json::from_value::<DeliveredCrossWorldEffect>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn multi_node_session_router_rejects_unknown_fields() {
        let router = MultiNodeSessionRouter::default();
        let mut value = serde_json::to_value(&router).unwrap();
        let round_tripped: MultiNodeSessionRouter =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, router);

        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected_field".to_owned(), serde_json::json!(false));
        let err = serde_json::from_value::<MultiNodeSessionRouter>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }
}
