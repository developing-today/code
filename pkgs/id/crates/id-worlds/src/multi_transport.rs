//! Multi-transport carrier contract, asymmetric routing policy, and external
//! chat proxy adapter contract (#13926, #13929, Edge Case #14).
//!
//! Enforces three non-negotiable security invariants across heterogeneous
//! carriers (Iroh QUIC, HTTPS, SSH, Gemini TLS, Gopher, Telnet, Sneakernet
//! `IDBUNDLE` store-and-forward):
//!
//! 1. **No carrier downgrade**: once a session requires an encrypted or
//!    authenticated carrier tier, falling back to a lower-tier plaintext
//!    carrier is refused with [`TransportError::CarrierDowngrade`].
//! 2. **Read-only carrier write refusal**: attempting a mutating action over a
//!    read-only carrier (such as passive Gopher/broadcast) fails closed with
//!    [`TransportError::ReadOnlyCarrier`].
//! 3. **Receipt-time capability revocation**: store-and-forward envelopes
//!    (e.g., sneakernet / async bridge) are re-verified against the revocation
//!    set at *receipt time*, never trusted solely on send-time validity
//!    ([`TransportError::CapabilityRevoked`]).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Transport carrier kinds supported across `id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarrierKind {
    /// Plaintext RFC 1436 Gopher (read-only by default).
    Gopher,
    /// Plaintext RFC 854 Telnet (loopback/overlay gated).
    Telnet,
    /// Offline store-and-forward `IDBUNDLE` sneakernet.
    SneakernetBundle,
    /// TLS `gemini://` with TOFU certificate pinning.
    GeminiTls,
    /// HTTPS / WebSocket over TLS.
    Https,
    /// Authenticated SSH transport.
    Ssh,
    /// End-to-end encrypted Iroh QUIC transport.
    IrohQuic,
}

impl CarrierKind {
    /// Monotonic security tier (`0` = plaintext, `1` = signed offline bundle,
    /// `2` = TLS/TOFU, `3` = mutually authenticated E2E).
    #[must_use]
    pub const fn security_tier(self) -> u8 {
        match self {
            Self::Gopher | Self::Telnet => 0,
            Self::SneakernetBundle => 1,
            Self::GeminiTls | Self::Https => 2,
            Self::Ssh | Self::IrohQuic => 3,
        }
    }

    /// Whether this carrier natively allows mutating writes without an
    /// authenticated back-channel.
    #[must_use]
    pub const fn supports_writes(self) -> bool {
        !matches!(self, Self::Gopher)
    }
}

/// Errors produced when validating an asymmetric multi-transport route or
/// store-and-forward receipt.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// Proposed carrier has a lower security tier than the session's floor.
    #[error(
        "carrier downgrade refused: {proposed:?} (tier {proposed_tier}) < required {required:?} (tier {required_tier})"
    )]
    CarrierDowngrade {
        /// Minimum required carrier.
        required: CarrierKind,
        /// Minimum required security tier.
        required_tier: u8,
        /// Proposed fallback carrier.
        proposed: CarrierKind,
        /// Proposed carrier security tier.
        proposed_tier: u8,
    },
    /// Mutating write attempted over a read-only carrier.
    #[error("write refused over read-only carrier {0:?}")]
    ReadOnlyCarrier(CarrierKind),
    /// Capability was revoked before receipt of a store-and-forward message.
    #[error("capability {0:?} revoked at receipt time")]
    CapabilityRevoked(String),
}

/// Asymmetric routing policy separating outbound delivery from inbound reply
/// carriers while enforcing non-downgrade and write capability checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsymmetricRoutePolicy {
    /// Minimum required security floor carrier.
    pub min_carrier: CarrierKind,
    /// Carrier used for outbound reads/views.
    pub read_carrier: CarrierKind,
    /// Carrier used for mutating writes/actions.
    pub write_carrier: CarrierKind,
}

impl AsymmetricRoutePolicy {
    /// Validate that neither carrier downgrades below `min_carrier` and that
    /// `write_carrier` supports writes.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::CarrierDowngrade`] or
    /// [`TransportError::ReadOnlyCarrier`].
    pub fn validate(&self) -> Result<(), TransportError> {
        let min_tier = self.min_carrier.security_tier();
        for proposed in [self.read_carrier, self.write_carrier] {
            let tier = proposed.security_tier();
            if tier < min_tier {
                return Err(TransportError::CarrierDowngrade {
                    required: self.min_carrier,
                    required_tier: min_tier,
                    proposed,
                    proposed_tier: tier,
                });
            }
        }
        if !self.write_carrier.supports_writes() {
            return Err(TransportError::ReadOnlyCarrier(self.write_carrier));
        }
        Ok(())
    }

    /// Validate a single write request on `carrier` against `min_carrier`.
    ///
    /// # Errors
    ///
    /// Rejects downgrades and read-only carriers.
    pub fn authorize_write(&self, carrier: CarrierKind) -> Result<(), TransportError> {
        if !carrier.supports_writes() {
            return Err(TransportError::ReadOnlyCarrier(carrier));
        }
        let min_tier = self.min_carrier.security_tier();
        let tier = carrier.security_tier();
        if tier < min_tier {
            return Err(TransportError::CarrierDowngrade {
                required: self.min_carrier,
                required_tier: min_tier,
                proposed: carrier,
                proposed_tier: tier,
            });
        }
        Ok(())
    }
}

/// One store-and-forward envelope verified at receipt time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreAndForwardEnvelope {
    /// Unique envelope identifier.
    pub envelope_id: String,
    /// Capability ID authorizing this action when sent.
    pub capability_id: String,
    /// Carrier delivering the envelope.
    pub carrier: CarrierKind,
    /// Whether the envelope mutates state.
    pub is_write: bool,
    /// Payload text.
    pub payload: String,
}

/// Verify a received store-and-forward envelope against `policy` and the
/// current `revoked_capabilities` set at receipt time.
///
/// # Errors
///
/// Rejects revoked capabilities, carrier downgrades, and read-only writes.
pub fn verify_store_and_forward_receipt(
    envelope: &StoreAndForwardEnvelope,
    policy: &AsymmetricRoutePolicy,
    revoked_capabilities: &BTreeSet<String>,
) -> Result<(), TransportError> {
    if revoked_capabilities.contains(&envelope.capability_id) {
        return Err(TransportError::CapabilityRevoked(
            envelope.capability_id.clone(),
        ));
    }
    if envelope.is_write {
        policy.authorize_write(envelope.carrier)?;
    } else if envelope.carrier.security_tier() < policy.min_carrier.security_tier() {
        return Err(TransportError::CarrierDowngrade {
            required: policy.min_carrier,
            required_tier: policy.min_carrier.security_tier(),
            proposed: envelope.carrier,
            proposed_tier: envelope.carrier.security_tier(),
        });
    }
    Ok(())
}

/// Access granted to a world join under a [`WorldJoinPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinAccess {
    /// The carrier meets the world's minimum tier: full session access,
    /// bounded only by the join capability's own scopes.
    Full,
    /// The carrier is below the world's minimum tier but the world allows
    /// read-only joins from it: the session may observe, and every mutating
    /// frame is refused.
    ReadOnly,
}

/// A world's declared carrier policy for joins (#18621): the minimum
/// carrier security tier a join must arrive on, and whether joins below
/// that tier may still read.
///
/// Until this policy existed, [`CarrierKind::security_tier`] and
/// [`AsymmetricRoutePolicy`] were exercised only by demo routes, so a
/// world could not require a minimum carrier tier for its joins. The
/// session layer ([`crate::world_session`]) evaluates this policy against
/// the transport's declared carrier when a `join` frame arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldJoinPolicy {
    /// Minimum carrier a full (mutating) join must arrive on.
    pub min_join_carrier: CarrierKind,
    /// Whether a join arriving on a carrier below `min_join_carrier` may
    /// proceed read-only instead of being refused outright.
    pub allow_read_only_below_min: bool,
}

impl WorldJoinPolicy {
    /// Authorize one join arriving on `carrier`.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::CarrierDowngrade`] — whose message names
    /// the required and proposed carriers and tiers — when the carrier is
    /// below the minimum and read-only joins are not allowed below it.
    pub fn authorize_join(&self, carrier: CarrierKind) -> Result<JoinAccess, TransportError> {
        let min_tier = self.min_join_carrier.security_tier();
        let tier = carrier.security_tier();
        if tier >= min_tier {
            return Ok(JoinAccess::Full);
        }
        if self.allow_read_only_below_min {
            return Ok(JoinAccess::ReadOnly);
        }
        Err(TransportError::CarrierDowngrade {
            required: self.min_join_carrier,
            required_tier: min_tier,
            proposed: carrier,
            proposed_tier: tier,
        })
    }
}

/// Supported external chat proxy bridge networks (#13926 / #13929 §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalChatNetwork {
    /// Zulip stream/topic bridge.
    Zulip,
    /// Slack channel/thread bridge.
    Slack,
    /// Discord guild/channel bridge.
    Discord,
}

/// Normalized inbound/outbound message bridged between an external chat
/// network and `id`'s global stream / IRC channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalChatMessage {
    /// Source or destination external network.
    pub network: ExternalChatNetwork,
    /// External channel / stream / guild path.
    pub external_channel: String,
    /// Mapped `id` channel name.
    pub id_channel: String,
    /// Author display handle.
    pub author: String,
    /// Plain UTF-8 message body (control-character free).
    pub body: String,
    /// Optional parent message ID for threaded replies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Contract implemented by Zulip/Slack/Discord chat proxy adapters.
pub trait ExternalChatProxyAdapter: Send + Sync {
    /// Network handled by this adapter.
    fn network(&self) -> ExternalChatNetwork;
    /// Convert an external payload into a normalized [`ExternalChatMessage`].
    fn normalize_inbound(
        &self,
        external_channel: &str,
        author: &str,
        body: &str,
    ) -> ExternalChatMessage;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rejects_downgrade_readonly_write_and_receipt_revocation() {
        let policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::IrohQuic,
        };
        assert!(policy.validate().is_ok());

        // Downgrade to plaintext Telnet refused
        assert!(matches!(
            policy.authorize_write(CarrierKind::Telnet),
            Err(TransportError::CarrierDowngrade { .. })
        ));

        // Write over read-only Gopher refused
        let loose = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Gopher,
            read_carrier: CarrierKind::Gopher,
            write_carrier: CarrierKind::Gopher,
        };
        assert!(matches!(
            loose.validate(),
            Err(TransportError::ReadOnlyCarrier(CarrierKind::Gopher))
        ));

        // Receipt-time revocation rejects store-and-forward envelope
        let env = StoreAndForwardEnvelope {
            envelope_id: "env-1".into(),
            capability_id: "cap-42".into(),
            carrier: CarrierKind::IrohQuic,
            is_write: true,
            payload: "post hello".into(),
        };
        let mut revoked = BTreeSet::new();
        revoked.insert("cap-42".into());
        assert!(matches!(
            verify_store_and_forward_receipt(&env, &policy, &revoked),
            Err(TransportError::CapabilityRevoked(_))
        ));
    }

    #[test]
    fn join_policy_refuses_below_minimum_tier_with_a_named_reason() {
        // Oracle: #18621 acceptance — a join over a lower tier than the
        // world's declared minimum is refused, and the refusal names the
        // required carrier/tier and the proposed carrier/tier.
        let policy = WorldJoinPolicy {
            min_join_carrier: CarrierKind::Https,
            allow_read_only_below_min: false,
        };
        let error = policy.authorize_join(CarrierKind::Telnet).unwrap_err();
        assert!(matches!(
            error,
            TransportError::CarrierDowngrade {
                required: CarrierKind::Https,
                required_tier: 2,
                proposed: CarrierKind::Telnet,
                proposed_tier: 0,
            }
        ));
        let reason = error.to_string();
        assert!(reason.contains("Https"), "{reason}");
        assert!(reason.contains("Telnet"), "{reason}");
    }

    #[test]
    fn join_policy_grants_full_at_or_above_minimum_and_read_only_below_when_allowed() {
        // Oracle: #18621 acceptance — at/above the minimum the join is
        // full; below it, a world that allows read-only joins below the
        // minimum grants read-only access instead of refusing.
        let policy = WorldJoinPolicy {
            min_join_carrier: CarrierKind::Https,
            allow_read_only_below_min: true,
        };
        assert_eq!(
            policy.authorize_join(CarrierKind::Https),
            Ok(JoinAccess::Full)
        );
        assert_eq!(
            policy.authorize_join(CarrierKind::IrohQuic),
            Ok(JoinAccess::Full)
        );
        assert_eq!(
            policy.authorize_join(CarrierKind::Gopher),
            Ok(JoinAccess::ReadOnly)
        );
        assert_eq!(
            policy.authorize_join(CarrierKind::SneakernetBundle),
            Ok(JoinAccess::ReadOnly)
        );
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_carrier() -> impl Strategy<Value = CarrierKind> {
        prop_oneof![
            Just(CarrierKind::Gopher),
            Just(CarrierKind::Telnet),
            Just(CarrierKind::SneakernetBundle),
            Just(CarrierKind::GeminiTls),
            Just(CarrierKind::Https),
            Just(CarrierKind::Ssh),
            Just(CarrierKind::IrohQuic),
        ]
    }

    fn arb_network() -> impl Strategy<Value = ExternalChatNetwork> {
        prop_oneof![
            Just(ExternalChatNetwork::Zulip),
            Just(ExternalChatNetwork::Slack),
            Just(ExternalChatNetwork::Discord),
        ]
    }

    proptest! {
        #[test]
        fn carrier_invariants_and_wire_types_json_round_trip(
            min_carrier in arb_carrier(),
            read_carrier in arb_carrier(),
            write_carrier in arb_carrier(),
            is_write in any::<bool>(),
            allow_ro in any::<bool>(),
            network in arb_network(),
            thread_id in proptest::option::of("[a-z0-9_-]{1,12}"),
        ) {
            prop_assert!(min_carrier.security_tier() <= 3);
            prop_assert_eq!(
                min_carrier.supports_writes(),
                !matches!(min_carrier, CarrierKind::Gopher)
            );

            let policy = AsymmetricRoutePolicy {
                min_carrier,
                read_carrier,
                write_carrier,
            };
            let policy_rt: AsymmetricRoutePolicy =
                serde_json::from_str(&serde_json::to_string(&policy).unwrap()).unwrap();
            prop_assert_eq!(policy_rt, policy);

            let env = StoreAndForwardEnvelope {
                envelope_id: "env-prop".to_owned(),
                capability_id: "cap-prop".to_owned(),
                carrier: write_carrier,
                is_write,
                payload: "hello".to_owned(),
            };
            let env_rt: StoreAndForwardEnvelope =
                serde_json::from_str(&serde_json::to_string(&env).unwrap()).unwrap();
            prop_assert_eq!(env_rt, env);

            let join_policy = WorldJoinPolicy {
                min_join_carrier: min_carrier,
                allow_read_only_below_min: allow_ro,
            };
            let join_rt: WorldJoinPolicy =
                serde_json::from_str(&serde_json::to_string(&join_policy).unwrap()).unwrap();
            prop_assert_eq!(join_rt, join_policy);

            let chat_msg = ExternalChatMessage {
                network,
                external_channel: "#general".to_owned(),
                id_channel: "general".to_owned(),
                author: "alice".to_owned(),
                body: "hi".to_owned(),
                thread_id,
            };
            let chat_rt: ExternalChatMessage =
                serde_json::from_str(&serde_json::to_string(&chat_msg).unwrap()).unwrap();
            prop_assert_eq!(chat_rt, chat_msg);
        }

        #[test]
        fn asymmetric_route_policy_validate_and_authorize_write_are_exact(
            min_carrier in arb_carrier(),
            read_carrier in arb_carrier(),
            write_carrier in arb_carrier(),
            proposed in arb_carrier(),
        ) {
            let policy = AsymmetricRoutePolicy {
                min_carrier,
                read_carrier,
                write_carrier,
            };
            let expected_valid = read_carrier.security_tier() >= min_carrier.security_tier()
                && write_carrier.security_tier() >= min_carrier.security_tier()
                && write_carrier.supports_writes();
            prop_assert_eq!(policy.validate().is_ok(), expected_valid);

            let write_res = policy.authorize_write(proposed);
            if !proposed.supports_writes() {
                prop_assert_eq!(write_res, Err(TransportError::ReadOnlyCarrier(proposed)));
            } else if proposed.security_tier() < min_carrier.security_tier() {
                prop_assert_eq!(
                    write_res,
                    Err(TransportError::CarrierDowngrade {
                        required: min_carrier,
                        required_tier: min_carrier.security_tier(),
                        proposed,
                        proposed_tier: proposed.security_tier(),
                    })
                );
            } else {
                prop_assert_eq!(write_res, Ok(()));
            }
        }

        #[test]
        fn store_and_forward_revocation_takes_precedence_over_carrier_checks(
            min_carrier in arb_carrier(),
            carrier in arb_carrier(),
            is_write in any::<bool>(),
            is_revoked in any::<bool>(),
            cap_id in "[a-z0-9_-]{1,12}",
        ) {
            let policy = AsymmetricRoutePolicy {
                min_carrier,
                read_carrier: min_carrier,
                write_carrier: CarrierKind::IrohQuic,
            };
            let env = StoreAndForwardEnvelope {
                envelope_id: "env-1".to_owned(),
                capability_id: cap_id.clone(),
                carrier,
                is_write,
                payload: "body".to_owned(),
            };
            let mut revoked = BTreeSet::new();
            if is_revoked {
                revoked.insert(cap_id.clone());
            }

            let res = verify_store_and_forward_receipt(&env, &policy, &revoked);
            if is_revoked {
                prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
            } else if is_write {
                prop_assert_eq!(res, policy.authorize_write(carrier));
            } else if carrier.security_tier() < min_carrier.security_tier() {
                prop_assert!(matches!(res, Err(TransportError::CarrierDowngrade { .. })), "expected carrier downgrade refusal");
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }

        #[test]
        fn world_join_policy_partitions_carriers_cleanly(
            min_join_carrier in arb_carrier(),
            allow_read_only_below_min in any::<bool>(),
            carrier in arb_carrier(),
        ) {
            let policy = WorldJoinPolicy {
                min_join_carrier,
                allow_read_only_below_min,
            };
            let res = policy.authorize_join(carrier);
            if carrier.security_tier() >= min_join_carrier.security_tier() {
                prop_assert_eq!(res, Ok(JoinAccess::Full));
            } else if allow_read_only_below_min {
                prop_assert_eq!(res, Ok(JoinAccess::ReadOnly));
            } else {
                prop_assert_eq!(
                    res,
                    Err(TransportError::CarrierDowngrade {
                        required: min_join_carrier,
                        required_tier: min_join_carrier.security_tier(),
                        proposed: carrier,
                        proposed_tier: carrier.security_tier(),
                    })
                );
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn transport_policies_and_envelopes_round_trip_and_reject_unknown_field() {
        let route = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::IrohQuic,
        };
        let mut route_val = serde_json::to_value(&route).unwrap();
        assert_eq!(
            serde_json::from_value::<AsymmetricRoutePolicy>(route_val.clone()).unwrap(),
            route
        );
        route_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<AsymmetricRoutePolicy>(route_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let env = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: "cap-1".to_owned(),
            carrier: CarrierKind::IrohQuic,
            is_write: true,
            payload: "hello".to_owned(),
        };
        let mut env_val = serde_json::to_value(&env).unwrap();
        assert_eq!(
            serde_json::from_value::<StoreAndForwardEnvelope>(env_val.clone()).unwrap(),
            env
        );
        env_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<StoreAndForwardEnvelope>(env_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let join = WorldJoinPolicy {
            min_join_carrier: CarrierKind::Https,
            allow_read_only_below_min: false,
        };
        let mut join_val = serde_json::to_value(join).unwrap();
        assert_eq!(
            serde_json::from_value::<WorldJoinPolicy>(join_val.clone()).unwrap(),
            join
        );
        join_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<WorldJoinPolicy>(join_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let msg = ExternalChatMessage {
            network: ExternalChatNetwork::Zulip,
            external_channel: "general".to_owned(),
            id_channel: "lobby".to_owned(),
            author: "alice".to_owned(),
            body: "ping".to_owned(),
            thread_id: None,
        };
        let mut msg_val = serde_json::to_value(&msg).unwrap();
        assert_eq!(
            serde_json::from_value::<ExternalChatMessage>(msg_val.clone()).unwrap(),
            msg
        );
        msg_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<ExternalChatMessage>(msg_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }
}
