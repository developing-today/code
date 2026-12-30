//! `CanonicalEnvelopeV1` (ID-ENV/1): the wire-invariant signed envelope
//! carried in the payload of a #5808 frame (first slice of #21548).
//!
//! Design: the Track E audit,
//! `doc/2026-12-02T19-30-00Z_research_track-e-protocols-transports-audit/README.md`
//! §2.3, Layer 3. The envelope's meaning is fixed by its own
//! deterministic postcard bytes, so every carrier that delivers the same
//! bytes gets the same verdict (Theorem 1). This slice implements:
//!
//! - **Exact, canonical bytes.** [`CanonicalEnvelopeV1::decode`] consumes
//!   every byte and refuses any spelling but the one
//!   [`CanonicalEnvelopeV1::encode`] writes.
//! - **The signature.** Ed25519 over
//!   `BLAKE3(b"id.env.v1\0" || postcard(fields))`, where `fields` is
//!   every field but the signature, checked against `issuer` with
//!   `verify_strict`.
//! - **The signed reply route.** The return path travels outside the
//!   envelope, in the frame's TLV `0x0010` ([`ReplyRouteV1`]), so a
//!   carrier can read it without opening the payload. The envelope
//!   commits to it through `reply_route_hash`, and
//!   [`bind_reply_route`] refuses a frame whose route was added,
//!   dropped or changed in transit (Theorem 2, anti-reflection).
//! - **The capability chain.** [`CapabilityChainV1`] is a root grant and
//!   ordered delegation links, each signed by its delegator, each
//!   narrowing scope and expiry (Theorem 2, monotonic attenuation).
//! - **The `min_carrier` floor.** A carrier below the floor a route
//!   or a receiver declares is refused, fail-closed
//!   ([`check_reply_route_floor`], [`check_carrier_floor`]): the reply
//!   route's adapter must reach the route's own signed
//!   `min_security_tier` in the carrier registry
//!   ([`crate::wire_frame::carrier::security_tier_of`]), checked when
//!   a frame is built and again when it is opened. An adapter the
//!   registry does not know cannot be shown to meet any floor, so it
//!   is refused rather than waved through.
//! - **Receipt-time admission.** [`Admission::admit`] checks the
//!   validity window and the revocation of every capability in the
//!   chain at the moment of receipt (Theorem 3), then the replay nonce
//!   and envelope ID (Theorem 4): a redelivery is
//!   [`Admitted::Duplicate`], a different envelope under a used ID is a
//!   conflict.
//!
//! Golden vectors and cross-carrier parity are pinned in
//! `tests/id_env_v1.rs`. [`CanonicalIngress::receive`] is the shared
//! carrier boundary: network adapters hand it one carrier unit and it
//! unwraps, verifies, buffers journal gaps and performs receipt-time
//! admission before returning an outcome. [`TransportIngress`] is the
//! per-transport wiring of that boundary: a live transport builds one
//! for its carrier, hands every received unit to
//! [`TransportIngress::receive_callback`], and the admitted envelopes
//! are routed, in admission order, to the transport's
//! [`IngressConsumer`].

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::de::{self, SeqAccess, Visitor};
use serde::ser::SerializeTuple as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

use crate::wire_frame::carrier;
use crate::wire_frame::{FrameError, FrameV1};

/// The semantic envelope version this module reads and writes.
pub const ENV_VERSION: u16 = 1;

/// The frame TLV type that carries a [`ReplyRouteV1`].
pub const EXT_REPLY_ROUTE: u16 = 0x0010;

/// Domain prefix of the envelope signature digest.
pub const SIGNATURE_DOMAIN: &[u8] = b"id.env.v1\0";
/// Domain prefix of `reply_route_hash`.
pub const REPLY_ROUTE_DOMAIN: &[u8] = b"id.env.v1/reply-route\0";
/// Domain prefix of a delegation link's signature digest.
pub const DELEGATION_DOMAIN: &[u8] = b"id.env.v1/delegation\0";
/// Domain prefix of a root capability's ID.
pub const ROOT_CAP_DOMAIN: &[u8] = b"id.env.v1/root-cap\0";
/// Domain prefix of a delegation link's capability ID.
pub const LINK_CAP_DOMAIN: &[u8] = b"id.env.v1/link-cap\0";

/// Recent envelope IDs remembered per `(issuer, audience)` for
/// duplicate detection.
pub const RECENT_IDS: usize = 64;

/// A 64-byte Ed25519 signature carried as 64 raw bytes (postcard writes
/// a fixed tuple with no length prefix).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sig64(pub [u8; 64]);

impl fmt::Debug for Sig64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sig64({})", crate::hex::hex_encode(&self.0))
    }
}

impl Serialize for Sig64 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut tuple = serializer.serialize_tuple(64)?;
        for byte in &self.0 {
            tuple.serialize_element(byte)?;
        }
        tuple.end()
    }
}

impl<'de> Deserialize<'de> for Sig64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Raw;
        impl<'de> Visitor<'de> for Raw {
            type Value = Sig64;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("64 signature bytes")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Sig64, A::Error> {
                let mut out = [0_u8; 64];
                for (index, slot) in out.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(index, &self))?;
                }
                Ok(Sig64(out))
            }
        }
        deserializer.deserialize_tuple(64, Raw)
    }
}

/// Who an envelope is for; prevents replay into another world, node or
/// graph namespace.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudienceV1 {
    /// A world, by its 32-byte ID.
    World([u8; 32]),
    /// A node, by its endpoint key.
    Node([u8; 32]),
    /// A graph namespace, by name.
    GraphNamespace(String),
}

/// Where the response to an envelope goes. Carried in frame TLV
/// [`EXT_REPLY_ROUTE`] and committed to by `reply_route_hash`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyRouteV1 {
    /// The adapter that delivers the reply (for example `https-sse`).
    pub adapter: String,
    /// The adapter's opaque target address.
    pub address: Vec<u8>,
    /// The minimum carrier security tier the sender expects on the
    /// return path.
    pub min_security_tier: u8,
    /// A response correlation token (MQTT v5 `Correlation Data`).
    pub correlation: Option<Vec<u8>>,
}

impl ReplyRouteV1 {
    /// The route's canonical bytes, as carried in TLV `0x0010`.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn encode(&self) -> Result<Vec<u8>, EnvelopeError> {
        postcard::to_allocvec(self).map_err(|err| EnvelopeError::Malformed(err.to_string()))
    }

    /// The exact, canonical decode of a TLV value.
    ///
    /// # Errors
    ///
    /// Trailing bytes, truncation or a non-canonical spelling.
    pub fn decode(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        exact::<Self>(bytes, |route: &Self| route.encode())
    }

    /// `reply_route_hash`: BLAKE3 over the domain and the route bytes.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn hash(&self) -> Result<[u8; 32], EnvelopeError> {
        Ok(route_hash_of(&self.encode()?))
    }
}

fn route_hash_of(route_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(REPLY_ROUTE_DOMAIN);
    hasher.update(route_bytes);
    *hasher.finalize().as_bytes()
}

/// One delegation link: `delegator` grants `delegate` the `scope` until
/// `expires_at_ms`, signed by the delegator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelegationLinkV1 {
    /// The key granting the capability.
    pub delegator: [u8; 32],
    /// The key receiving it.
    pub delegate: [u8; 32],
    /// Ability names, sorted and unique.
    pub scope: Vec<String>,
    /// Expiry in Unix milliseconds, 0 for unbounded.
    pub expires_at_ms: u64,
    /// The delegator's signature over [`delegation_digest`].
    pub signature: Sig64,
}

/// A root grant and its ordered delegation links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityChainV1 {
    /// The authority the chain starts from.
    pub root_issuer: [u8; 32],
    /// The root grant's abilities, sorted and unique.
    pub root_scope: Vec<String>,
    /// The root grant's expiry, 0 for unbounded.
    pub root_expires_at_ms: u64,
    /// Delegations in order; the last delegate (or the root issuer when
    /// there are none) is the envelope's issuer.
    pub links: Vec<DelegationLinkV1>,
}

#[derive(Serialize)]
#[allow(clippy::struct_field_names)] // the names say which grant each field is
struct RootGrant<'a> {
    root_issuer: &'a [u8; 32],
    root_scope: &'a [String],
    root_expires_at_ms: u64,
}

#[derive(Serialize)]
struct LinkGrant<'a> {
    root_cap: &'a [u8; 32],
    index: u32,
    delegator: &'a [u8; 32],
    delegate: &'a [u8; 32],
    scope: &'a [String],
    expires_at_ms: u64,
}

fn digest(domain: &[u8], value: &impl Serialize) -> Result<[u8; 32], EnvelopeError> {
    let bytes =
        postcard::to_allocvec(value).map_err(|err| EnvelopeError::Malformed(err.to_string()))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(&bytes);
    Ok(*hasher.finalize().as_bytes())
}

impl CapabilityChainV1 {
    /// The root capability's ID.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn root_cap_id(&self) -> Result<[u8; 32], EnvelopeError> {
        digest(
            ROOT_CAP_DOMAIN,
            &RootGrant {
                root_issuer: &self.root_issuer,
                root_scope: &self.root_scope,
                root_expires_at_ms: self.root_expires_at_ms,
            },
        )
    }

    /// Every capability ID in the chain: the root, then each link.
    /// Receipt-time revocation checks all of them.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn cap_ids(&self) -> Result<Vec<[u8; 32]>, EnvelopeError> {
        let mut ids = Vec::with_capacity(self.links.len() + 1);
        ids.push(self.root_cap_id()?);
        for link in &self.links {
            ids.push(digest(LINK_CAP_DOMAIN, link)?);
        }
        Ok(ids)
    }

    /// Signs and appends a link delegating from the chain's current
    /// holder to `delegate`.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::Chain`] when `key` is not the current holder.
    pub fn delegate(
        &mut self,
        key: &SigningKey,
        delegate: [u8; 32],
        scope: Vec<String>,
        expires_at_ms: u64,
    ) -> Result<(), EnvelopeError> {
        let delegator = key.verifying_key().to_bytes();
        if delegator != self.holder() {
            return Err(EnvelopeError::Chain(
                "signer is not the chain's holder".to_owned(),
            ));
        }
        let index = u32::try_from(self.links.len())
            .map_err(|err| EnvelopeError::Chain(format!("chain too long: {err}")))?;
        let message = delegation_digest(
            &self.root_cap_id()?,
            index,
            &delegator,
            &delegate,
            &scope,
            expires_at_ms,
        )?;
        self.links.push(DelegationLinkV1 {
            delegator,
            delegate,
            scope,
            expires_at_ms,
            signature: Sig64(key.sign(&message).to_bytes()),
        });
        Ok(())
    }

    /// The key that holds the chain's final grant.
    #[must_use]
    pub fn holder(&self) -> [u8; 32] {
        self.links
            .last()
            .map_or(self.root_issuer, |link| link.delegate)
    }

    /// The final grant's scope.
    #[must_use]
    pub fn effective_scope(&self) -> &[String] {
        self.links
            .last()
            .map_or(&self.root_scope, |link| &link.scope)
    }

    /// Checks every link: continuity, signature, and attenuation of
    /// scope and expiry.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::Chain`] naming the first failing link.
    pub fn verify(&self) -> Result<(), EnvelopeError> {
        canonical_scope(&self.root_scope)?;
        let root_cap = self.root_cap_id()?;
        let mut holder = self.root_issuer;
        let mut scope: &[String] = &self.root_scope;
        let mut expiry = effective_expiry(self.root_expires_at_ms);
        for (index, link) in self.links.iter().enumerate() {
            let fail = |why: &str| EnvelopeError::Chain(format!("link {index}: {why}"));
            if link.delegator != holder {
                return Err(fail("delegator is not the previous holder"));
            }
            canonical_scope(&link.scope)?;
            if !link
                .scope
                .iter()
                .all(|ability| scope.binary_search(ability).is_ok())
            {
                return Err(fail("scope widens its parent"));
            }
            if effective_expiry(link.expires_at_ms) > expiry {
                return Err(fail("expiry outlives its parent"));
            }
            let index_u32 = u32::try_from(index)
                .ok()
                .ok_or_else(|| fail("chain too long"))?;
            let message = delegation_digest(
                &root_cap,
                index_u32,
                &link.delegator,
                &link.delegate,
                &link.scope,
                link.expires_at_ms,
            )?;
            let key = VerifyingKey::from_bytes(&link.delegator)
                .ok()
                .ok_or_else(|| fail("delegator is not an Ed25519 key"))?;
            key.verify_strict(&message, &Signature::from_bytes(&link.signature.0))
                .ok()
                .ok_or_else(|| fail("bad signature"))?;
            holder = link.delegate;
            scope = &link.scope;
            expiry = effective_expiry(link.expires_at_ms);
        }
        Ok(())
    }

    fn earliest_expiry(&self) -> u64 {
        self.links
            .iter()
            .map(|link| effective_expiry(link.expires_at_ms))
            .fold(effective_expiry(self.root_expires_at_ms), u64::min)
    }
}

/// The digest a delegation link's delegator signs.
///
/// # Errors
///
/// Only if serialization fails.
pub fn delegation_digest(
    root_cap: &[u8; 32],
    index: u32,
    delegator: &[u8; 32],
    delegate: &[u8; 32],
    scope: &[String],
    expires_at_ms: u64,
) -> Result<[u8; 32], EnvelopeError> {
    digest(
        DELEGATION_DOMAIN,
        &LinkGrant {
            root_cap,
            index,
            delegator,
            delegate,
            scope,
            expires_at_ms,
        },
    )
}

fn canonical_scope(scope: &[String]) -> Result<(), EnvelopeError> {
    if scope.windows(2).all(|pair| pair[0] < pair[1]) {
        Ok(())
    } else {
        Err(EnvelopeError::Chain(
            "scope is not sorted and unique".to_owned(),
        ))
    }
}

const fn effective_expiry(expires_at_ms: u64) -> u64 {
    if expires_at_ms == 0 {
        u64::MAX
    } else {
        expires_at_ms
    }
}

/// The append-only semantic discriminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyKindV1 {
    /// 0: a world action.
    WorldAction,
    /// 1: a journal append.
    JournalAppend,
    /// 2: a capability delegation.
    CapDelegate,
    /// 3: a capability revocation.
    CapRevoke,
    /// 4: a sync range request.
    SyncRange,
    /// 5: a receipt acknowledgement.
    ReceiptAck,
}

/// A Track B journal position: the entry's chain, predecessor and
/// sequence. Receipt admission treats sequence zero with an all-zero
/// `prev_hash` as the genesis link; later entries increment by one and
/// hash the prior canonical envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalLinkV1 {
    /// The journal's start ID.
    pub start_id: [u8; 32],
    /// BLAKE3 of the previous entry.
    pub prev_hash: [u8; 32],
    /// This entry's sequence.
    pub seq: u64,
}

/// The envelope body bytes, inline or by content address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PayloadV1 {
    /// The exact action or entry bytes.
    Inline(Vec<u8>),
    /// A content-addressed blob too large for the carrier.
    BlobRef {
        /// BLAKE3 of the blob.
        blake3: [u8; 32],
        /// Its length in bytes.
        len: u64,
    },
}

/// Every envelope field the signature covers, in wire order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvelopeFieldsV1 {
    /// Semantic version, [`ENV_VERSION`].
    pub env_version: u16,
    /// Random unique ID; the dedup and replay key.
    pub envelope_id: [u8; 16],
    /// The signer's Ed25519 key.
    pub issuer: [u8; 32],
    /// Who the envelope is for.
    pub audience: AudienceV1,
    /// The commitment to the frame's TLV `0x0010` reply route.
    pub reply_route_hash: Option<[u8; 32]>,
    /// The authority the issuer acts under.
    pub capability_proof: CapabilityChainV1,
    /// What the payload is.
    pub body_kind: BodyKindV1,
    /// The Track B journal position, if any.
    pub journal_link: Option<JournalLinkV1>,
    /// Not valid before (Unix ms), 0 for no floor.
    pub not_before_ms: u64,
    /// Not valid after (Unix ms), 0 for unbounded.
    pub expires_at_ms: u64,
    /// Monotonic per `(issuer, audience)`, or 0 when `journal_link`
    /// orders the envelope.
    pub replay_nonce: u64,
    /// The body.
    pub payload: PayloadV1,
}

/// A signed ID-ENV/1 envelope. Its bytes are `postcard(fields)` followed
/// by the 64 signature bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanonicalEnvelopeV1 {
    /// The signed fields.
    pub fields: EnvelopeFieldsV1,
    /// Ed25519 over [`EnvelopeFieldsV1::signing_digest`].
    pub signature: Sig64,
}

/// Why an envelope was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EnvelopeError {
    /// The bytes are not one exact, canonical envelope.
    #[error("malformed envelope: {0}")]
    Malformed(String),
    /// The version is not [`ENV_VERSION`].
    #[error("unsupported envelope version {0}")]
    UnsupportedVersion(u16),
    /// The issuer key or signature does not verify.
    #[error("bad envelope signature")]
    BadSignature,
    /// The capability chain is broken, widening, or not held by the
    /// issuer.
    #[error("capability chain: {0}")]
    Chain(String),
    /// The frame's reply route does not match the signed commitment.
    #[error("reply route: {0}")]
    ReplyRoute(String),
    /// The frame around the envelope is refused.
    #[error(transparent)]
    Frame(#[from] FrameError),
    /// A carrier or reply-route adapter is not in the carrier
    /// registry, so no tier can be checked against a floor for it.
    #[error("carrier {0} is not in the carrier registry")]
    UnknownCarrier(String),
    /// A carrier's tier is below the declared `min_carrier` floor.
    #[error("carrier {carrier} (tier {tier}) is below the floor tier {required}")]
    CarrierDowngrade {
        /// The carrier or adapter that was refused.
        carrier: String,
        /// Its registry tier.
        tier: u8,
        /// The floor it had to reach.
        required: u8,
    },
}

/// The tier a carrier must reach is compared on the registry scale
/// (0 = plaintext, 1 = signed offline, 2 = TLS/TOFU, 3 = E2E). An
/// end-to-end encrypted payload (frame flag [`crate::wire_frame::FLAG_ENCRYPTED`])
/// raises the *effective confidentiality* tier to 3 whatever carries
/// it, per the Track E audit §2.3 rule 2; the carrier's own tier
/// still governs metadata exposure, so the registry tier is what is
/// reported in a refusal.
///
/// # Errors
///
/// [`EnvelopeError::UnknownCarrier`] for a carrier the registry does
/// not know, [`EnvelopeError::CarrierDowngrade`] when the effective
/// tier is below `min_security_tier`. Returns the effective tier.
pub fn check_carrier_floor(
    carrier_name: &str,
    min_security_tier: u8,
    payload_encrypted: bool,
) -> Result<u8, EnvelopeError> {
    let tier = carrier::security_tier_of(carrier_name)
        .ok_or_else(|| EnvelopeError::UnknownCarrier(carrier_name.to_owned()))?;
    let effective = if payload_encrypted { tier.max(3) } else { tier };
    if effective < min_security_tier {
        return Err(EnvelopeError::CarrierDowngrade {
            carrier: carrier_name.to_owned(),
            tier,
            required: min_security_tier,
        });
    }
    Ok(effective)
}

/// Checks a reply route's adapter against the floor the route itself
/// signed (`min_security_tier`). The route carries no payload of its
/// own yet, so no encryption exception applies to it.
///
/// # Errors
///
/// [`EnvelopeError::UnknownCarrier`] or
/// [`EnvelopeError::CarrierDowngrade`], as in [`check_carrier_floor`].
pub fn check_reply_route_floor(route: &ReplyRouteV1) -> Result<(), EnvelopeError> {
    check_carrier_floor(&route.adapter, route.min_security_tier, false)?;
    Ok(())
}

fn exact<T: Serialize + for<'de> Deserialize<'de>>(
    bytes: &[u8],
    encode: impl Fn(&T) -> Result<Vec<u8>, EnvelopeError>,
) -> Result<T, EnvelopeError> {
    let (value, rest) = postcard::take_from_bytes::<T>(bytes)
        .map_err(|err| EnvelopeError::Malformed(err.to_string()))?;
    if !rest.is_empty() {
        return Err(EnvelopeError::Malformed(format!(
            "{} trailing bytes",
            rest.len()
        )));
    }
    if encode(&value)? != bytes {
        return Err(EnvelopeError::Malformed(
            "not the canonical encoding".to_owned(),
        ));
    }
    Ok(value)
}

impl EnvelopeFieldsV1 {
    /// The 32-byte digest the issuer signs.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn signing_digest(&self) -> Result<[u8; 32], EnvelopeError> {
        digest(SIGNATURE_DOMAIN, self)
    }

    /// Signs the fields with the issuer's key.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::BadSignature`] when `key` is not `issuer`.
    pub fn sign(self, key: &SigningKey) -> Result<CanonicalEnvelopeV1, EnvelopeError> {
        if key.verifying_key().to_bytes() != self.issuer {
            return Err(EnvelopeError::BadSignature);
        }
        let signature = Sig64(key.sign(&self.signing_digest()?).to_bytes());
        Ok(CanonicalEnvelopeV1 {
            fields: self,
            signature,
        })
    }
}

impl CanonicalEnvelopeV1 {
    /// The envelope's one canonical encoding.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn encode(&self) -> Result<Vec<u8>, EnvelopeError> {
        postcard::to_allocvec(self).map_err(|err| EnvelopeError::Malformed(err.to_string()))
    }

    /// The exact, canonical decode. Structure only; call
    /// [`Self::verify`] before trusting any field.
    ///
    /// # Errors
    ///
    /// Trailing bytes, truncation, or a non-canonical spelling.
    pub fn decode(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        exact::<Self>(bytes, Self::encode)
    }

    /// BLAKE3 of the envelope's canonical bytes; distinguishes two
    /// different envelopes that reuse one `envelope_id`.
    ///
    /// # Errors
    ///
    /// Only if serialization fails.
    pub fn content_hash(&self) -> Result<[u8; 32], EnvelopeError> {
        Ok(*blake3::hash(&self.encode()?).as_bytes())
    }

    /// Wire-independent verification (Theorem 1): version, the issuer's
    /// signature, the capability chain, and that the chain's final
    /// grant is held by the issuer.
    ///
    /// # Errors
    ///
    /// The first failing check.
    pub fn verify(&self) -> Result<(), EnvelopeError> {
        let fields = &self.fields;
        if fields.env_version != ENV_VERSION {
            return Err(EnvelopeError::UnsupportedVersion(fields.env_version));
        }
        let key = VerifyingKey::from_bytes(&fields.issuer)
            .ok()
            .ok_or(EnvelopeError::BadSignature)?;
        key.verify_strict(
            &fields.signing_digest()?,
            &Signature::from_bytes(&self.signature.0),
        )
        .ok()
        .ok_or(EnvelopeError::BadSignature)?;
        fields.capability_proof.verify()?;
        if fields.capability_proof.holder() != fields.issuer {
            return Err(EnvelopeError::Chain(
                "the chain's final grant is not held by the issuer".to_owned(),
            ));
        }
        Ok(())
    }

    /// Wraps this envelope in a #5808 frame, carrying `route` in TLV
    /// `0x0010`. The route must be the one the envelope committed to.
    ///
    /// # Errors
    ///
    /// [`EnvelopeError::ReplyRoute`] when `route` does not match
    /// `reply_route_hash`, and any frame encoding error.
    pub fn to_frame(
        &self,
        mut frame: FrameV1,
        route: Option<&ReplyRouteV1>,
    ) -> Result<Vec<u8>, EnvelopeError> {
        let committed = self.fields.reply_route_hash;
        let carried = route.map(ReplyRouteV1::hash).transpose()?;
        if committed != carried {
            return Err(EnvelopeError::ReplyRoute(
                "route does not match the signed commitment".to_owned(),
            ));
        }
        if let Some(route) = route {
            check_reply_route_floor(route)?;
        }
        frame
            .extensions
            .retain(|(kind, _)| *kind != EXT_REPLY_ROUTE);
        if let Some(route) = route {
            frame.extensions.push((EXT_REPLY_ROUTE, route.encode()?));
        }
        frame.payload = self.encode()?;
        Ok(frame.encode()?)
    }
}

/// Reads a frame's envelope and checks the frame's reply route against
/// the envelope's signed commitment. Returns the verified envelope and
/// the route the reply must use.
///
/// # Errors
///
/// A refused frame or envelope, a failed [`CanonicalEnvelopeV1::verify`],
/// or a route added, dropped or changed in transit.
pub fn open_frame(
    frame_bytes: &[u8],
) -> Result<(CanonicalEnvelopeV1, Option<ReplyRouteV1>), EnvelopeError> {
    let frame = FrameV1::decode(frame_bytes)?;
    frame.endpoint_kind()?;
    let envelope = CanonicalEnvelopeV1::decode(&frame.payload)?;
    envelope.verify()?;
    let route = bind_reply_route(&envelope, &frame)?;
    if let Some(route) = &route {
        check_reply_route_floor(route)?;
    }
    Ok((envelope, route))
}

/// Checks the frame's TLV `0x0010` against `reply_route_hash`.
///
/// # Errors
///
/// [`EnvelopeError::ReplyRoute`] when a route is present without a
/// commitment, committed but absent, or different from the commitment.
pub fn bind_reply_route(
    envelope: &CanonicalEnvelopeV1,
    frame: &FrameV1,
) -> Result<Option<ReplyRouteV1>, EnvelopeError> {
    let carried = frame.extension(EXT_REPLY_ROUTE)?;
    match (envelope.fields.reply_route_hash, carried) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(EnvelopeError::ReplyRoute(
            "the frame carries a route the envelope did not sign".to_owned(),
        )),
        (Some(_), None) => Err(EnvelopeError::ReplyRoute(
            "the signed route is missing from the frame".to_owned(),
        )),
        (Some(committed), Some(bytes)) => {
            if route_hash_of(bytes) != committed {
                return Err(EnvelopeError::ReplyRoute(
                    "the frame's route differs from the signed one".to_owned(),
                ));
            }
            ReplyRouteV1::decode(bytes).map(Some)
        }
    }
}

/// The outcome of a successful admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admitted {
    /// First delivery; apply it.
    Fresh,
    /// The same envelope again; acknowledge without applying.
    Duplicate,
}

/// Why admission refused a verified envelope.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AdmissionError {
    /// Received before `not_before_ms`.
    #[error("not valid until {0}")]
    NotYetValid(u64),
    /// Received after the envelope or a capability in its chain expired.
    #[error("expired at {0}")]
    Expired(u64),
    /// A capability in the chain is revoked at receipt time.
    #[error("capability revoked")]
    Revoked([u8; 32]),
    /// A different envelope reuses a seen `envelope_id`.
    #[error("envelope ID reused by a different envelope")]
    Conflict,
    /// The nonce is not above the last one admitted for this issuer and
    /// audience.
    #[error("stale replay nonce {nonce}, last admitted {last}")]
    StaleNonce {
        /// The envelope's nonce.
        nonce: u64,
        /// The last admitted nonce.
        last: u64,
    },
    /// Nonce 0 without a journal link to order the envelope.
    #[error("nonce 0 requires a journal link")]
    UnorderedZeroNonce,
    /// A journal entry arrived after its predecessor has not been
    /// admitted. Buffering and retry policy belong to the carrier layer.
    #[error("journal gap: expected sequence {expected}, received {received}")]
    JournalGap {
        /// The next sequence this admission state can accept.
        expected: u64,
        /// The sequence on the received entry.
        received: u64,
    },
    /// A journal entry reuses an already-admitted sequence.
    #[error("journal sequence {0} was already admitted with different content")]
    JournalConflict(u64),
    /// The predecessor hash does not match the last admitted journal
    /// entry (or the zero hash at the start of a journal).
    #[error("journal predecessor hash does not match at sequence {0}")]
    JournalFork(u64),
    /// A journal sequence reached `u64::MAX` and cannot advance.
    #[error("journal sequence is exhausted")]
    JournalExhausted,
    /// The envelope could not be hashed or keyed.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
}

#[derive(Debug, Default, Clone)]
struct Track {
    last_nonce: u64,
    recent: VecDeque<([u8; 16], [u8; 32])>,
}

#[derive(Debug, Clone, Copy)]
struct JournalTrack {
    last_seq: u64,
    last_hash: [u8; 32],
}

/// Receipt-time admission state: replay nonces and recent envelope IDs
/// per `(issuer, audience)`, plus journal heads per `(issuer, audience,
/// start_id)`.
#[derive(Debug, Default, Clone)]
pub struct Admission {
    tracks: HashMap<([u8; 32], Vec<u8>), Track>,
    journals: HashMap<([u8; 32], Vec<u8>, [u8; 32]), JournalTrack>,
}

/// Maximum number of journal streams retained by one waiting buffer.
pub const MAX_JOURNAL_BUFFER_STREAMS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct JournalBufferKey {
    issuer: [u8; 32],
    audience: Vec<u8>,
    start_id: [u8; 32],
}

#[derive(Debug, Default, Clone)]
struct JournalBufferTrack {
    next_seq: u64,
    last_hash: [u8; 32],
    waiting: BTreeMap<u64, CanonicalEnvelopeV1>,
}

/// Errors reported while buffering out-of-order journal entries.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum JournalBufferError {
    /// The envelope is not a journal append.
    #[error("journal buffer requires a journal-linked append")]
    MissingJournalLink,
    /// A successor cannot be released because its predecessor hash differs.
    #[error("journal predecessor hash does not match at sequence {0}")]
    JournalFork(u64),
    /// A different envelope reused a sequence that is still waiting.
    #[error("journal sequence {0} was buffered with different content")]
    JournalConflict(u64),
    /// The bounded waiting queue has no free slot.
    #[error("journal waiting buffer is full (limit {limit})")]
    Full {
        /// Maximum number of waiting envelopes.
        limit: usize,
    },
    /// The stream reached `u64::MAX` and cannot advance.
    #[error("journal sequence is exhausted")]
    JournalExhausted,
    /// The audience could not be encoded for the journal key.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
}

/// Bounded, per-receiver waiting state for unordered journal carriers.
///
/// Callers verify and authorize envelopes before buffering them. `push`
/// releases only a contiguous, hash-linked prefix beginning at sequence
/// zero; unresolved successors remain queued until their predecessor
/// arrives. Each instance bounds waiting envelopes and retains at most
/// [`MAX_JOURNAL_BUFFER_STREAMS`] stream heads.
#[derive(Debug, Clone)]
pub struct JournalBuffer {
    limit: usize,
    waiting: usize,
    streams: HashMap<JournalBufferKey, JournalBufferTrack>,
}

impl JournalBuffer {
    /// A buffer that can hold at most `limit` unresolved envelopes.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            waiting: 0,
            streams: HashMap::new(),
        }
    }

    /// Buffers an envelope and returns every newly contiguous entry in
    /// journal order.
    ///
    /// Identical redelivery of an entry still waiting is ignored. A
    /// different envelope reusing its sequence is refused. Entries are
    /// returned only when their sequence and predecessor hash extend the
    /// released prefix.
    pub fn push(
        &mut self,
        envelope: CanonicalEnvelopeV1,
    ) -> Result<Vec<CanonicalEnvelopeV1>, JournalBufferError> {
        let fields = &envelope.fields;
        let link = fields
            .journal_link
            .as_ref()
            .filter(|_| fields.body_kind == BodyKindV1::JournalAppend)
            .ok_or(JournalBufferError::MissingJournalLink)?;
        let content = envelope.content_hash()?;
        let audience = postcard::to_allocvec(&fields.audience)
            .map_err(|error| EnvelopeError::Malformed(error.to_string()))?;
        let key = JournalBufferKey {
            issuer: fields.issuer,
            audience,
            start_id: link.start_id,
        };

        if !self.streams.contains_key(&key) && self.streams.len() >= MAX_JOURNAL_BUFFER_STREAMS {
            return Err(JournalBufferError::Full {
                limit: MAX_JOURNAL_BUFFER_STREAMS,
            });
        }
        let track = self.streams.entry(key).or_default();
        if link.seq < track.next_seq {
            return Ok(Vec::new());
        }
        if let Some(existing) = track.waiting.get(&link.seq) {
            return if existing.content_hash()? == content {
                Ok(Vec::new())
            } else {
                Err(JournalBufferError::JournalConflict(link.seq))
            };
        }

        if link.seq > track.next_seq {
            if self.waiting >= self.limit {
                return Err(JournalBufferError::Full { limit: self.limit });
            }
            track.waiting.insert(link.seq, envelope);
            self.waiting += 1;
            return Ok(Vec::new());
        }

        // Validate the whole newly contiguous prefix before mutating state.
        // This keeps a bad queued successor from making earlier ready
        // entries disappear behind an error result.
        let mut candidates = vec![envelope];
        let mut expected_seq = track.next_seq;
        let mut expected_hash = track.last_hash;
        let mut candidate_hashes = Vec::new();
        loop {
            let candidate = candidates
                .last()
                .ok_or(JournalBufferError::MissingJournalLink)?;
            let candidate_link = candidate
                .fields
                .journal_link
                .as_ref()
                .ok_or(JournalBufferError::MissingJournalLink)?;
            if candidate_link.seq != expected_seq || candidate_link.prev_hash != expected_hash {
                return Err(JournalBufferError::JournalFork(candidate_link.seq));
            }
            let hash = candidate.content_hash()?;
            candidate_hashes.push(hash);
            expected_hash = hash;
            expected_seq = expected_seq
                .checked_add(1)
                .ok_or(JournalBufferError::JournalExhausted)?;
            if let Some(next) = track.waiting.get(&expected_seq) {
                candidates.push(next.clone());
            } else {
                break;
            }
        }

        for candidate in candidates.iter().skip(1) {
            if let Some(link) = candidate.fields.journal_link.as_ref() {
                track.waiting.remove(&link.seq);
                self.waiting -= 1;
            }
        }
        track.next_seq = expected_seq;
        track.last_hash = candidate_hashes
            .last()
            .copied()
            .ok_or(JournalBufferError::MissingJournalLink)?;
        Ok(candidates)
    }

    /// Number of unresolved envelopes waiting for predecessors.
    #[must_use]
    pub fn buffered_len(&self) -> usize {
        self.waiting
    }
}

impl Admission {
    /// An empty admission state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits a verified envelope received at `now_ms`, with `revoked`
    /// answering whether a capability ID is revoked at that moment.
    ///
    /// # Errors
    ///
    /// The validity window, revocation, a conflicting reuse of an
    /// envelope ID, a stale nonce, or a journal gap/fork/conflict.
    pub fn admit(
        &mut self,
        envelope: &CanonicalEnvelopeV1,
        now_ms: u64,
        revoked: impl Fn(&[u8; 32]) -> bool,
    ) -> Result<Admitted, AdmissionError> {
        let fields = &envelope.fields;
        if now_ms < fields.not_before_ms {
            return Err(AdmissionError::NotYetValid(fields.not_before_ms));
        }
        let expiry =
            effective_expiry(fields.expires_at_ms).min(fields.capability_proof.earliest_expiry());
        if now_ms > expiry {
            return Err(AdmissionError::Expired(expiry));
        }
        for cap in fields.capability_proof.cap_ids()? {
            if revoked(&cap) {
                return Err(AdmissionError::Revoked(cap));
            }
        }
        if fields.replay_nonce == 0 && fields.journal_link.is_none() {
            return Err(AdmissionError::UnorderedZeroNonce);
        }
        let audience = postcard::to_allocvec(&fields.audience)
            .map_err(|err| EnvelopeError::Malformed(err.to_string()))?;
        let content = envelope.content_hash()?;
        let journal_key = fields
            .journal_link
            .as_ref()
            .map(|link| (fields.issuer, audience.clone(), link.start_id));
        let track_key = (fields.issuer, audience.clone());
        if let Some((_, seen)) = self.tracks.get(&track_key).and_then(|track| {
            track
                .recent
                .iter()
                .find(|(id, _)| *id == fields.envelope_id)
        }) {
            return if *seen == content {
                Ok(Admitted::Duplicate)
            } else {
                Err(AdmissionError::Conflict)
            };
        }
        if let (Some(link), Some(key)) = (&fields.journal_link, &journal_key) {
            let previous = self.journals.get(key).copied();
            let expected = match previous {
                Some(track) => track
                    .last_seq
                    .checked_add(1)
                    .ok_or(AdmissionError::JournalExhausted)?,
                None => 0,
            };
            if link.seq != expected {
                return Err(if link.seq > expected {
                    AdmissionError::JournalGap {
                        expected,
                        received: link.seq,
                    }
                } else {
                    AdmissionError::JournalConflict(link.seq)
                });
            }
            let expected_prev_hash = previous.map_or([0; 32], |track| track.last_hash);
            if link.prev_hash != expected_prev_hash {
                return Err(AdmissionError::JournalFork(link.seq));
            }
        }
        let track = self.tracks.entry(track_key).or_default();
        if fields.replay_nonce != 0 {
            if fields.replay_nonce <= track.last_nonce {
                return Err(AdmissionError::StaleNonce {
                    nonce: fields.replay_nonce,
                    last: track.last_nonce,
                });
            }
            track.last_nonce = fields.replay_nonce;
        }
        if track.recent.len() == RECENT_IDS {
            track.recent.pop_front();
        }
        track.recent.push_back((fields.envelope_id, content));
        if let (Some(link), Some(key)) = (&fields.journal_link, journal_key) {
            self.journals.insert(
                key,
                JournalTrack {
                    last_seq: link.seq,
                    last_hash: content,
                },
            );
        }
        Ok(Admitted::Fresh)
    }
}

/// A verified carrier unit that reached receipt-time admission.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IngressError {
    /// The carrier name has no registered wire encoding.
    #[error("unknown ID-ENV carrier {0}")]
    UnknownCarrier(String),
    /// The carrier framing or frame bytes are malformed.
    #[error(transparent)]
    Frame(#[from] FrameError),
    /// The carrier does not meet the receiver's declared security floor.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The bounded journal waiting buffer rejected this entry.
    #[error(transparent)]
    JournalBuffer(#[from] JournalBufferError),
    /// Receipt-time validation or admission refused this envelope.
    #[error(transparent)]
    Admission(#[from] AdmissionError),
}

/// Result of one carrier delivery through the shared ID-ENV ingress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngressOutcome {
    /// A forward journal gap is retained until its predecessor arrives.
    Buffered {
        /// Total unresolved envelopes after this delivery.
        waiting: usize,
    },
    /// One or more envelopes were admitted in journal order.
    Admitted(Vec<Admitted>),
}

/// Shared carrier ingress: unwrap, verify, buffer journal gaps and admit
/// newly contiguous envelopes at receipt time.
#[derive(Debug)]
pub struct CanonicalIngress {
    admission: Admission,
    journal_buffer: JournalBuffer,
}

impl CanonicalIngress {
    /// Creates ingress state with a bound on unresolved journal entries.
    #[must_use]
    pub fn new(max_waiting_journal_entries: usize) -> Self {
        Self {
            admission: Admission::new(),
            journal_buffer: JournalBuffer::new(max_waiting_journal_entries),
        }
    }

    /// Processes a stream, message, text or IDBUNDLE carrier unit.
    ///
    /// The carrier name selects its registered framing and security tier.
    /// The receiver's `min_security_tier` is checked before the signed
    /// envelope is admitted. State changes are committed only if every
    /// newly released journal entry passes receipt-time admission.
    pub fn receive(
        &mut self,
        carrier_name: &str,
        min_security_tier: u8,
        unit: &[u8],
        now_ms: u64,
        revoked: impl Fn(&[u8; 32]) -> bool,
    ) -> Result<IngressOutcome, IngressError> {
        let (outcome, _) =
            self.receive_admitted(carrier_name, min_security_tier, unit, now_ms, revoked)?;
        Ok(outcome)
    }

    /// Like [`CanonicalIngress::receive`], but also returns every envelope
    /// that reached admission, paired with its verdict and in admission
    /// order, so a transport can route the admitted envelopes to its
    /// consumer. A buffered journal gap returns no pairs: nothing is
    /// routed until the gap's predecessor arrives and the chain is
    /// released in journal order.
    fn receive_admitted(
        &mut self,
        carrier_name: &str,
        min_security_tier: u8,
        unit: &[u8],
        now_ms: u64,
        revoked: impl Fn(&[u8; 32]) -> bool,
    ) -> Result<(IngressOutcome, Vec<(CanonicalEnvelopeV1, Admitted)>), IngressError> {
        let class = carrier::class_of(carrier_name)
            .ok_or_else(|| IngressError::UnknownCarrier(carrier_name.to_owned()))?;
        let frame_bytes = carrier::unwrap(class, unit)?;
        let frame = FrameV1::decode(&frame_bytes)?;
        // The frame flag is outside the signed envelope. Only a caller
        // with separate cryptographic proof may claim the encrypted-payload
        // exception in `check_carrier_floor`; this shared ingress cannot.
        check_carrier_floor(carrier_name, min_security_tier, false)?;
        let (envelope, _) = open_frame(&frame_bytes)?;

        if envelope.fields.journal_link.is_none() {
            let admitted = self.admission.admit(&envelope, now_ms, revoked)?;
            let outcome = IngressOutcome::Admitted(vec![admitted]);
            return Ok((outcome, vec![(envelope, admitted)]));
        }

        // Work on candidate state so an admission refusal cannot consume
        // buffered entries or advance the journal head.
        let mut journal_buffer = self.journal_buffer.clone();
        let mut admission = self.admission.clone();
        let released = journal_buffer.push(envelope.clone())?;
        if released.is_empty() {
            match admission.admit(&envelope, now_ms, &revoked) {
                Ok(admitted) => {
                    self.journal_buffer = journal_buffer;
                    self.admission = admission;
                    let outcome = IngressOutcome::Admitted(vec![admitted]);
                    return Ok((outcome, vec![(envelope, admitted)]));
                }
                Err(AdmissionError::JournalGap { .. }) => {
                    let waiting = journal_buffer.buffered_len();
                    self.journal_buffer = journal_buffer;
                    return Ok((IngressOutcome::Buffered { waiting }, Vec::new()));
                }
                Err(error) => return Err(error.into()),
            }
        }

        let admitted = released
            .iter()
            .map(|entry| admission.admit(entry, now_ms, &revoked))
            .collect::<Result<Vec<_>, _>>()?;
        self.journal_buffer = journal_buffer;
        self.admission = admission;
        let pairs = released.into_iter().zip(admitted.iter().copied()).collect();
        Ok((IngressOutcome::Admitted(admitted), pairs))
    }
}

/// A live transport's consumer of admitted ID-ENV envelopes.
///
/// The transport decides what admission means downstream — applying a
/// world action, appending to a journal, answering a request — and
/// distinguishes [`Admitted::Fresh`] (apply) from
/// [`Admitted::Duplicate`] (acknowledge without applying) itself.
/// Envelopes are delivered in admission order; a journal chain held by
/// a gap is delivered only once its predecessor arrives, in journal
/// order. A refused delivery reaches no consumer.
pub trait IngressConsumer {
    /// Routes one admitted envelope to the transport's consumer.
    fn consume(&mut self, envelope: &CanonicalEnvelopeV1, admitted: Admitted);
}

impl<F> IngressConsumer for F
where
    F: FnMut(&CanonicalEnvelopeV1, Admitted),
{
    fn consume(&mut self, envelope: &CanonicalEnvelopeV1, admitted: Admitted) {
        self(envelope, admitted);
    }
}

/// One live transport's ID-ENV receive callback.
///
/// A transport (QUIC, WSS, REST, Email, MQTT, Tor, IDBUNDLE) builds one
/// `TransportIngress` for its registered carrier name, the receiver's
/// declared `min_security_tier` and its consumer, then hands every unit
/// its receive loop accepts to [`TransportIngress::receive_callback`].
/// The callback runs the shared [`CanonicalIngress`] path — unwrap,
/// carrier floor, signed-envelope and reply-route verification, bounded
/// journal buffering, receipt-time admission — and routes each admitted
/// envelope to the consumer in admission order. The returned
/// [`IngressOutcome`] is the transport's acknowledgement source: admit,
/// buffered, or the [`IngressError`] to refuse with.
#[derive(Debug)]
pub struct TransportIngress<C> {
    ingress: CanonicalIngress,
    carrier_name: String,
    min_security_tier: u8,
    consumer: C,
}

impl<C: IngressConsumer> TransportIngress<C> {
    /// Creates the receive callback for one live transport.
    #[must_use]
    pub fn new(
        carrier_name: impl Into<String>,
        min_security_tier: u8,
        max_waiting_journal_entries: usize,
        consumer: C,
    ) -> Self {
        Self {
            ingress: CanonicalIngress::new(max_waiting_journal_entries),
            carrier_name: carrier_name.into(),
            min_security_tier,
            consumer,
        }
    }

    /// The registered carrier name this callback unwraps and floors.
    #[must_use]
    pub fn carrier_name(&self) -> &str {
        &self.carrier_name
    }

    /// The transport's consumer, for inspecting what was routed to it.
    #[must_use]
    pub fn consumer(&self) -> &C {
        &self.consumer
    }

    /// Processes one unit received by the live transport: admitted
    /// envelopes are routed to the consumer before this returns, so a
    /// transport that answers only after its callback returns never
    /// acknowledges an envelope its consumer has not seen.
    ///
    /// # Errors
    ///
    /// Returns the [`IngressError`] the shared ingress refused the unit
    /// with; nothing is routed to the consumer for a refused unit.
    pub fn receive_callback(
        &mut self,
        unit: &[u8],
        now_ms: u64,
        revoked: impl Fn(&[u8; 32]) -> bool,
    ) -> Result<IngressOutcome, IngressError> {
        let (outcome, admitted) = self.ingress.receive_admitted(
            &self.carrier_name,
            self.min_security_tier,
            unit,
            now_ms,
            revoked,
        )?;
        for (envelope, verdict) in &admitted {
            self.consumer.consume(envelope, *verdict);
        }
        Ok(outcome)
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    fn sample_chain() -> CapabilityChainV1 {
        CapabilityChainV1 {
            root_issuer: [1u8; 32],
            root_scope: vec!["cap.read".to_owned()],
            root_expires_at_ms: 1_800_000_000_000,
            links: vec![DelegationLinkV1 {
                delegator: [1u8; 32],
                delegate: [2u8; 32],
                scope: vec!["cap.read".to_owned()],
                expires_at_ms: 1_750_000_000_000,
                signature: Sig64([3u8; 64]),
            }],
        }
    }

    #[test]
    fn delegation_link_and_capability_chain_reject_unknown_fields() {
        let chain = sample_chain();
        let mut c_val = serde_json::to_value(&chain).unwrap();
        assert_eq!(
            serde_json::from_value::<CapabilityChainV1>(c_val.clone()).unwrap(),
            chain
        );
        c_val
            .as_object_mut()
            .unwrap()
            .insert("extra_scope".to_owned(), serde_json::json!(["cap.admin"]));
        assert!(
            serde_json::from_value::<CapabilityChainV1>(c_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let mut l_val = serde_json::to_value(&chain.links[0]).unwrap();
        assert_eq!(
            serde_json::from_value::<DelegationLinkV1>(l_val.clone()).unwrap(),
            chain.links[0]
        );
        l_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_expiry".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<DelegationLinkV1>(l_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }

    #[test]
    fn reply_route_and_journal_link_reject_unknown_fields() {
        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: vec![1, 2, 3],
            min_security_tier: 2,
            correlation: Some(vec![4, 5]),
        };
        let mut r_val = serde_json::to_value(&route).unwrap();
        assert_eq!(
            serde_json::from_value::<ReplyRouteV1>(r_val.clone()).unwrap(),
            route
        );
        r_val
            .as_object_mut()
            .unwrap()
            .insert("downgrade_ok".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<ReplyRouteV1>(r_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let jl = JournalLinkV1 {
            start_id: [6u8; 32],
            prev_hash: [7u8; 32],
            seq: 1,
        };
        let mut j_val = serde_json::to_value(jl).unwrap();
        assert_eq!(
            serde_json::from_value::<JournalLinkV1>(j_val.clone()).unwrap(),
            jl
        );
        j_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(0));
        assert!(
            serde_json::from_value::<JournalLinkV1>(j_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }

    #[test]
    fn canonical_envelope_and_fields_reject_unknown_fields() {
        let fields = EnvelopeFieldsV1 {
            env_version: 1,
            envelope_id: [8u8; 16],
            issuer: [2u8; 32],
            audience: AudienceV1::World([9u8; 32]),
            reply_route_hash: None,
            capability_proof: sample_chain(),
            body_kind: BodyKindV1::CapDelegate,
            journal_link: None,
            not_before_ms: 1_700_000_000_000,
            expires_at_ms: 1_750_000_000_000,
            replay_nonce: 1,
            payload: PayloadV1::BlobRef {
                blake3: [10u8; 32],
                len: 64,
            },
        };
        let env = CanonicalEnvelopeV1 {
            fields: fields.clone(),
            signature: Sig64([11u8; 64]),
        };

        let mut f_val = serde_json::to_value(&fields).unwrap();
        assert_eq!(
            serde_json::from_value::<EnvelopeFieldsV1>(f_val.clone()).unwrap(),
            fields
        );
        f_val
            .as_object_mut()
            .unwrap()
            .insert("unsigned_ext".to_owned(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<EnvelopeFieldsV1>(f_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );

        let mut e_val = serde_json::to_value(&env).unwrap();
        assert_eq!(
            serde_json::from_value::<CanonicalEnvelopeV1>(e_val.clone()).unwrap(),
            env
        );
        e_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!("x"));
        assert!(
            serde_json::from_value::<CanonicalEnvelopeV1>(e_val)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }
}
