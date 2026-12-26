//! Friend envelopes: a request or acceptance, signed by its sender's
//! account key (moved out of the facade's `directory` module in step 3c of
//! the crate split, #4406). The directory's acceptance policy (time-to-live,
//! pending-request caps) stays with the directory; this is the wire type
//! and its signature.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
};
use id_core::signed_envelope::{Envelope as SignedEnvelope, EnvelopeError};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, PipelineOutcome, QueuedOperation, Reauthorizer,
};
use rand::RngExt as _;
use serde::{Deserialize, Serialize};

use crate::hex::{hex_encode, hex_to_array};

/// What a friend envelope says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeKind {
    /// A request to become friends.
    FriendRequest,
    /// Acceptance of a request.
    FriendAccept,
}

/// A friend request or acceptance, signed by its sender's account key. Anyone
/// holding it can check the signature without asking the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    /// What the envelope says.
    pub kind: EnvelopeKind,
    /// The sender's account ID.
    pub from: String,
    /// The recipient's account ID.
    pub to: String,
    /// The world ID of the server the envelope is for.
    pub audience: String,
    /// A random ID unique to this envelope. A request's ID names the request.
    pub id: String,
    /// For an acceptance, the ID of the request it accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    /// When it was made, in Unix milliseconds.
    pub at: u64,
    /// Hex Ed25519 signature over the canonical body.
    pub signature: String,
}

/// The canonical envelope body the signature covers.
#[derive(Debug, Serialize)]
pub struct SignedBody<'a> {
    kind: EnvelopeKind,
    from: &'a str,
    to: &'a str,
    audience: &'a str,
    id: &'a str,
    request: Option<&'a str>,
    at: u64,
}

impl Envelope {
    /// The canonical body the signature covers.
    pub fn body(&self) -> SignedBody<'_> {
        SignedBody {
            kind: self.kind,
            from: &self.from,
            to: &self.to,
            audience: &self.audience,
            id: &self.id,
            request: self.request.as_deref(),
            at: self.at,
        }
    }

    /// Sign an envelope with `key`, giving it a fresh random ID.
    ///
    /// `from` must name `key`: [`Envelope::verify`] checks the signature
    /// against the key that `from` spells, so an envelope signed by any
    /// other key could never verify anywhere. That mismatch is refused
    /// here, at sign time, rather than discovered at every receiver
    /// (#8843).
    ///
    /// # Errors
    ///
    /// Fails if `from` is not the hex of `key`'s verifying key, or if the
    /// canonical body does not encode.
    pub fn signed(
        key: &SigningKey,
        kind: EnvelopeKind,
        from: &str,
        to: &str,
        audience: &str,
        request: Option<&str>,
        at: u64,
    ) -> Result<Self> {
        // Mirror the receipt rule exactly: `verify` decodes `from` as a
        // 32-byte key, so compare the decoded bytes, not the spelling.
        let named = hex_to_array::<32>(from);
        if named != Some(key.verifying_key().to_bytes()) {
            bail!(
                "envelope sender `{from}` is not the signing key's account ID: \
                 an envelope verifies only against the key its sender names"
            );
        }
        let mut nonce = [0_u8; 16];
        rand::rng().fill(&mut nonce);
        let mut envelope = Self {
            kind,
            from: from.to_owned(),
            to: to.to_owned(),
            audience: audience.to_owned(),
            id: hex_encode(&nonce),
            request: request.map(str::to_owned),
            at,
            signature: String::new(),
        };
        let signature = key.sign(&serde_json::to_vec(&envelope.body())?);
        envelope.signature = hex_encode(&signature.to_bytes());
        Ok(envelope)
    }

    /// Check the signature against the sender's account key.
    ///
    /// # Errors
    ///
    /// Fails if the sender is not a key, the signature is malformed, or it
    /// does not match the body.
    pub fn verify(&self) -> Result<()> {
        let key = VerifyingKey::from_bytes(
            &hex_to_array::<32>(&self.from).context("malformed envelope sender")?,
        )
        .context("envelope sender is not a key")?;
        let signature = Signature::from_bytes(
            &hex_to_array::<64>(&self.signature).context("malformed envelope signature")?,
        );
        let body = serde_json::to_vec(&self.body())?;
        key.verify_strict(&body, &signature)
            .context("envelope signature does not verify")
    }
}

/// Signing domain of the friend-envelope admission carrier (P-ING-01,
/// issue #10192): the payload is the UTF-8 JSON encoding of a friend
/// [`Envelope`].
pub const FRIEND_ENVELOPE_DOMAIN: &str = "id/friend-envelope";

/// Friend-envelope ingress routed through the fixed admission pipeline
/// (P-ING-01, issue #10192).
///
/// The carrier gate checks domain separation, JSON decode of the friend
/// [`Envelope`], equality between the outer carrier signer key and the
/// friend envelope's `from` account key, and inner [`Envelope::verify`]
/// before any prepare hook runs or any replay-ledger entry is recorded.
pub struct FriendEnvelopeAdmission {
    pipeline: AdmissionPipeline,
}

impl fmt::Debug for FriendEnvelopeAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FriendEnvelopeAdmission")
            .finish_non_exhaustive()
    }
}

impl FriendEnvelopeAdmission {
    /// Builds an admission adapter over a ready pipeline whose gate
    /// policy admits [`FRIEND_ENVELOPE_DOMAIN`].
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline) -> Self {
        Self { pipeline }
    }

    /// Builds a durable adapter persisting its operation ledger at
    /// `dir/admission-ledger` and outbox journal at `dir/admission-outbox`.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline)
    }

    /// The underlying pipeline, for hook registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits one friend-envelope carrier through the fixed pipeline
    /// and invokes `commit` only after carrier, envelope, replay,
    /// prepare-hook, and reauthorization checks all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`LifecycleRejection`] naming the stage that refused.
    pub fn admit<T>(
        &self,
        operation_id: OperationId,
        carrier: &SignedEnvelope,
        context: &AdmissionContext,
        commit: impl FnOnce(&Envelope) -> Result<T, String>,
    ) -> Result<FriendEnvelopeAdmissionOutcome<T>, LifecycleRejection> {
        let friend_env = check_friend_carrier(carrier)?;
        let mut slot: Option<T> = None;
        let outcome = self
            .pipeline
            .run(operation_id, carrier, context, |_commit| {
                let committed = commit(&friend_env)?;
                slot = Some(committed);
                Ok(())
            })?;
        match outcome {
            PipelineOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
            } => match slot {
                Some(result) => Ok(FriendEnvelopeAdmissionOutcome::Committed {
                    receipt,
                    annotations,
                    pending_outbox,
                    follow_ups,
                    policy_epoch,
                    envelope: friend_env,
                    result,
                }),
                None => Err(LifecycleRejection::CommitFailed {
                    problem: "the commit step did not record its friend-envelope outcome"
                        .to_owned(),
                }),
            },
            PipelineOutcome::AlreadyCommitted { receipt } => {
                Ok(FriendEnvelopeAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// Outcome of one pipeline-backed friend-envelope admission.
#[derive(Debug)]
pub enum FriendEnvelopeAdmissionOutcome<T> {
    /// The operation committed in this run.
    Committed {
        /// The fixed-gate receipt.
        receipt: AdmissionReceipt,
        /// Prepare-phase annotations in deterministic hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending retry.
        pending_outbox: Vec<HookId>,
        /// Follow-up operations requested by hooks during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
        /// The verified inner friend envelope.
        envelope: Envelope,
        /// The caller's commit-step result.
        result: T,
    },
    /// The operation was already committed earlier; no hook or commit ran.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

fn check_friend_carrier(carrier: &SignedEnvelope) -> Result<Envelope, LifecycleRejection> {
    if carrier.body.domain != FRIEND_ENVELOPE_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the friend-envelope carrier domain",
            },
        )));
    }
    let friend_env: Envelope = serde_json::from_slice(&carrier.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable friend envelope JSON payload",
        }))
    })?;
    if hex_to_array::<32>(&friend_env.from) != Some(carrier.body.key) {
        return Err(LifecycleRejection::Gate(
            AdmissionRejection::SignerBinding {
                signer_id: carrier.body.signer_id.clone(),
                problem: "the carrier signer does not match the friend envelope sender",
            },
        ));
    }
    friend_env
        .verify()
        .map_err(|_| LifecycleRejection::Gate(AdmissionRejection::BadSignature))?;
    Ok(friend_env)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn account_id(key: &SigningKey) -> String {
        hex_encode(&key.verifying_key().to_bytes())
    }

    #[test]
    fn an_envelope_from_its_own_key_signs_and_verifies() {
        let key = SigningKey::from_bytes(&[1; 32]);
        let to = account_id(&SigningKey::from_bytes(&[2; 32]));
        let envelope = Envelope::signed(
            &key,
            EnvelopeKind::FriendRequest,
            &account_id(&key),
            &to,
            "home",
            None,
            1,
        )
        .unwrap();
        assert!(envelope.verify().is_ok());
    }

    #[test]
    fn a_sender_that_is_not_the_signing_key_is_refused_at_sign_time() {
        let key = SigningKey::from_bytes(&[1; 32]);
        let other = account_id(&SigningKey::from_bytes(&[2; 32]));
        for from in [other.as_str(), "not-hex", ""] {
            let err = Envelope::signed(
                &key,
                EnvelopeKind::FriendAccept,
                from,
                &other,
                "home",
                None,
                1,
            )
            .unwrap_err();
            assert!(
                err.to_string()
                    .contains("is not the signing key's account ID"),
                "{err}"
            );
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn envelope_rejects_unknown_fields() {
        let env = Envelope {
            kind: EnvelopeKind::FriendRequest,
            from: "aa".repeat(32),
            to: "bb".repeat(32),
            audience: "world-1".to_owned(),
            id: "cc".repeat(16),
            request: None,
            at: 1_700_000_000_000,
            signature: "dd".repeat(64),
        };
        let mut value = serde_json::to_value(&env).unwrap();
        let round_tripped: Envelope = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(round_tripped, env);

        value
            .as_object_mut()
            .unwrap()
            .insert("unsigned_scope".to_owned(), serde_json::json!("admin"));
        let err = serde_json::from_value::<Envelope>(value).unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn envelope_kind_rejects_unknown_variant() {
        let encoded = serde_json::to_string(&EnvelopeKind::FriendAccept).unwrap();
        assert_eq!(encoded, r#""friend_accept""#);
        let decoded: EnvelopeKind = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, EnvelopeKind::FriendAccept);

        let err = serde_json::from_str::<EnvelopeKind>(r#""friend_escalate""#).unwrap_err();
        assert!(err.to_string().contains("unknown variant"));
    }
}
