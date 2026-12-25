//! Recovering authority across interrupted effects, and TUF-style channel
//! decisions (IDEA-0325, IDEA-0341, #22971).
//!
//! ## Interrupted effects
//!
//! One user command can produce a durable intent, a remote acceptance, an
//! external effect and readable receipts. A lost reply proves neither
//! success nor failure. The design record
//! (`doc/2026-11-23T14-05-00Z_design_id_retry_effects`) gives the admissible
//! action for each recovery observation; [`EffectLedger::recover`] is that
//! table as code:
//!
//! | Observation | Action |
//! | --- | --- |
//! | Intent durable, remote acceptance unknown | [`RecoveryAction::Resend`] the same identity, if the current grant may send |
//! | Effect committed once, receipt readable | [`RecoveryAction::ReadReceipt`], if the current grant may read it |
//! | Grant revoked, receipt not readable | [`RecoveryAction::Refuse`], disclosing nothing protected |
//! | Provider neither idempotent nor queryable | [`RecoveryAction::Uncertain`], ask for an authorized reconciliation |
//!
//! A [`RequestId`] binds principal, operation, arguments and effect
//! identity. The same id arriving with different content is refused, so a
//! retry can never smuggle in a different effect. The ledger never records a
//! second commit for one id, which keeps the external effect count at one
//! across lost replies, restarts and grant changes.
//!
//! ## Channel decisions
//!
//! A [`ChannelState`] keeps the newest accepted channel metadata version and
//! every digest it has verified. A signed announcement is accepted only when
//! its version is above the accepted one, so an old signed announcement can
//! never supersede newer metadata. A deliberate rollback is a new decision:
//! a higher version, signed by the channel key, naming an older digest this
//! state already verified and the checkpoint it is compatible with.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

/// A 32-byte digest.
pub type Digest = [u8; 32];

const REQUEST_CONTEXT: &str = "developing-today/id/effect-request/v1";
const CHANNEL_DOMAIN: &[u8] = b"developing-today/id/channel-decision/v1\0";

/// The stable identity of one requested effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub Digest);

/// What a request names: who asks, for what, with which arguments, against
/// which external effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectRequest {
    /// The requesting principal (for example a key or account id).
    pub principal: Vec<u8>,
    /// The operation name.
    pub operation: String,
    /// The canonical argument bytes.
    pub arguments: Vec<u8>,
    /// The caller's identity for the external effect (its idempotency key).
    pub effect_id: Vec<u8>,
}

fn absorb(hasher: &mut blake3::Hasher, part: &[u8]) {
    hasher.update(&u64::try_from(part.len()).unwrap_or(u64::MAX).to_le_bytes());
    hasher.update(part);
}

impl EffectRequest {
    /// The id the caller retries under: the effect identity scoped to the
    /// principal and operation.
    #[must_use]
    pub fn id(&self) -> RequestId {
        let mut hasher = blake3::Hasher::new_derive_key(REQUEST_CONTEXT);
        absorb(&mut hasher, b"id");
        absorb(&mut hasher, &self.principal);
        absorb(&mut hasher, self.operation.as_bytes());
        absorb(&mut hasher, &self.effect_id);
        RequestId(*hasher.finalize().as_bytes())
    }

    /// A digest of every field, so a retry under the same id with other
    /// content is detected.
    #[must_use]
    pub fn content_digest(&self) -> Digest {
        let mut hasher = blake3::Hasher::new_derive_key(REQUEST_CONTEXT);
        absorb(&mut hasher, b"content");
        absorb(&mut hasher, &self.principal);
        absorb(&mut hasher, self.operation.as_bytes());
        absorb(&mut hasher, &self.arguments);
        absorb(&mut hasher, &self.effect_id);
        *hasher.finalize().as_bytes()
    }
}

/// What the external provider promises about repeated requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderContract {
    /// The provider deduplicates by effect id, so a resend is safe.
    Idempotent,
    /// The provider can be asked whether an effect id was applied.
    Lookup,
    /// Neither: a resend may apply the effect twice.
    None,
}

/// What the current grant allows, read at recovery time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct CurrentGrant {
    /// May send a request for this operation now.
    pub may_send: bool,
    /// May read an earlier receipt for this request.
    pub may_read_receipt: bool,
    /// May see audit details (who queued, carried and accepted it).
    pub may_see_audit: bool,
}

/// What the local node knows about one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectState {
    /// Durably recorded; nothing heard from the provider.
    Intended,
    /// The provider acknowledged receipt but not completion.
    RemoteAccepted,
    /// The effect was applied; `receipt` is the provider's receipt digest.
    Committed {
        /// The provider's receipt.
        receipt: Digest,
    },
    /// The outcome cannot be established without reconciliation.
    Uncertain,
}

/// The admissible recovery step for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Resend the same request id; the provider's contract makes it safe.
    Resend,
    /// Ask the provider whether the effect id was applied before deciding.
    Query,
    /// Read the earlier receipt; no new effect.
    ReadReceipt {
        /// The receipt.
        receipt: Digest,
        /// Whether audit details may be shown with it.
        with_audit: bool,
    },
    /// The current grant allows neither a resend nor reading the receipt.
    /// Nothing about the earlier effect is disclosed.
    Refuse,
    /// A resend could duplicate the effect and nothing can confirm it: keep
    /// the request uncertain and ask for an authorized reconciliation.
    Uncertain,
}

/// Why the ledger refused an event.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EffectError {
    /// The id is known with different content.
    #[error("request id reused with different content")]
    ContentMismatch,
    /// The id is not in the ledger.
    #[error("unknown request id")]
    Unknown,
    /// A second, different receipt was reported for a committed request.
    #[error("request already committed with another receipt")]
    AlreadyCommitted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    content: Digest,
    contract: ProviderContract,
    state: EffectState,
}

/// The durable intents and their states. Callers persist it however they
/// like; it holds no clock or I/O.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectLedger {
    records: BTreeMap<RequestId, Record>,
}

impl EffectLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the durable intent for `request` before sending it. Recording
    /// the same request again is a no-op that returns the same id.
    ///
    /// # Errors
    ///
    /// [`EffectError::ContentMismatch`] when the id is known with other
    /// content.
    pub fn intend(
        &mut self,
        request: &EffectRequest,
        contract: ProviderContract,
    ) -> Result<RequestId, EffectError> {
        let id = request.id();
        let content = request.content_digest();
        match self.records.get(&id) {
            Some(record) if record.content != content => Err(EffectError::ContentMismatch),
            Some(_) => Ok(id),
            None => {
                self.records.insert(
                    id,
                    Record {
                        content,
                        contract,
                        state: EffectState::Intended,
                    },
                );
                Ok(id)
            }
        }
    }

    /// The state of a request.
    #[must_use]
    pub fn state(&self, id: &RequestId) -> Option<&EffectState> {
        self.records.get(id).map(|record| &record.state)
    }

    /// How many requests are committed. Each id commits at most once.
    #[must_use]
    pub fn committed_count(&self) -> usize {
        self.records
            .values()
            .filter(|record| matches!(record.state, EffectState::Committed { .. }))
            .count()
    }

    fn record_mut(&mut self, id: &RequestId) -> Result<&mut Record, EffectError> {
        self.records.get_mut(id).ok_or(EffectError::Unknown)
    }

    /// The provider acknowledged the request.
    ///
    /// # Errors
    ///
    /// [`EffectError::Unknown`].
    pub fn accepted(&mut self, id: &RequestId) -> Result<(), EffectError> {
        let record = self.record_mut(id)?;
        if matches!(record.state, EffectState::Intended | EffectState::Uncertain) {
            record.state = EffectState::RemoteAccepted;
        }
        Ok(())
    }

    /// The provider reported (or a lookup found) the effect applied with
    /// `receipt`. Reporting the same receipt again is a no-op.
    ///
    /// # Errors
    ///
    /// [`EffectError::Unknown`], or [`EffectError::AlreadyCommitted`] for a
    /// different receipt on a committed request.
    pub fn committed(&mut self, id: &RequestId, receipt: Digest) -> Result<(), EffectError> {
        let record = self.record_mut(id)?;
        match record.state {
            EffectState::Committed { receipt: existing } if existing == receipt => Ok(()),
            EffectState::Committed { .. } => Err(EffectError::AlreadyCommitted),
            _ => {
                record.state = EffectState::Committed { receipt };
                Ok(())
            }
        }
    }

    /// A lookup established that the provider never applied the effect.
    ///
    /// # Errors
    ///
    /// [`EffectError::Unknown`], or [`EffectError::AlreadyCommitted`].
    pub fn not_applied(&mut self, id: &RequestId) -> Result<(), EffectError> {
        let record = self.record_mut(id)?;
        if matches!(record.state, EffectState::Committed { .. }) {
            return Err(EffectError::AlreadyCommitted);
        }
        record.state = EffectState::Intended;
        Ok(())
    }

    /// The reply was lost. For a provider with no idempotency or lookup
    /// contract, an accepted request becomes uncertain.
    ///
    /// # Errors
    ///
    /// [`EffectError::Unknown`].
    pub fn reply_lost(&mut self, id: &RequestId) -> Result<(), EffectError> {
        let record = self.record_mut(id)?;
        if record.contract == ProviderContract::None
            && matches!(
                record.state,
                EffectState::Intended | EffectState::RemoteAccepted
            )
        {
            record.state = EffectState::Uncertain;
        }
        Ok(())
    }

    /// The admissible next step for `request` under the grant held now.
    ///
    /// # Errors
    ///
    /// [`EffectError::Unknown`] or [`EffectError::ContentMismatch`].
    pub fn recover(
        &self,
        request: &EffectRequest,
        grant: CurrentGrant,
    ) -> Result<RecoveryAction, EffectError> {
        let record = self
            .records
            .get(&request.id())
            .ok_or(EffectError::Unknown)?;
        if record.content != request.content_digest() {
            return Err(EffectError::ContentMismatch);
        }
        Ok(match (&record.state, record.contract) {
            (EffectState::Committed { receipt }, _) => {
                if grant.may_read_receipt {
                    RecoveryAction::ReadReceipt {
                        receipt: *receipt,
                        with_audit: grant.may_see_audit,
                    }
                } else {
                    RecoveryAction::Refuse
                }
            }
            (_, _) if !grant.may_send && !grant.may_read_receipt => RecoveryAction::Refuse,
            (EffectState::Uncertain, _) | (_, ProviderContract::None) => {
                if matches!(record.state, EffectState::Intended) && grant.may_send {
                    // Never sent as far as anyone knows: the first send is
                    // not a duplicate.
                    RecoveryAction::Resend
                } else {
                    RecoveryAction::Uncertain
                }
            }
            (_, ProviderContract::Lookup) if grant.may_read_receipt => RecoveryAction::Query,
            (_, ProviderContract::Idempotent) if grant.may_send => RecoveryAction::Resend,
            (_, ProviderContract::Lookup | ProviderContract::Idempotent) => RecoveryAction::Refuse,
        })
    }
}

/// One signed channel decision: "this channel now points at `digest`".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelDecision {
    /// The channel's name.
    pub channel: String,
    /// The metadata version; strictly increasing per channel.
    pub version: u64,
    /// The artifact digest the channel points at.
    pub digest: Digest,
    /// For a rollback, the checkpoint the older digest is compatible with.
    pub rollback_checkpoint: Option<Digest>,
    /// The Ed25519 signature by the channel key.
    pub signature: [u8; 64],
}

/// Why a channel decision was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    /// The decision is for another channel.
    #[error("decision is for another channel")]
    WrongChannel,
    /// The signature does not verify under the channel key.
    #[error("channel decision signature does not verify")]
    BadSignature,
    /// The version is not above the accepted one.
    #[error("channel decision version {offered} does not supersede accepted {accepted}")]
    NotNewer {
        /// The decision's version.
        offered: u64,
        /// The accepted version.
        accepted: u64,
    },
    /// The decision names a digest this state has already verified without
    /// declaring a rollback, or declares a rollback to a digest it never
    /// verified.
    #[error("rollback must name a previously verified digest and a checkpoint")]
    BadRollback,
    /// The rollback checkpoint is not one the caller accepts for that digest.
    #[error("rollback checkpoint is not compatible")]
    IncompatibleCheckpoint,
}

impl ChannelDecision {
    fn signing_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(CHANNEL_DOMAIN.len() + self.channel.len() + 120);
        bytes.extend_from_slice(CHANNEL_DOMAIN);
        bytes.extend_from_slice(
            &u64::try_from(self.channel.len())
                .unwrap_or(u64::MAX)
                .to_le_bytes(),
        );
        bytes.extend_from_slice(self.channel.as_bytes());
        bytes.extend_from_slice(&self.version.to_le_bytes());
        bytes.extend_from_slice(&self.digest);
        match self.rollback_checkpoint {
            Some(checkpoint) => {
                bytes.push(1);
                bytes.extend_from_slice(&checkpoint);
            }
            None => bytes.push(0),
        }
        bytes
    }

    /// Sign a decision with the channel key.
    #[must_use]
    pub fn sign(
        key: &SigningKey,
        channel: &str,
        version: u64,
        digest: Digest,
        rollback_checkpoint: Option<Digest>,
    ) -> Self {
        let mut decision = Self {
            channel: channel.to_owned(),
            version,
            digest,
            rollback_checkpoint,
            signature: [0; 64],
        };
        decision.signature = key.sign(&decision.signing_bytes()).to_bytes();
        decision
    }
}

/// A receiver's accepted state for one channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelState {
    channel: String,
    key: VerifyingKey,
    version: u64,
    current: Option<Digest>,
    verified: BTreeSet<Digest>,
}

impl ChannelState {
    /// A fresh state for `channel`, trusting decisions signed by `key`.
    #[must_use]
    pub fn new(channel: &str, key: VerifyingKey) -> Self {
        Self {
            channel: channel.to_owned(),
            key,
            version: 0,
            current: None,
            verified: BTreeSet::new(),
        }
    }

    /// The accepted metadata version (0 before any decision).
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// The digest the channel points at now.
    #[must_use]
    pub const fn current(&self) -> Option<&Digest> {
        self.current.as_ref()
    }

    /// Apply a decision. `compatible` says whether a rollback checkpoint is
    /// acceptable for the older digest (the caller's installation check).
    ///
    /// # Errors
    ///
    /// Any [`ChannelError`]; a refused decision changes nothing.
    pub fn apply(
        &mut self,
        decision: &ChannelDecision,
        compatible: impl FnOnce(&Digest, &Digest) -> bool,
    ) -> Result<(), ChannelError> {
        if decision.channel != self.channel {
            return Err(ChannelError::WrongChannel);
        }
        self.key
            .verify_strict(
                &decision.signing_bytes(),
                &Signature::from_bytes(&decision.signature),
            )
            .map_err(|_error| ChannelError::BadSignature)?;
        if decision.version <= self.version {
            return Err(ChannelError::NotNewer {
                offered: decision.version,
                accepted: self.version,
            });
        }
        let seen = self.verified.contains(&decision.digest);
        let is_current = self.current == Some(decision.digest);
        match decision.rollback_checkpoint {
            None if seen && !is_current => return Err(ChannelError::BadRollback),
            Some(_) if !seen || is_current => return Err(ChannelError::BadRollback),
            Some(checkpoint) if !compatible(&decision.digest, &checkpoint) => {
                return Err(ChannelError::IncompatibleCheckpoint);
            }
            _ => {}
        }
        self.version = decision.version;
        self.current = Some(decision.digest);
        self.verified.insert(decision.digest);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn request(arguments: &[u8]) -> EffectRequest {
        EffectRequest {
            principal: b"alice".to_vec(),
            operation: "payments.send".to_owned(),
            arguments: arguments.to_vec(),
            effect_id: b"order-7".to_vec(),
        }
    }

    const ALL: CurrentGrant = CurrentGrant {
        may_send: true,
        may_read_receipt: true,
        may_see_audit: true,
    };

    #[test]
    fn worked_case_lost_reply_then_grant_change_keeps_one_effect() {
        let mut ledger = EffectLedger::new();
        let x = request(b"amount=5");
        let id = ledger.intend(&x, ProviderContract::Lookup).unwrap();
        ledger.accepted(&id).unwrap();
        ledger.committed(&id, [9; 32]).unwrap();
        ledger.reply_lost(&id).unwrap();

        // After restart, the sender may no longer send but may still read.
        let changed = CurrentGrant {
            may_send: false,
            may_read_receipt: true,
            may_see_audit: false,
        };
        assert_eq!(
            ledger.recover(&x, changed).unwrap(),
            RecoveryAction::ReadReceipt {
                receipt: [9; 32],
                with_audit: false
            }
        );
        // Re-reporting the commit is idempotent; a second receipt is refused.
        ledger.committed(&id, [9; 32]).unwrap();
        assert_eq!(
            ledger.committed(&id, [8; 32]),
            Err(EffectError::AlreadyCommitted)
        );
        assert_eq!(ledger.intend(&x, ProviderContract::Lookup).unwrap(), id);
        assert_eq!(ledger.committed_count(), 1);

        // With the grant fully revoked nothing is disclosed.
        assert_eq!(
            ledger.recover(&x, CurrentGrant::default()).unwrap(),
            RecoveryAction::Refuse
        );
    }

    #[test]
    fn same_id_with_other_content_is_refused() {
        let mut ledger = EffectLedger::new();
        ledger
            .intend(&request(b"amount=5"), ProviderContract::Idempotent)
            .unwrap();
        let swapped = request(b"amount=500");
        assert_eq!(swapped.id(), request(b"amount=5").id());
        assert_eq!(
            ledger.intend(&swapped, ProviderContract::Idempotent),
            Err(EffectError::ContentMismatch)
        );
        assert_eq!(
            ledger.recover(&swapped, ALL),
            Err(EffectError::ContentMismatch)
        );
        let mut other = request(b"amount=5");
        other.principal = b"mallory".to_vec();
        assert_ne!(other.id(), request(b"amount=5").id());
    }

    #[test]
    fn unknown_acceptance_resends_only_under_a_safe_contract() {
        let mut ledger = EffectLedger::new();
        let idem = request(b"a");
        let id = ledger.intend(&idem, ProviderContract::Idempotent).unwrap();
        ledger.accepted(&id).unwrap();
        ledger.reply_lost(&id).unwrap();
        assert_eq!(ledger.recover(&idem, ALL).unwrap(), RecoveryAction::Resend);
        let read_only = CurrentGrant {
            may_send: false,
            may_read_receipt: true,
            may_see_audit: false,
        };
        assert_eq!(
            ledger.recover(&idem, read_only).unwrap(),
            RecoveryAction::Refuse
        );

        let mut lookup_ledger = EffectLedger::new();
        let lookup = request(b"b");
        let id = lookup_ledger
            .intend(&lookup, ProviderContract::Lookup)
            .unwrap();
        lookup_ledger.accepted(&id).unwrap();
        assert_eq!(
            lookup_ledger.recover(&lookup, ALL).unwrap(),
            RecoveryAction::Query
        );
        lookup_ledger.not_applied(&id).unwrap();
        assert_eq!(lookup_ledger.state(&id), Some(&EffectState::Intended));
    }

    #[test]
    fn non_idempotent_providers_report_uncertainty() {
        let mut ledger = EffectLedger::new();
        let x = request(b"c");
        let id = ledger.intend(&x, ProviderContract::None).unwrap();
        // Never sent: the first send is fine.
        assert_eq!(ledger.recover(&x, ALL).unwrap(), RecoveryAction::Resend);
        ledger.accepted(&id).unwrap();
        ledger.reply_lost(&id).unwrap();
        assert_eq!(ledger.state(&id), Some(&EffectState::Uncertain));
        assert_eq!(ledger.recover(&x, ALL).unwrap(), RecoveryAction::Uncertain);
        assert_eq!(
            ledger.recover(&x, CurrentGrant::default()).unwrap(),
            RecoveryAction::Refuse
        );
        // An authorized reconciliation that finds the receipt settles it.
        ledger.committed(&id, [1; 32]).unwrap();
        assert!(matches!(
            ledger.recover(&x, ALL).unwrap(),
            RecoveryAction::ReadReceipt {
                with_audit: true,
                ..
            }
        ));
    }

    fn channel_key() -> SigningKey {
        SigningKey::from_bytes(&[3; 32])
    }

    #[test]
    fn old_signed_announcements_never_supersede_newer_metadata() {
        let key = channel_key();
        let mut state = ChannelState::new("stable", key.verifying_key());
        let v1 = ChannelDecision::sign(&key, "stable", 1, [1; 32], None);
        let v2 = ChannelDecision::sign(&key, "stable", 2, [2; 32], None);
        state.apply(&v1, |_, _| true).unwrap();
        state.apply(&v2, |_, _| true).unwrap();
        assert_eq!(
            state.apply(&v1, |_, _| true),
            Err(ChannelError::NotNewer {
                offered: 1,
                accepted: 2
            })
        );
        assert_eq!(state.current(), Some(&[2; 32]));

        let resigned_old = ChannelDecision::sign(&key, "stable", 3, [1; 32], None);
        assert_eq!(
            state.apply(&resigned_old, |_, _| true),
            Err(ChannelError::BadRollback)
        );

        let stranger = SigningKey::from_bytes(&[4; 32]);
        let forged = ChannelDecision::sign(&stranger, "stable", 9, [9; 32], None);
        assert_eq!(
            state.apply(&forged, |_, _| true),
            Err(ChannelError::BadSignature)
        );
        let other = ChannelDecision::sign(&key, "beta", 9, [9; 32], None);
        assert_eq!(
            state.apply(&other, |_, _| true),
            Err(ChannelError::WrongChannel)
        );
        assert_eq!(state.version(), 2);
    }

    #[test]
    fn rollback_is_a_new_decision_naming_a_verified_digest_and_checkpoint() {
        let key = channel_key();
        let mut state = ChannelState::new("stable", key.verifying_key());
        state
            .apply(
                &ChannelDecision::sign(&key, "stable", 1, [1; 32], None),
                |_, _| true,
            )
            .unwrap();
        state
            .apply(
                &ChannelDecision::sign(&key, "stable", 2, [2; 32], None),
                |_, _| true,
            )
            .unwrap();

        let unknown = ChannelDecision::sign(&key, "stable", 3, [7; 32], Some([5; 32]));
        assert_eq!(
            state.apply(&unknown, |_, _| true),
            Err(ChannelError::BadRollback)
        );
        let rollback = ChannelDecision::sign(&key, "stable", 3, [1; 32], Some([5; 32]));
        assert_eq!(
            state.apply(&rollback, |_, checkpoint| checkpoint == &[6; 32]),
            Err(ChannelError::IncompatibleCheckpoint)
        );
        state
            .apply(&rollback, |digest, checkpoint| {
                digest == &[1; 32] && checkpoint == &[5; 32]
            })
            .unwrap();
        assert_eq!((state.version(), state.current()), (3, Some(&[1; 32])));

        // The superseded v2 announcement cannot undo the rollback.
        let v2 = ChannelDecision::sign(&key, "stable", 2, [2; 32], None);
        assert!(matches!(
            state.apply(&v2, |_, _| true),
            Err(ChannelError::NotNewer { .. })
        ));
    }
}
