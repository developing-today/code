//! Document-scoped group delivery. Construct a fresh delivery from the
//! authenticated group projection, grant frontier and clearance set at
//! join and on every send/receive. Keep this encryption session separate
//! from general group traffic. Membership controls travel independently
//! through the authenticated group log.
//!
//! Rebuild with group::history::replay using the complete verified feed.
//! AccessHistory::delivery computes the recipients and pinned record at
//! this frontier. At join require the caller's account-bound device and
//! exact roster. Rotate with DataScheme remove, then add_from_join for
//! additions. When multiple changes occur, wait for all verified controls
//! before delivering. Expiry and loss of clearance require rotation too.
//! A sensitive group requires explicit encryption. A missing, stale or
//! incompatible session is a hard refusal.
//!
//! An opaque relay checks Packet::decode and Packet::audit_at against
//! retained tips before storing exact bytes. Apply Delivery::open with
//! current authority before handing any frame to the editor. Persist new
//! tips only after normal ordered acceptance. Creation of plaintext
//! private-group checkpoints remains forbidden.
//!
//! The original signed operation header remains readable. A second author
//! signature binds the exact DCGKA ciphertext bundle to that header. An
//! opaque relay can audit both signatures and the claimed order. Only an
//! authorized endpoint decrypts, verifies the committed frame and passes
//! the original SignedBatch to GraphDocument for normal admission.

use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::frames::MAX_FRAME_BYTES;
use id_events::groups::{GroupView, Key, Projection, Role, Scheme};
use id_groups::encryption::{self, DeviceSets, Envelope, Received, Session as Cipher};
use id_store::collab_graph::{Batch, Session, SignedBatch};
use p2panda_core::{AnyHeader, Header};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{GroupAuthority, grant_id};

mod sign;
pub use sign::Position;

const DOMAIN: &str = "id.collab.dcgka/v1";
const MAX_PACKET: usize = 8 * MAX_FRAME_BYTES;
const MAX_MESSAGES: usize = 64;
const MAX_INDEX: u64 = (1 << 53) - 1;

/// A single authorization frontier. Account keys are the device keys in
/// this profile. A multi-device account must first resolve its device scope.
pub struct Delivery<'a> {
    opening: &'a Session,
    authority: &'a str,
    classification: &'a str,
    audience: GroupView,
}

impl super::history::AccessHistory {
    /// Resolve a fresh delivery from one independently verified document
    /// history. The grant set, role projection and signed commitment must
    /// come from the same replay.
    pub fn delivery<'a>(
        &'a self,
        opening: &'a Session,
        now: u64,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Delivery<'a>> {
        self.authority
            .delivery(&self.projection, opening, &self.current, now, cleared)
    }
}

impl GroupAuthority {
    /// Calculate the exact set allowed to receive new keys. Never pass a
    /// remote roster or clearance claim here. A private document defaults
    /// to DataScheme v1. Other classifications opt in by signed policy.
    fn delivery<'a>(
        &'a self,
        groups: &Projection,
        opening: &'a Session,
        authority: &'a str,
        now: u64,
        cleared: impl Fn(&Key, &str) -> bool,
    ) -> Result<Delivery<'a>> {
        let group = groups.group(&self.group).context("group unavailable")?;
        ensure!(
            group.is_active()
                && group.members == self.members
                && self.policy.as_ref() == Some(&group.policy)
                && opening.doc == self.doc
                && super::super::directory::graph(authority),
            "stale group or document"
        );
        let classification = self.descriptor.classification.as_str();
        let mut audience = group.clone();
        if classification == "private" && audience.policy.scheme.is_none() {
            audience.policy.scheme = Some(Scheme {
                name: encryption::DATASCHEME.to_owned(),
                version: encryption::SCHEME_V1,
            });
        }
        ensure!(
            classification != "sensitive" || audience.policy.scheme.is_some(),
            "sensitive documents require an explicit encryption scheme"
        );
        if audience.policy.scheme.is_some() {
            encryption::negotiate(&audience.policy)?;
        }
        audience
            .members
            .retain(|actor, role| *role >= Role::Read && cleared(actor, classification));
        for (id, record) in &self.records {
            let actor = record.grant.grantee_key;
            if !self.members.contains_key(&actor)
                && self.covers(record, now)
                && self.grants.is_live(&grant_id(*id), now)
                && cleared(&actor, classification)
            {
                audience.members.insert(actor, Role::Read);
            }
        }
        Ok(Delivery {
            opening,
            authority,
            classification,
            audience,
        })
    }
}

impl Delivery<'_> {
    /// Input to DataScheme create/add/remove only. Guests are recipients of
    /// this document, never members of the underlying group.
    #[must_use]
    pub const fn audience(&self) -> &GroupView {
        &self.audience
    }

    /// Whether the signed policy or the document classification requires DCGKA.
    #[must_use]
    pub const fn encrypted(&self) -> bool {
        self.audience.policy.scheme.is_some()
    }

    /// At join or after rekey, require the exact current account roster.
    /// Reject a stale epoch still containing even one removed reader.
    pub fn join(&self, account: &Key, cipher: Option<&Cipher>) -> Result<()> {
        ensure!(
            self.audience.members.contains_key(account),
            "document unavailable"
        );
        if self.encrypted() {
            let cipher = cipher.context("missing document keys")?;
            ensure!(
                cipher.local_device() == *account
                    && cipher.is_welcomed()
                    && cipher.epoch().is_some()
                    && cipher.members()? == DeviceSets::new().expand(&self.audience),
                "document key rotation required"
            );
        } else {
            ensure!(cipher.is_none(), "unexpected encryption session");
        }
        Ok(())
    }

    fn writer(&self, opening: &Session, batch: &Batch) -> Result<Key> {
        let key = author(batch)?;
        ensure!(
            opening == self.opening
                && batch.authority == self.authority
                && batch.classification == self.classification
                && self
                    .audience
                    .members
                    .get(&key)
                    .is_some_and(|r| *r >= Role::Write),
            "document edit denied"
        );
        Ok(key)
    }

    /// Encrypt the original PM bytes under the exact admitted audience.
    /// A key, policy or roster failure never falls through to clear delivery.
    pub fn protect(
        &self,
        signed: &SignedBatch,
        signer: &SigningKey,
        cipher: Option<&mut Cipher>,
    ) -> Result<Packet> {
        let (batch, _, _) = signed.decode()?;
        let actor = self.writer(self.opening, &batch)?;
        ensure!(signer.verifying_key().to_bytes() == actor, "wrong sender");
        check_header(&signed.header, self.opening, &batch)?;
        self.join(&actor, cipher.as_deref())?;
        let body = if let Some(cipher) = cipher {
            let messages = cipher.send(&signed.frame, &Default::default())?;
            let bytes = commitment(&signed.header, &messages)?;
            Body::Encrypted {
                messages,
                signature: signer.sign(&bytes).to_bytes().to_vec(),
            }
        } else {
            Body::Clear(signed.frame.clone())
        };
        let packet = Packet {
            opening: self.opening.clone(),
            batch,
            header: signed.header.clone(),
            body,
        };
        packet.audit(self.encrypted())?;
        Ok(packet)
    }

    /// Recheck audience and writer before processing the application
    /// message. Withheld or out-of-order data requires a new verified sync.
    pub fn open(
        &self,
        packet: &Packet,
        position: Position<'_>,
        reader: &Key,
        cipher: Option<&mut Cipher>,
    ) -> Result<SignedBatch> {
        self.join(reader, cipher.as_deref())?;
        let (opening, batch) = packet.audit_at(self.encrypted(), position)?;
        self.writer(opening, batch)?;
        let frame = match (&packet.body, cipher) {
            (Body::Encrypted { messages, .. }, Some(cipher)) => {
                let mut received = Vec::new();
                for message in messages {
                    received.extend(cipher.process(message)?);
                }
                self.join(reader, Some(cipher))?;
                let [Received::Plaintext(frame)] = received.as_slice() else {
                    anyhow::bail!("document body unavailable");
                };
                frame.clone()
            }
            (Body::Clear(frame), None) => frame.clone(),
            _ => anyhow::bail!("wrong body protection"),
        };
        let signed = SignedBatch {
            header: packet.header.clone(),
            frame,
        };
        ensure!(
            signed.decode()?.0 == *batch,
            "decrypted commitment mismatch"
        );
        Ok(signed)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Body {
    Clear(Vec<u8>),
    Encrypted {
        messages: Vec<Envelope>,
        signature: Vec<u8>,
    },
}

/// A bounded record for an opaque relay. Storage does not require keys.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Packet {
    opening: Session,
    batch: Batch,
    header: Vec<u8>,
    body: Body,
}

fn author(batch: &Batch) -> Result<Key> {
    let key = super::super::super::parse_note_hash(&batch.author).context("invalid author")?;
    Ok(*key.as_bytes())
}

fn commitment(header: &[u8], messages: &[Envelope]) -> Result<Vec<u8>> {
    ensure!(
        (1..=MAX_MESSAGES).contains(&messages.len()),
        "message count"
    );
    let bytes = rmp_serde::to_vec_named(&(DOMAIN, header, messages))?;
    ensure!(bytes.len() <= MAX_PACKET, "message size");
    Ok(bytes)
}

// Compare all signed metadata, including the two opening pins that are
// intentionally absent from the public Batch projection.
fn check_header(bytes: &[u8], opening: &Session, batch: &Batch) -> Result<()> {
    ensure!(bytes.len() <= MAX_FRAME_BYTES, "oversize header");
    let raw = AnyHeader::decode(bytes)?;
    ensure!(
        raw.encode() == bytes
            && raw.verifying_key.as_bytes() == &author(batch)?
            && raw.hash().to_hex() == batch.operation
            && u64::from(raw.seq_num) == batch.author_sequence
            && raw.backlink.map(|h| h.to_hex()) == batch.backlink
            && raw.payload_hash.context("missing commitment")?.to_hex() == batch.body_hash
            && u64::from(raw.payload_size) == batch.frame_bytes
            && (1..=1000).contains(&batch.steps)
            && batch.sequence <= MAX_INDEX
            && opening.initial_version <= MAX_INDEX
            && batch.base_version <= MAX_INDEX - batch.steps
            && batch.step_bytes >= batch.steps
            && batch.step_bytes < batch.frame_bytes
            && batch.frame_bytes <= u64::try_from(MAX_FRAME_BYTES)?
            && matches!(
                batch.classification.as_str(),
                "public" | "internal" | "private" | "sensitive"
            )
            && super::super::directory::graph(&batch.doc)
            && super::super::directory::graph(&batch.authority)
            && super::super::directory::hash(&opening.initial_head)
            && super::super::directory::hash(&opening.host)
            && (1..=512).contains(&opening.session.len())
            && (batch.sequence == 0) == batch.previous_batch.is_none()
            && batch
                .previous_batch
                .as_deref()
                .is_none_or(super::super::directory::hash)
            && (batch.author_sequence == 0) == batch.backlink.is_none()
            && (batch.sequence != 0 || batch.base_version == opening.initial_version)
            && batch.doc == opening.doc
            && batch.session == opening.session
            && batch.host == opening.host
            && batch.schema == "id.collab.steps/v1"
            && batch.encoding == "msgpack",
        "incorrect signed projection"
    );
    let extension = Header::<Value>::try_from(raw)?.extensions;
    let mut fields = serde_json::to_value(batch)?;
    let map = fields.as_object_mut().context("missing fields")?;
    for field in [
        "author",
        "authorSequence",
        "backlink",
        "operation",
        "bodyHash",
        "frameBytes",
    ] {
        map.remove(field);
    }
    map.insert("initialHead".into(), opening.initial_head.clone().into());
    map.insert("initialVersion".into(), opening.initial_version.into());
    ensure!(extension == fields, "incorrect header claims");
    Ok(())
}

impl Packet {
    /// Check the original author's header and binding to the ciphertext.
    /// This does not validate plaintext, group membership or log continuity.
    pub fn audit(&self, require_encryption: bool) -> Result<(&Session, &Batch)> {
        check_header(&self.header, &self.opening, &self.batch)?;
        match &self.body {
            Body::Encrypted {
                messages,
                signature,
            } => {
                let actor = author(&self.batch)?;
                let bytes = commitment(&self.header, messages)?;
                VerifyingKey::from_bytes(&actor)?
                    .verify_strict(&bytes, &Signature::from_slice(signature)?)?;
                ensure!(
                    Envelope::application_bundle(messages, &actor),
                    "invalid document bundle"
                );
            }
            Body::Clear(frame) => {
                ensure!(
                    !require_encryption
                        && matches!(self.batch.classification.as_str(), "public" | "internal"),
                    "plaintext denied"
                );
                let signed = SignedBatch {
                    header: self.header.clone(),
                    frame: frame.clone(),
                };
                ensure!(signed.decode()?.0 == self.batch, "invalid clear body");
            }
        }
        Ok((&self.opening, &self.batch))
    }

    /// Encode one verified, bounded opaque relay record.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let bytes = rmp_serde::to_vec_named(self)?;
        ensure!(bytes.len() <= MAX_PACKET, "oversize packet");
        Ok(bytes)
    }

    /// Recheck signatures before returning a stored or received record.
    pub fn decode(bytes: &[u8], require_encryption: bool) -> Result<Self> {
        ensure!(bytes.len() <= MAX_PACKET, "oversize packet");
        let packet: Self = rmp_serde::from_slice(bytes)?;
        ensure!(packet.encode()? == bytes, "noncanonical packet");
        packet.audit(require_encryption)?;
        Ok(packet)
    }
}

#[cfg(test)]
mod tests;
