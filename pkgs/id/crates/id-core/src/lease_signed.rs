//! Signed wire form of a lease (#21470, slice 2 of
//! `doc/2026-12-09T19-35-00Z_design_id-lease-unified-contract`).
//!
//! A grantor hands a holder a [`WireLease`] inside a signed envelope
//! ([`crate::signed_envelope`]), so the holder (or anyone it shows the
//! lease to) can check that the grantor really issued it, for that
//! holder, scope and epoch, before acting on it.
//!
//! - The signing domain is [`LEASE_SIGNING_DOMAIN`] and the envelope
//!   context is the lease's domain label (`capability`, `write_epoch`,
//!   ...), so a signature over one kind of lease can never be replayed
//!   as another kind, or as any other signed record.
//! - The payload is the lease as canonical CBOR. It carries relative
//!   time only (`granted_ttl_ms`), as the contract requires: the holder
//!   anchors it on its own clock with [`WireLease::anchor`] after
//!   verifying.
//! - Decoding is strict: every field is required, unknown fields and
//!   other payload versions are refused.

use ed25519_dalek::SigningKey;
use thiserror::Error;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::lease::{LeaseDomain, LeaseId, WireLease};
use crate::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

/// Signing domain of every signed lease.
pub const LEASE_SIGNING_DOMAIN: &str = "id/lease/v1";

/// Version of the lease payload this module writes and reads.
pub const LEASE_PAYLOAD_VERSION: u64 = 1;

/// Maximum UTF-8 byte length permitted for [`WireLease::holder`].
pub const MAX_LEASE_HOLDER_BYTES: usize = 256;

/// Every field of a lease payload, in no particular order.
const FIELDS: [&str; 9] = [
    "v",
    "id",
    "domain",
    "holder",
    "scope",
    "epoch",
    "granted_ttl_ms",
    "renewable",
    "max_renew_ttl_ms",
];

/// Why a signed lease was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LeaseSignError {
    /// The envelope itself failed: bad bytes, payload digest, key or
    /// signature.
    #[error("lease envelope: {0}")]
    Envelope(EnvelopeError),
    /// The payload is not a well-formed lease.
    #[error("lease payload field {field}: {problem}")]
    Payload {
        /// The field at fault.
        field: &'static str,
        /// What was wrong with it.
        problem: &'static str,
    },
    /// The payload bytes are not canonical CBOR.
    #[error("lease payload: {0}")]
    Cbor(CborError),
    /// The envelope was signed for another purpose.
    #[error("signed for {0}, not a lease")]
    WrongSigningDomain(String),
    /// The envelope context does not name the lease's own domain.
    #[error("envelope context {context} does not match lease domain {domain}")]
    ContextMismatch {
        /// The envelope's context.
        context: String,
        /// The lease's domain label.
        domain: &'static str,
    },
    /// The lease was signed by a key other than the expected grantor's.
    #[error("lease was not signed by the expected grantor")]
    WrongGrantor,
}

impl From<EnvelopeError> for LeaseSignError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

impl From<CborError> for LeaseSignError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

/// The stable wire label of a lease domain.
#[must_use]
pub const fn domain_label(domain: LeaseDomain) -> &'static str {
    match domain {
        LeaseDomain::Capability => "capability",
        LeaseDomain::GrantHold => "grant_hold",
        LeaseDomain::WorldSession => "world_session",
        LeaseDomain::WriteEpoch => "write_epoch",
        LeaseDomain::NamespaceRegistration => "namespace_registration",
    }
}

fn domain_from_label(label: &str) -> Option<LeaseDomain> {
    [
        LeaseDomain::Capability,
        LeaseDomain::GrantHold,
        LeaseDomain::WorldSession,
        LeaseDomain::WriteEpoch,
        LeaseDomain::NamespaceRegistration,
    ]
    .into_iter()
    .find(|domain| domain_label(*domain) == label)
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

const fn bad(field: &'static str, problem: &'static str) -> LeaseSignError {
    LeaseSignError::Payload { field, problem }
}

const fn is_bidi_format_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn validate_wire_lease(lease: &WireLease) -> Result<(), LeaseSignError> {
    if lease.holder.trim().is_empty() {
        return Err(bad("holder", "is empty"));
    }
    if lease.holder.len() > MAX_LEASE_HOLDER_BYTES {
        return Err(bad("holder", "exceeds maximum length"));
    }
    if lease.holder.trim() != lease.holder {
        return Err(bad("holder", "has leading or trailing whitespace"));
    }
    if lease
        .holder
        .chars()
        .any(|ch| ch.is_control() || is_bidi_format_char(ch))
    {
        return Err(bad("holder", "contains control or bidi characters"));
    }
    if lease.epoch == 0 {
        return Err(bad("epoch", "must be greater than zero"));
    }
    if lease.granted_ttl_ms == 0 {
        return Err(bad("granted_ttl_ms", "must be greater than zero"));
    }
    Ok(())
}

impl WireLease {
    /// The lease as a canonical CBOR map.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut entries = vec![
            ("v", Value::UInt(LEASE_PAYLOAD_VERSION)),
            ("id", Value::UInt(self.id.0)),
            ("domain", text(domain_label(self.domain))),
            ("holder", text(&self.holder)),
            ("scope", Value::Bytes(self.scope.to_vec())),
            ("epoch", Value::UInt(self.epoch)),
            ("granted_ttl_ms", Value::UInt(self.granted_ttl_ms)),
            ("renewable", Value::Bool(self.renewable)),
            ("max_renew_ttl_ms", Value::UInt(self.max_renew_ttl_ms)),
        ];
        // Canonical order for short text keys: shorter first, then
        // bytewise (the encoder sorts too; this keeps the value canonical).
        entries.sort_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect())
    }

    /// The lease as canonical CBOR bytes: the signed payload.
    ///
    /// # Errors
    ///
    /// [`CborError`] if encoding fails.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, CborError> {
        encode_canonical(&self.to_value())
    }

    /// Decodes a lease payload, refusing anything but an exact
    /// version-1 lease.
    ///
    /// # Errors
    ///
    /// [`LeaseSignError::Cbor`] for non-canonical bytes, or
    /// [`LeaseSignError::Payload`] for a missing, unknown or ill-typed
    /// field or another payload version.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, LeaseSignError> {
        let value = decode_canonical(bytes)?;
        let Value::Map(entries) = value else {
            return Err(bad("lease", "is not a map"));
        };
        for (key, _) in &entries {
            let Value::Text(name) = key else {
                return Err(bad("lease", "has a non-text key"));
            };
            if !FIELDS.contains(&name.as_str()) {
                return Err(bad("lease", "has an unknown field"));
            }
        }
        let get = |field: &'static str| {
            entries
                .iter()
                .find(|(key, _)| matches!(key, Value::Text(name) if name == field))
                .map(|(_, value)| value)
                .ok_or_else(|| bad(field, "is missing"))
        };
        let uint = |field: &'static str| match get(field)? {
            Value::UInt(n) => Ok(*n),
            _ => Err(bad(field, "is not an unsigned integer")),
        };
        if uint("v")? != LEASE_PAYLOAD_VERSION {
            return Err(bad("v", "is not a supported version"));
        }
        let Value::Text(domain) = get("domain")? else {
            return Err(bad("domain", "is not text"));
        };
        let domain = domain_from_label(domain).ok_or_else(|| bad("domain", "is unknown"))?;
        let Value::Text(holder) = get("holder")? else {
            return Err(bad("holder", "is not text"));
        };
        let Value::Bytes(scope) = get("scope")? else {
            return Err(bad("scope", "is not bytes"));
        };
        let scope = <[u8; 32]>::try_from(scope.as_slice())
            .map_err(|_error| bad("scope", "is not 32 bytes"))?;
        let Value::Bool(renewable) = get("renewable")? else {
            return Err(bad("renewable", "is not a bool"));
        };
        let lease = Self {
            id: LeaseId(uint("id")?),
            domain,
            holder: holder.clone(),
            scope,
            epoch: uint("epoch")?,
            granted_ttl_ms: uint("granted_ttl_ms")?,
            renewable: *renewable,
            max_renew_ttl_ms: uint("max_renew_ttl_ms")?,
        };
        validate_wire_lease(&lease)?;
        Ok(lease)
    }
}

/// A lease signed by its grantor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedLease {
    envelope: Envelope,
}

impl SignedLease {
    /// Signs `lease` as `grantor_id` with `key`, committing the payload
    /// under `profile`.
    ///
    /// # Errors
    ///
    /// [`LeaseSignError`] if the payload cannot be encoded or the
    /// envelope cannot be built (for example an empty or overlong
    /// `grantor_id`).
    pub fn sign(
        lease: &WireLease,
        grantor_id: &str,
        key: &SigningKey,
        profile: HashProfile,
    ) -> Result<Self, LeaseSignError> {
        validate_wire_lease(lease)?;
        let payload = lease.canonical_bytes()?;
        let body = Body {
            domain: LEASE_SIGNING_DOMAIN.to_owned(),
            context: domain_label(lease.domain).to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: grantor_id.to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(profile, &payload).map_err(EnvelopeError::from)?,
            payload_length: payload.len() as u64,
        };
        Ok(Self {
            envelope: Envelope::sign(body, payload, key)?,
        })
    }

    /// The signed lease's canonical bytes, as sent to the holder.
    ///
    /// # Errors
    ///
    /// [`LeaseSignError::Envelope`] if encoding fails.
    pub fn to_bytes(&self) -> Result<Vec<u8>, LeaseSignError> {
        Ok(self.envelope.canonical_bytes()?)
    }

    /// Reads a signed lease from its bytes. Nothing is verified yet;
    /// call [`Self::verify`] before trusting it.
    ///
    /// # Errors
    ///
    /// [`LeaseSignError::Envelope`] for malformed bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LeaseSignError> {
        Ok(Self {
            envelope: Envelope::decode(bytes)?,
        })
    }

    /// The grantor as it names itself. Unverified until
    /// [`Self::verify`] succeeds.
    #[must_use]
    pub fn grantor_id(&self) -> &str {
        &self.envelope.body.signer_id
    }

    /// Checks that `grantor_key` signed this lease, as a lease, and
    /// returns the lease to anchor with [`WireLease::anchor`].
    ///
    /// # Errors
    ///
    /// [`LeaseSignError::Envelope`] for a bad payload digest, key or
    /// signature, [`LeaseSignError::WrongSigningDomain`] for an
    /// envelope signed for something else,
    /// [`LeaseSignError::WrongGrantor`] for another signer,
    /// [`LeaseSignError::ContextMismatch`] when the context does not
    /// name the lease's domain, or a payload error.
    pub fn verify(
        &self,
        grantor_key: &[u8; 32],
        dispatch: &ProfileDispatch,
    ) -> Result<WireLease, LeaseSignError> {
        let body = &self.envelope.body;
        if body.domain != LEASE_SIGNING_DOMAIN {
            return Err(LeaseSignError::WrongSigningDomain(body.domain.clone()));
        }
        if &body.key != grantor_key {
            return Err(LeaseSignError::WrongGrantor);
        }
        self.envelope.verify(dispatch)?;
        let lease = WireLease::from_canonical_bytes(&self.envelope.payload)?;
        let domain = domain_label(lease.domain);
        if body.context != domain {
            return Err(LeaseSignError::ContextMismatch {
                context: body.context.clone(),
                domain,
            });
        }
        Ok(lease)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const PROFILE: HashProfile = HashProfile::RawBlake3_256;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn lease() -> WireLease {
        WireLease {
            id: LeaseId(7),
            domain: LeaseDomain::WriteEpoch,
            holder: "node-b".to_owned(),
            scope: [3; 32],
            epoch: 4,
            granted_ttl_ms: 10_000,
            renewable: true,
            max_renew_ttl_ms: 30_000,
        }
    }

    fn sign_body(lease: &WireLease, domain: &str, context: &str, key: &SigningKey) -> SignedLease {
        let payload = lease.canonical_bytes().expect("lease encodes");
        let body = Body {
            domain: domain.to_owned(),
            context: context.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: "grantor-a".to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(PROFILE, &payload).expect("payload id builds"),
            payload_length: payload.len() as u64,
        };
        SignedLease {
            envelope: Envelope::sign(body, payload, key).expect("test envelope signs"),
        }
    }

    #[test]
    fn signed_lease_round_trips_and_verifies() -> Result<(), LeaseSignError> {
        let grantor = key(1);
        let signed = SignedLease::sign(&lease(), "grantor-a", &grantor, PROFILE)?;
        let bytes = signed.to_bytes()?;
        let received = SignedLease::from_bytes(&bytes)?;
        assert_eq!(received.grantor_id(), "grantor-a");
        let verified = received.verify(
            &grantor.verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        )?;
        assert_eq!(verified, lease());
        // Verified, then anchored on the holder's clock with a margin.
        let held = verified.anchor(1_000, 200);
        assert_eq!(held.deadline_ms, 10_800);
        Ok(())
    }

    #[test]
    fn payload_carries_relative_time_only() -> Result<(), LeaseSignError> {
        let entries = lease_entries();
        let mut names: Vec<_> = entries
            .iter()
            .filter_map(|(k, _)| match k {
                Value::Text(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        names.sort_unstable();
        let mut expected = FIELDS.to_vec();
        expected.sort_unstable();
        assert_eq!(names, expected);
        assert_eq!(
            WireLease::from_canonical_bytes(&lease().canonical_bytes()?)?,
            lease()
        );
        Ok(())
    }

    #[test]
    fn another_grantor_key_is_refused() -> Result<(), LeaseSignError> {
        let signed = SignedLease::sign(&lease(), "grantor-a", &key(1), PROFILE)?;
        let result = signed.verify(
            &key(2).verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        );
        assert_eq!(result, Err(LeaseSignError::WrongGrantor));
        Ok(())
    }

    #[test]
    fn a_tampered_payload_is_refused() -> Result<(), LeaseSignError> {
        let grantor = key(1);
        let mut signed = SignedLease::sign(&lease(), "grantor-a", &grantor, PROFILE)?;
        let mut stretched = lease();
        stretched.granted_ttl_ms = 999_999;
        signed.envelope.payload = stretched.canonical_bytes()?;
        let result = signed.verify(
            &grantor.verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        );
        assert!(matches!(result, Err(LeaseSignError::Envelope(_))));
        Ok(())
    }

    #[test]
    fn a_record_signed_for_something_else_is_refused() {
        let grantor = key(1);
        let signed = sign_body(&lease(), "id/other/v1", "write_epoch", &grantor);
        let result = signed.verify(
            &grantor.verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        );
        assert_eq!(
            result,
            Err(LeaseSignError::WrongSigningDomain("id/other/v1".to_owned()))
        );
    }

    #[test]
    fn a_context_for_another_lease_domain_is_refused() {
        let grantor = key(1);
        let signed = sign_body(&lease(), LEASE_SIGNING_DOMAIN, "capability", &grantor);
        let result = signed.verify(
            &grantor.verifying_key().to_bytes(),
            &ProfileDispatch::default(),
        );
        assert_eq!(
            result,
            Err(LeaseSignError::ContextMismatch {
                context: "capability".to_owned(),
                domain: "write_epoch",
            })
        );
    }

    fn lease_entries() -> Vec<(Value, Value)> {
        match lease().to_value() {
            Value::Map(entries) => entries,
            other => panic!("a lease encodes as a map, got {other:?}"),
        }
    }

    fn decode(entries: Vec<(Value, Value)>) -> Result<WireLease, LeaseSignError> {
        WireLease::from_canonical_bytes(&encode_canonical(&Value::Map(entries))?)
    }

    #[test]
    fn an_unknown_field_is_refused() {
        let mut entries = lease_entries();
        entries.push((text("zz"), Value::UInt(1)));
        assert_eq!(decode(entries), Err(bad("lease", "has an unknown field")));
    }

    #[test]
    fn another_payload_version_is_refused() {
        let mut entries = lease_entries();
        for (k, v) in &mut entries {
            if *k == text("v") {
                *v = Value::UInt(2);
            }
        }
        assert_eq!(decode(entries), Err(bad("v", "is not a supported version")));
    }

    #[test]
    fn a_missing_field_is_refused() {
        let mut entries = lease_entries();
        entries.retain(|(k, _)| *k != text("epoch"));
        assert_eq!(decode(entries), Err(bad("epoch", "is missing")));
    }

    #[test]
    fn a_short_scope_is_refused() {
        let mut entries = lease_entries();
        for (k, v) in &mut entries {
            if *k == text("scope") {
                *v = Value::Bytes(vec![1; 31]);
            }
        }
        assert_eq!(decode(entries), Err(bad("scope", "is not 32 bytes")));
    }

    #[test]
    fn degenerate_holder_epoch_and_ttl_are_refused() {
        let grantor = key(1);

        let mut blank_holder = lease();
        blank_holder.holder = "   ".to_owned();
        assert_eq!(
            SignedLease::sign(&blank_holder, "grantor-a", &grantor, PROFILE),
            Err(bad("holder", "is empty"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&blank_holder.canonical_bytes().unwrap()),
            Err(bad("holder", "is empty"))
        );

        let mut zero_epoch = lease();
        zero_epoch.epoch = 0;
        assert_eq!(
            SignedLease::sign(&zero_epoch, "grantor-a", &grantor, PROFILE),
            Err(bad("epoch", "must be greater than zero"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&zero_epoch.canonical_bytes().unwrap()),
            Err(bad("epoch", "must be greater than zero"))
        );

        let mut zero_ttl = lease();
        zero_ttl.granted_ttl_ms = 0;
        assert_eq!(
            SignedLease::sign(&zero_ttl, "grantor-a", &grantor, PROFILE),
            Err(bad("granted_ttl_ms", "must be greater than zero"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&zero_ttl.canonical_bytes().unwrap()),
            Err(bad("granted_ttl_ms", "must be greater than zero"))
        );
    }

    #[test]
    fn padded_control_bidi_and_oversized_holders_are_refused() {
        let grantor = key(1);

        let mut padded = lease();
        padded.holder = " node-b ".to_owned();
        assert_eq!(
            SignedLease::sign(&padded, "grantor-a", &grantor, PROFILE),
            Err(bad("holder", "has leading or trailing whitespace"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&padded.canonical_bytes().unwrap()),
            Err(bad("holder", "has leading or trailing whitespace"))
        );

        let mut control = lease();
        control.holder = "node-b\nforged".to_owned();
        assert_eq!(
            SignedLease::sign(&control, "grantor-a", &grantor, PROFILE),
            Err(bad("holder", "contains control or bidi characters"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&control.canonical_bytes().unwrap()),
            Err(bad("holder", "contains control or bidi characters"))
        );

        let mut bidi = lease();
        bidi.holder = "node-\u{202E}b".to_owned();
        assert_eq!(
            SignedLease::sign(&bidi, "grantor-a", &grantor, PROFILE),
            Err(bad("holder", "contains control or bidi characters"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&bidi.canonical_bytes().unwrap()),
            Err(bad("holder", "contains control or bidi characters"))
        );

        let mut oversized = lease();
        oversized.holder = "a".repeat(MAX_LEASE_HOLDER_BYTES + 1);
        assert_eq!(
            SignedLease::sign(&oversized, "grantor-a", &grantor, PROFILE),
            Err(bad("holder", "exceeds maximum length"))
        );
        assert_eq!(
            WireLease::from_canonical_bytes(&oversized.canonical_bytes().unwrap()),
            Err(bad("holder", "exceeds maximum length"))
        );
    }
}
