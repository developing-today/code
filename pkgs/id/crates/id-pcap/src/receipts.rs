//! B19 receipt issuance/verification binding (issue #21453, spec
//! §11 follow-on slice 2; spec §6 and §6.4).
//!
//! The writer/reader library (slice 1) carries each phase's receipts
//! as opaque concatenated frames in [`PhaseEntry::receipts`]. This
//! module gives those frames meaning against the B19 surface in
//! `id_sync::federation::slices::b19_signed_receipt`:
//!
//! - **Gatherer Witness (§6.1)** is a plain B19 receipt, issued and
//!   verified entirely through B19's own `Issuer` / `verify`: claim
//!   `VerifiedPresent` over the 32 phase-record CID bytes, so
//!   `payload_digest = SHA-256(phase_record_cid_bytes)` exactly as
//!   §6.1 mandates, with the phase's `prev_phase_receipt_cid` bytes
//!   as the presence challenge (the genesis anchor for phase 0) and
//!   scope [`GATHERER_WITNESS_SCOPE`]. No B19 layout change.
//! - **Compute Verifier (§6.2)** is a DSSE-style attestation
//!   envelope, because §6.2 does not use the B19 signing input: its
//!   signature input is `PAE("id-pcap/compute-verifier/v1",
//!   phase_record_cid_bytes)`, verified through B05's
//!   `verify_bound_signature` against the caller's binding registry.
//!   The envelope payload is a [`VerifierStatement`] binding the
//!   phase-record CID, the recomputed `output_bundle_cid`,
//!   `fuel_spent` observed, and the verifier's runtime-profile
//!   digest. The statement bytes carry a second PAE signature (type
//!   [`STATEMENT_PAYLOAD_TYPE`]) so the asserted values are
//!   non-repudiable — §6.3 fraud evidence is only meaningful if the
//!   asserted `output_bundle_cid` is itself signed. The §6.2
//!   signature over the CID alone is always present and always
//!   checked first.
//!
//! A phase's receipts segment is the concatenation of B19 frames and
//! DSSE envelopes, each self-delimiting: a B19 frame's length is
//! computed from its canonical layout, an envelope is a magic plus
//! a `u32` LE length plus canonical JSON. Anything else, or a frame
//! that fails structural validation, makes the whole segment
//! malformed (§6.4: such a frame invalidates the whole archive).
//!
//! **Sign-time refusal (§6.4).** Both issuance functions run the
//! structural validation available to this library before signing:
//! chain continuity and input commitments ([`crate::validate_chain`],
//! §9 steps 1–2), purity admission for the target phase (§9 step 4),
//! and blob digest/set verification (§9 step 5's blob half).
//! `stored_unverified` observations are never encoded as receipts:
//! there is no API here that produces a receipt without a signature.
//!
//! **Admission (§9 step 3)** is [`check_phase_receipts`]: at least
//! one valid Gatherer Witness and at least one valid, content-true
//! Compute Verifier attestation, each from a B05-bound key. A
//! signature-valid attestation whose asserted output or fuel
//! diverges from the record is not an error and not admission: it is
//! returned as [`FraudEvidence`] in the check (§6.3), for B02/B28
//! builder quarantine. Comparing the asserted output against a
//! *recomputed* output (full §9 steps 6–7) is the replay verifier's
//! job (slice 3), not this binding's.

use std::collections::HashSet;

use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, VerifiedIdentity, verify_bound_signature,
};
use id_sync::federation::slices::b19_signed_receipt::{
    self as b19, Issuer, RECEIPT_DOMAIN, ReceiptClaim, ReceiptContext, ReceiptError, SignedReceipt,
    VerifiedReceipt,
};

use crate::{
    Archive, Cid, PcapError, PhaseRecord, RuntimeProfile, canonical_json_bytes, validate_chain,
};

/// B19 scope of a Gatherer Witness receipt (§6.1).
pub const GATHERER_WITNESS_SCOPE: &str = "id-pcap/gatherer-witness/v1";

/// DSSE payload type of a Compute Verifier attestation (§6.2).
pub const COMPUTE_VERIFIER_PAYLOAD_TYPE: &str = "id-pcap/compute-verifier/v1";

/// DSSE payload type of the signature over a [`VerifierStatement`]'s
/// canonical bytes (binding-layer addition; see module docs).
pub const STATEMENT_PAYLOAD_TYPE: &str = "id-pcap/compute-verifier-statement/v1";

/// First bytes of a DSSE attestation envelope in a receipts segment.
pub const DSSE_ENVELOPE_MAGIC: &[u8] = b"id-pcap/dsse-envelope/v1\n";

const DOMAIN_RUNTIME_PROFILE: &[u8] = b"id-pcap-runtime-profile-v1\0";

/// The two receipt roles of spec §6. Non-interchangeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptRole {
    /// §6.1: provenance claim by the gathering host.
    GathererWitness,
    /// §6.2: re-execution claim by a verifier host.
    ComputeVerifier,
}

/// Errors returned by the receipt binding.
#[derive(Debug, thiserror::Error)]
pub enum ReceiptBindingError {
    /// A library-level capture error.
    #[error(transparent)]
    Pcap(#[from] PcapError),
    /// A B19 receipt error (issuance, parse, or verification).
    /// B19's `ReceiptError` implements neither `Display` nor
    /// `Error`, so it is carried as a value with a manual `From`,
    /// not as a thiserror source.
    #[error("B19 receipt error: {0:?}")]
    Receipt(ReceiptError),
    /// A B05 signer-binding error.
    #[error(transparent)]
    Binding(#[from] BindingError),
    /// A receipts segment or frame is not structurally valid; per
    /// §6.4 this invalidates the whole archive.
    #[error("malformed receipts segment: {0}")]
    MalformedFrame(String),
    /// A receipt was presented for the wrong §6 role.
    #[error("wrong receipt role: expected {expected:?}, {detail}")]
    WrongRole {
        /// The role the caller required.
        expected: ReceiptRole,
        /// What was found instead.
        detail: String,
    },
    /// A receipt's bound digest/challenge does not match the record
    /// it is presented for.
    #[error("receipt does not bind this phase record: {0}")]
    PayloadMismatch(String),
    /// Sign-time refusal: the target phase fails §9 step 4 purity
    /// admission, so no receipt may be issued for it (§6.4).
    #[error(
        "purity admission failed for phase {phase}: kernel is not pure/reproducible_with_deps with certified caps"
    )]
    PurityViolation {
        /// The phase index that failed admission.
        phase: u64,
    },
    /// The requested phase index is not in the archive.
    #[error("phase index {index} out of range")]
    PhaseIndexOutOfRange {
        /// The requested index.
        index: usize,
    },
    /// A hex field was not the expected lowercase/uppercase hex.
    #[error("invalid hex field: {0}")]
    InvalidHex(String),
    /// An attestation's statement names a different phase record.
    #[error("attestation statement names phase record {found}, expected {expected}")]
    MisplacedStatement {
        /// The record the attestation was checked against.
        expected: Cid,
        /// The record the statement actually names.
        found: Cid,
    },
}

/// Run the §6.4 sign-time structural validation for one phase and
/// return its record: chain + input commitments (§9 steps 1–2),
/// purity admission (step 4), blob digests and referenced-set
/// completeness (step 5's blob half).
fn validate_before_signing<'a>(
    archive: &'a Archive,
    phase_index: usize,
) -> Result<&'a PhaseRecord, ReceiptBindingError> {
    validate_chain(archive)?;
    let phase = archive
        .phases
        .get(phase_index)
        .ok_or(ReceiptBindingError::PhaseIndexOutOfRange { index: phase_index })?;
    let kernel = &phase.record.kernel;
    let purity_ok = matches!(
        kernel.purity_level.as_str(),
        "pure" | "reproducible_with_deps"
    );
    if !purity_ok || !kernel.used_caps_certified {
        return Err(ReceiptBindingError::PurityViolation {
            phase: phase.record.phase_index,
        });
    }
    for (cid, bytes) in &archive.blobs {
        if crate::blob_cid(bytes) != *cid {
            return Err(PcapError::BlobDigestMismatch(cid.clone()).into());
        }
    }
    for cid in archive.referenced_blob_cids() {
        if !archive.blobs.contains_key(&cid) {
            return Err(PcapError::MissingBlob(cid).into());
        }
    }
    Ok(&phase.record)
}

impl From<ReceiptError> for ReceiptBindingError {
    fn from(error: ReceiptError) -> Self {
        Self::Receipt(error)
    }
}

/// The digest a Gatherer Witness binds for `record` (§6.1):
/// SHA-256 of the 32 phase-record CID bytes (the same digest B19's
/// `verify_present` computes over the CID bytes as its content).
pub fn gatherer_payload_digest(record: &PhaseRecord) -> Result<[u8; 32], ReceiptBindingError> {
    let cid_bytes = record.phase_record_cid()?.digest()?;
    let mut hasher = Sha256::new();
    hasher.update(cid_bytes);
    Ok(hasher.finalize().into())
}

/// Issue a Gatherer Witness receipt for one phase of `archive`
/// (§6.1), through B19's [`Issuer`]. Runs §6.4 sign-time validation
/// first; the issuer's key must be the gatherer's B05-bound key.
pub fn issue_gatherer_witness(
    issuer: &Issuer,
    archive: &Archive,
    phase_index: usize,
    ctx: ReceiptContext,
) -> Result<SignedReceipt, ReceiptBindingError> {
    let record = validate_before_signing(archive, phase_index)?;
    let cid_bytes = record.phase_record_cid()?.digest()?;
    let challenge = record.prev_phase_receipt_cid.digest()?;
    let receipt = issuer.verify_present(&cid_bytes, challenge, GATHERER_WITNESS_SCOPE, ctx)?;
    Ok(receipt)
}

/// Verify a Gatherer Witness receipt against `record` at `now`:
/// role, scope, challenge and payload-digest binding are checked
/// first, then B19's own `verify` resolves the B05 binding and the
/// signature, and B19's presence check re-derives the response.
pub fn verify_gatherer_witness(
    registry: &BindingRegistry,
    record: &PhaseRecord,
    receipt: &SignedReceipt,
    now: u64,
) -> Result<VerifiedReceipt, ReceiptBindingError> {
    let body = &receipt.body;
    if body.scope != GATHERER_WITNESS_SCOPE {
        return Err(ReceiptBindingError::WrongRole {
            expected: ReceiptRole::GathererWitness,
            detail: format!("scope {:?}", body.scope),
        });
    }
    match body.claim {
        ReceiptClaim::VerifiedPresent { challenge, .. } => {
            if challenge != record.prev_phase_receipt_cid.digest()? {
                return Err(ReceiptBindingError::PayloadMismatch(
                    "presence challenge is not the phase's prev_phase_receipt_cid".to_owned(),
                ));
            }
        }
        other => {
            return Err(ReceiptBindingError::WrongRole {
                expected: ReceiptRole::GathererWitness,
                detail: format!("claim is {}", other.assertion().as_str()),
            });
        }
    }
    if body.payload_digest != gatherer_payload_digest(record)? {
        return Err(ReceiptBindingError::PayloadMismatch(
            "payload_digest is not SHA-256(phase_record_cid_bytes)".to_owned(),
        ));
    }
    let verified = b19::verify(registry, receipt, now)?;
    let cid_bytes = record.phase_record_cid()?.digest()?;
    b19::check_presence(&verified.receipt.body, &cid_bytes)?;
    Ok(verified)
}

/// The §6.2 verifier statement: the values a Compute Verifier
/// receipt body binds, carried as the DSSE envelope payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifierStatement {
    /// The phase this attestation is about.
    pub phase_record_cid: Cid,
    /// The output-bundle CID the verifier recomputed.
    pub output_bundle_cid: Cid,
    /// The fuel the verifier observed spending.
    pub fuel_spent: u64,
    /// Digest of the verifier's runtime profile (see
    /// [`runtime_profile_digest`]).
    pub runtime_profile_digest: Cid,
}

/// Domain-separated digest of a runtime profile, as bound in a
/// [`VerifierStatement`]: BLAKE3 over
/// `"id-pcap-runtime-profile-v1\0"` and the profile's canonical JSON.
pub fn runtime_profile_digest(profile: &RuntimeProfile) -> Result<Cid, PcapError> {
    let bytes = canonical_json_bytes(profile)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(DOMAIN_RUNTIME_PROFILE);
    hasher.update(&bytes);
    Ok(Cid::from_digest(hasher.finalize().as_bytes()))
}

/// DSSE pre-auth-encoding (§6.2): `"DSSEv1" || u32be(len(type)) ||
/// type || u32be(len(body)) || body`.
#[must_use]
pub fn pae(payload_type: &str, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"DSSEv1");
    out.extend_from_slice(
        &u32::try_from(payload_type.len())
            .unwrap_or(u32::MAX)
            .to_be_bytes(),
    );
    out.extend_from_slice(payload_type.as_bytes());
    out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn parse_hex_array<const N: usize>(text: &str) -> Result<[u8; N], ReceiptBindingError> {
    if text.len() != 2 * N {
        return Err(ReceiptBindingError::InvalidHex(format!(
            "expected {} hex chars, got {}",
            2 * N,
            text.len()
        )));
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16)
            .map_err(|_| ReceiptBindingError::InvalidHex(text.to_owned()))?;
    }
    Ok(out)
}

/// A Compute Verifier attestation (§6.2): a DSSE-style envelope
/// whose payload is a [`VerifierStatement`], with the §6.2 PAE
/// signature over the phase-record CID bytes and a second PAE
/// signature over the statement's canonical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifierAttestation {
    /// Always [`COMPUTE_VERIFIER_PAYLOAD_TYPE`].
    pub payload_type: String,
    /// The bound statement.
    pub statement: VerifierStatement,
    /// The verifier's claimed identity (B05-bound).
    pub signer: String,
    /// The verifier's Ed25519 verifying key, hex.
    pub signer_key: String,
    /// Ed25519 over `pae(payload_type, phase_record_cid_bytes)`, hex.
    pub signature: String,
    /// Ed25519 over `pae(STATEMENT_PAYLOAD_TYPE, statement canonical
    /// bytes)`, hex.
    pub statement_signature: String,
}

impl VerifierAttestation {
    /// The verifier's verifying key bytes.
    pub fn signer_key_bytes(&self) -> Result<[u8; 32], ReceiptBindingError> {
        parse_hex_array(&self.signer_key)
    }

    /// The §6.2 signature bytes.
    pub fn signature_bytes(&self) -> Result<[u8; 64], ReceiptBindingError> {
        parse_hex_array(&self.signature)
    }

    /// The statement signature bytes.
    pub fn statement_signature_bytes(&self) -> Result<[u8; 64], ReceiptBindingError> {
        parse_hex_array(&self.statement_signature)
    }
}

/// Issue a Compute Verifier attestation for one phase of `archive`
/// (§6.2). `observed_output_bundle_cid` and `observed_fuel_spent`
/// are what the signing host recomputed by re-executing the phase;
/// this binding does not re-execute (that is the §11.3 verifier's
/// job) — it validates the archive structurally (§6.4), builds the
/// statement against the record's own runtime profile, and signs.
pub fn issue_compute_verifier_attestation(
    signing_key: &SigningKey,
    signer: &str,
    archive: &Archive,
    phase_index: usize,
    observed_output_bundle_cid: &Cid,
    observed_fuel_spent: u64,
) -> Result<VerifierAttestation, ReceiptBindingError> {
    let record = validate_before_signing(archive, phase_index)?;
    let statement = VerifierStatement {
        phase_record_cid: record.phase_record_cid()?,
        output_bundle_cid: observed_output_bundle_cid.clone(),
        fuel_spent: observed_fuel_spent,
        runtime_profile_digest: runtime_profile_digest(&record.runtime_profile)?,
    };
    let cid_bytes = record.phase_record_cid()?.digest()?;
    let signature = signing_key.sign(&pae(COMPUTE_VERIFIER_PAYLOAD_TYPE, &cid_bytes));
    let statement_bytes = canonical_json_bytes(&statement)?;
    let statement_signature = signing_key.sign(&pae(STATEMENT_PAYLOAD_TYPE, &statement_bytes));
    Ok(VerifierAttestation {
        payload_type: COMPUTE_VERIFIER_PAYLOAD_TYPE.to_owned(),
        statement,
        signer: signer.to_owned(),
        signer_key: to_hex(&signing_key.verifying_key().to_bytes()),
        signature: to_hex(&signature.to_bytes()),
        statement_signature: to_hex(&statement_signature.to_bytes()),
    })
}

/// §6.3 fraud evidence: a signature-valid Compute Verifier
/// attestation whose asserted values diverge from the record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FraudEvidence {
    /// The offending attestation, as presented.
    pub attestation: VerifierAttestation,
    /// The record's `output_bundle_cid`.
    pub expected_output_bundle_cid: Cid,
    /// The attestation's asserted `output_bundle_cid`.
    pub asserted_output_bundle_cid: Cid,
    /// The record's `fuel_spent`.
    pub expected_fuel_spent: u64,
    /// The attestation's asserted `fuel_spent`.
    pub asserted_fuel_spent: u64,
    /// The digest of the record's runtime profile.
    pub expected_runtime_profile_digest: Cid,
    /// The attestation's asserted runtime-profile digest.
    pub asserted_runtime_profile_digest: Cid,
}

/// The outcome of verifying one Compute Verifier attestation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifierAttestationCheck {
    /// Signature-valid and content-true against the record.
    Verified {
        /// The B05-bound identity that signed it.
        identity: VerifiedIdentity,
    },
    /// Signature-valid but content-false (§6.3): fraud evidence.
    ContentFalse {
        /// The divergence, for B02/B28 builder quarantine.
        evidence: Box<FraudEvidence>,
    },
}

/// Verify a Compute Verifier attestation against `record`: payload
/// type and statement phase first, then both PAE signatures through
/// B05's bound-signature verification, then the content comparison
/// that separates [`VerifierAttestationCheck::Verified`] from
/// §6.3 fraud evidence.
pub fn verify_compute_verifier_attestation(
    registry: &BindingRegistry,
    record: &PhaseRecord,
    attestation: &VerifierAttestation,
) -> Result<VerifierAttestationCheck, ReceiptBindingError> {
    if attestation.payload_type != COMPUTE_VERIFIER_PAYLOAD_TYPE {
        return Err(ReceiptBindingError::WrongRole {
            expected: ReceiptRole::ComputeVerifier,
            detail: format!("payload_type {:?}", attestation.payload_type),
        });
    }
    let record_cid = record.phase_record_cid()?;
    if attestation.statement.phase_record_cid != record_cid {
        return Err(ReceiptBindingError::MisplacedStatement {
            expected: record_cid,
            found: attestation.statement.phase_record_cid.clone(),
        });
    }
    let signer_key = attestation.signer_key_bytes()?;
    let cid_bytes = record_cid.digest()?;
    let identity = verify_bound_signature(
        registry,
        &attestation.signer,
        &signer_key,
        &pae(COMPUTE_VERIFIER_PAYLOAD_TYPE, &cid_bytes),
        &attestation.signature_bytes()?,
    )?;
    let statement_bytes = canonical_json_bytes(&attestation.statement)?;
    verify_bound_signature(
        registry,
        &attestation.signer,
        &signer_key,
        &pae(STATEMENT_PAYLOAD_TYPE, &statement_bytes),
        &attestation.statement_signature_bytes()?,
    )?;
    let expected_profile = runtime_profile_digest(&record.runtime_profile)?;
    let statement = &attestation.statement;
    if statement.output_bundle_cid == record.outputs.output_bundle_cid
        && statement.fuel_spent == record.runtime_profile.fuel_spent
        && statement.runtime_profile_digest == expected_profile
    {
        Ok(VerifierAttestationCheck::Verified { identity })
    } else {
        Ok(VerifierAttestationCheck::ContentFalse {
            evidence: Box::new(FraudEvidence {
                attestation: attestation.clone(),
                expected_output_bundle_cid: record.outputs.output_bundle_cid.clone(),
                asserted_output_bundle_cid: statement.output_bundle_cid.clone(),
                expected_fuel_spent: record.runtime_profile.fuel_spent,
                asserted_fuel_spent: statement.fuel_spent,
                expected_runtime_profile_digest: expected_profile,
                asserted_runtime_profile_digest: statement.runtime_profile_digest.clone(),
            }),
        })
    }
}

/// One item of a phase's receipts segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptItem {
    /// A B19 binary frame (§6.4).
    B19(SignedReceipt),
    /// A DSSE Compute Verifier attestation envelope (§6.2).
    VerifierAttestation(Box<VerifierAttestation>),
}

fn malformed(detail: impl Into<String>) -> ReceiptBindingError {
    ReceiptBindingError::MalformedFrame(detail.into())
}

fn take<'a>(bytes: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], ReceiptBindingError> {
    let end = pos
        .checked_add(len)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| malformed("frame overruns segment"))?;
    let slice = &bytes[*pos..end];
    *pos = end;
    Ok(slice)
}

fn take_u64_be(bytes: &[u8], pos: &mut usize) -> Result<u64, ReceiptBindingError> {
    let raw = take(bytes, pos, 8)?;
    let mut buf = [0u8; 8];
    buf.copy_from_slice(raw);
    Ok(u64::from_be_bytes(buf))
}

/// The byte length of the B19 frame starting at `bytes[0]`, computed
/// from the canonical layout documented in `b19_signed_receipt.rs`.
/// The frame is then handed to `SignedReceipt::decode` for full
/// structural validation.
fn b19_frame_len(bytes: &[u8]) -> Result<usize, ReceiptBindingError> {
    if !bytes.starts_with(RECEIPT_DOMAIN) {
        return Err(malformed(
            "frame does not start with the B19 receipt domain",
        ));
    }
    let mut pos = RECEIPT_DOMAIN.len();
    take(bytes, &mut pos, 32)?; // receipt_id
    let tag = take(bytes, &mut pos, 1)?[0];
    match tag {
        1 => {}
        2 => {
            take(bytes, &mut pos, 8)?;
        }
        3 => {
            take(bytes, &mut pos, 64)?;
        }
        other => return Err(malformed(format!("unknown B19 assertion tag {other}"))),
    }
    take(bytes, &mut pos, 32)?; // payload_digest
    let signer_len = usize::try_from(take_u64_be(bytes, &mut pos)?)
        .map_err(|_| malformed("signer length exceeds usize"))?;
    take(bytes, &mut pos, signer_len)?;
    take(bytes, &mut pos, 32)?; // signer_key
    take(bytes, &mut pos, 32)?; // recipient_key
    let scope_len = usize::try_from(take_u64_be(bytes, &mut pos)?)
        .map_err(|_| malformed("scope length exceeds usize"))?;
    take(bytes, &mut pos, scope_len)?;
    take(bytes, &mut pos, 8 + 8 + 32 + 8 + 8)?; // issued_at, epoch, policy_digest, valid_from, valid_until
    take(bytes, &mut pos, 64)?; // signature
    Ok(pos)
}

/// Split a phase's receipts segment into its items. An empty
/// segment yields no items. Any byte that starts neither a B19
/// frame nor a DSSE envelope — and any frame failing structural
/// validation — is a §6.4 `MalformedFrame` error.
pub fn split_receipt_segment(segment: &[u8]) -> Result<Vec<ReceiptItem>, ReceiptBindingError> {
    let mut items = Vec::new();
    let mut pos = 0usize;
    while pos < segment.len() {
        let rest = &segment[pos..];
        if rest.starts_with(DSSE_ENVELOPE_MAGIC) {
            let mut cursor = DSSE_ENVELOPE_MAGIC.len();
            let len_raw = take(rest, &mut cursor, 4)?;
            let mut buf = [0u8; 4];
            buf.copy_from_slice(len_raw);
            let len = u32::from_le_bytes(buf) as usize;
            let body = take(rest, &mut cursor, len)?;
            let attestation: VerifierAttestation = parse_canonical(body, "dsse envelope")?;
            items.push(ReceiptItem::VerifierAttestation(Box::new(attestation)));
            pos += cursor;
        } else if rest.starts_with(RECEIPT_DOMAIN) {
            let len = b19_frame_len(rest)?;
            let frame = &rest[..len];
            let receipt = SignedReceipt::decode(frame).map_err(|e| match e {
                ReceiptError::Malformed => malformed("B19 frame failed structural validation"),
                other => ReceiptBindingError::Receipt(other),
            })?;
            items.push(ReceiptItem::B19(receipt));
            pos += len;
        } else {
            return Err(malformed("unrecognized frame start in receipts segment"));
        }
    }
    Ok(items)
}

/// Encode items as a phase receipts segment (the inverse of
/// [`split_receipt_segment`]).
pub fn encode_receipt_segment(items: &[ReceiptItem]) -> Result<Vec<u8>, ReceiptBindingError> {
    let mut out = Vec::new();
    for item in items {
        match item {
            ReceiptItem::B19(receipt) => out.extend_from_slice(&receipt.encode()),
            ReceiptItem::VerifierAttestation(attestation) => {
                let body = canonical_json_bytes(attestation.as_ref())?;
                out.extend_from_slice(DSSE_ENVELOPE_MAGIC);
                let len = u32::try_from(body.len())
                    .map_err(|_| malformed("dsse envelope exceeds u32 length"))?;
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(&body);
            }
        }
    }
    Ok(out)
}

/// Parse canonical JSON with duplicate keys refused
/// (`id_core::json_unique`) and a canonical re-encoding check, as
/// the library's own segment parser does.
fn parse_canonical<T>(bytes: &[u8], what: &'static str) -> Result<T, ReceiptBindingError>
where
    T: serde::de::DeserializeOwned + Serialize,
{
    let text = std::str::from_utf8(bytes).map_err(|_| malformed(format!("{what}: not UTF-8")))?;
    let value = id_core::json_unique::parse_json_without_duplicate_keys(text)
        .map_err(|e| malformed(format!("{what}: {e}")))?;
    let parsed: T = serde_json::from_value(value).map_err(|e| malformed(format!("{what}: {e}")))?;
    if canonical_json_bytes(&parsed)? != bytes {
        return Err(malformed(format!("{what}: not in canonical form")));
    }
    Ok(parsed)
}

/// The result of checking one phase's receipts (§9 step 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseReceiptCheck {
    /// Verified Gatherer Witness receipts for the phase.
    pub gatherer_witnesses: Vec<VerifiedReceipt>,
    /// Verified, content-true Compute Verifier attestations.
    pub verifier_attestations: Vec<VerifierAttestation>,
    /// Signature-valid but content-false attestations (§6.3).
    pub fraud_evidence: Vec<FraudEvidence>,
}

impl PhaseReceiptCheck {
    /// The §6 role this phase is still missing, if any: admission
    /// (§9 step 3) requires at least one of each role.
    #[must_use]
    pub fn missing_role(&self) -> Option<ReceiptRole> {
        if self.gatherer_witnesses.is_empty() {
            Some(ReceiptRole::GathererWitness)
        } else if self.verifier_attestations.is_empty() {
            Some(ReceiptRole::ComputeVerifier)
        } else {
            None
        }
    }

    /// Whether at least one verified Gatherer Witness and one verified
    /// Compute Verifier attestation were signed by distinct B05-bound
    /// identities and keys.
    #[must_use]
    pub fn has_distinct_role_signers(&self) -> bool {
        self.gatherer_witnesses.iter().any(|witness| {
            self.verifier_attestations.iter().any(|attestation| {
                let key_differs = attestation
                    .signer_key_bytes()
                    .map(|key| key != witness.receipt.body.signer_key)
                    .unwrap_or(false);
                witness.receipt.body.signer != attestation.signer && key_differs
            })
        })
    }

    /// Whether the phase is admissible under §9 step 3: both roles are
    /// satisfied by distinct B05-bound signers and no valid §6.3 fraud
    /// evidence is present.
    #[must_use]
    pub fn is_admissible(&self) -> bool {
        self.missing_role().is_none()
            && self.fraud_evidence.is_empty()
            && self.has_distinct_role_signers()
    }
}

/// Check one phase's receipts segment against its record (§9 step
/// 3): every B19 frame addressed to this phase must verify as a
/// Gatherer Witness, and every DSSE envelope must verify as a
/// Compute Verifier attestation. B19 frames addressed to a
/// different payload (not this phase) are not this phase's receipts
/// and are refused as misplaced, not silently skipped.
pub fn check_phase_receipts(
    registry: &BindingRegistry,
    record: &PhaseRecord,
    segment: &[u8],
    now: u64,
) -> Result<PhaseReceiptCheck, ReceiptBindingError> {
    let mut check = PhaseReceiptCheck {
        gatherer_witnesses: Vec::new(),
        verifier_attestations: Vec::new(),
        fraud_evidence: Vec::new(),
    };
    let mut seen_gatherer_keys: HashSet<[u8; 32]> = HashSet::new();
    let mut seen_verifier_keys: HashSet<[u8; 32]> = HashSet::new();
    for item in split_receipt_segment(segment)? {
        match item {
            ReceiptItem::B19(receipt) => {
                let verified = verify_gatherer_witness(registry, record, &receipt, now)?;
                if !seen_gatherer_keys.insert(verified.receipt.body.signer_key) {
                    return Err(malformed(
                        "duplicate Gatherer Witness receipt from the same signer key",
                    ));
                }
                check.gatherer_witnesses.push(verified);
            }
            ReceiptItem::VerifierAttestation(attestation) => {
                let outcome = verify_compute_verifier_attestation(registry, record, &attestation)?;
                let signer_key = attestation.signer_key_bytes()?;
                if !seen_verifier_keys.insert(signer_key) {
                    return Err(malformed(
                        "duplicate Compute Verifier attestation from the same signer key",
                    ));
                }
                match outcome {
                    VerifierAttestationCheck::Verified { .. } => {
                        check.verifier_attestations.push(*attestation);
                    }
                    VerifierAttestationCheck::ContentFalse { evidence } => {
                        check.fraud_evidence.push(*evidence);
                    }
                }
            }
        }
    }
    Ok(check)
}

/// Check every phase of an archive (§9 step 3 for the whole run).
pub fn check_archive_receipts(
    registry: &BindingRegistry,
    archive: &Archive,
    now: u64,
) -> Result<Vec<PhaseReceiptCheck>, ReceiptBindingError> {
    let mut out = Vec::with_capacity(archive.phases.len());
    for phase in &archive.phases {
        out.push(check_phase_receipts(
            registry,
            &phase.record,
            &phase.receipts,
            now,
        )?);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::*;
    use crate::{
        Abi, Inputs, Kernel, Manifest, Outcome, Outputs, PhaseEntry, RedactionMode, RuntimeProfile,
        Visibility, blob_cid, compute_dep_closure_cid, compute_input_bundle_cid,
        compute_output_bundle_cid, derive_run_id, genesis_anchor_cid, provenance_digest,
        read_archive, write_archive,
    };
    use id_sync::federation::slices::b19_signed_receipt::ReceiptContext;
    use std::collections::BTreeMap;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn ctx() -> ReceiptContext {
        ReceiptContext {
            receipt_id: [3u8; 32],
            recipient_key: [9u8; 32],
            issued_at: 100,
            epoch: 1,
            valid_from: 0,
            valid_until: 1_000,
        }
    }

    fn registry_with(entries: &[(&str, &SigningKey)]) -> BindingRegistry {
        let mut registry = BindingRegistry::new();
        for (identity, signing) in entries {
            assert!(
                registry
                    .bind(identity, signing.verifying_key().to_bytes())
                    .is_ok()
            );
        }
        registry
    }

    fn sample_archive(purity: &str) -> Archive {
        let pipeline_bytes = b"pipeline-manifest".to_vec();
        let pipeline = blob_cid(&pipeline_bytes);
        let run_id = derive_run_id(&pipeline, 1_764_704_400, &[7u8; 32]);
        let genesis = genesis_anchor_cid(&run_id);
        let mut blobs = BTreeMap::new();
        blobs.insert(pipeline.clone(), pipeline_bytes);
        let input = b"input-0".to_vec();
        let slot = crate::InputSlot {
            slot_name: "main".to_owned(),
            content_type: "application/octet-stream".to_owned(),
            visibility: Visibility::Public,
            blob_cid: blob_cid(&input),
            byte_len: input.len() as u64,
            provenance_digest: provenance_digest(b"{\"source\":\"test\"}"),
            plaintext_commitment: None,
        };
        blobs.insert(slot.blob_cid.clone(), input);
        let module = b"kernel-module".to_vec();
        let records = b"records".to_vec();
        let plan = b"next-plan".to_vec();
        for blob in [&module, &records, &plan] {
            blobs.insert(blob_cid(blob), blob.clone());
        }
        let slots = vec![slot];
        let record = PhaseRecord {
            schema: crate::SCHEMA.to_owned(),
            run_id: run_id.clone(),
            pipeline_manifest_cid: pipeline.clone(),
            phase_index: 0,
            phase_name: "phase-0".to_owned(),
            prev_phase_receipt_cid: genesis.clone(),
            kernel: Kernel {
                purity_level: purity.to_owned(),
                module_cid: blob_cid(&module),
                abi: Abi {
                    family: "plaza".to_owned(),
                    version: 1,
                },
                compiler_blake3: "compiler".to_owned(),
                platform_tree_hash: "platform".to_owned(),
                used_caps_certified: true,
            },
            runtime_profile: RuntimeProfile {
                profile_id: "strict-v1".to_owned(),
                wasmtime_version: "49.0.7".to_owned(),
                nan_canonicalization: true,
                relaxed_simd: false,
                memory_init_cow: false,
                wasm_threads: false,
                memory_max_bytes: 1 << 26,
                fuel_schedule_version: "v1".to_owned(),
                fuel_limit: 1_000_000,
                fuel_spent: 42,
            },
            inputs: Inputs {
                input_bundle_cid: compute_input_bundle_cid(&slots)
                    .unwrap_or_else(|_| blob_cid(b"unreachable")),
                redaction_mode: RedactionMode::PublicReplayable,
                slots,
            },
            dep_closure_cid: compute_dep_closure_cid(&[])
                .unwrap_or_else(|_| blob_cid(b"unreachable")),
            outputs: Outputs {
                output_bundle_cid: compute_output_bundle_cid(
                    &[],
                    &blob_cid(&records),
                    &blob_cid(&plan),
                )
                .unwrap_or_else(|_| blob_cid(b"unreachable")),
                records_cid: blob_cid(&records),
                next_phase_plan_cid: blob_cid(&plan),
                outcome: Outcome::Ok,
            },
        };
        Archive {
            manifest: Manifest {
                schema: crate::SCHEMA.to_owned(),
                run_id,
                pipeline_manifest_cid: pipeline,
                genesis_anchor_cid: genesis,
                created_at_logical: 1_764_704_400,
                redaction_mode: RedactionMode::PublicReplayable,
                max_phases: 16,
                hash_profile: crate::HASH_PROFILE.to_owned(),
            },
            phases: vec![PhaseEntry {
                record,
                receipts: Vec::new(),
            }],
            blobs,
        }
    }

    fn issued_pair(archive: &Archive) -> (SignedReceipt, VerifierAttestation) {
        let gatherer = key(7);
        let issuer = Issuer::new("gatherer-1", gatherer, [5u8; 32], 10_000);
        let witness = issue_gatherer_witness(&issuer, archive, 0, ctx())
            .unwrap_or_else(|_| panic!("witness issuance failed"));
        let verifier = key(11);
        let record = &archive.phases[0].record;
        let attestation = issue_compute_verifier_attestation(
            &verifier,
            "verifier-1",
            archive,
            0,
            &record.outputs.output_bundle_cid.clone(),
            record.runtime_profile.fuel_spent,
        )
        .unwrap_or_else(|_| panic!("attestation issuance failed"));
        (witness, attestation)
    }

    #[test]
    fn pae_framing_is_exact() {
        let body = [0xABu8; 32];
        let mut expected = b"DSSEv1".to_vec();
        expected.extend_from_slice(&27u32.to_be_bytes());
        expected.extend_from_slice(b"id-pcap/compute-verifier/v1");
        expected.extend_from_slice(&32u32.to_be_bytes());
        expected.extend_from_slice(&body);
        assert_eq!(pae(COMPUTE_VERIFIER_PAYLOAD_TYPE, &body), expected);
    }

    #[test]
    fn gatherer_witness_binds_sha256_of_cid() {
        let archive = sample_archive("pure");
        let (witness, _) = issued_pair(&archive);
        let record = &archive.phases[0].record;
        let cid_bytes = record
            .phase_record_cid()
            .unwrap_or_else(|_| blob_cid(b"x"))
            .digest()
            .unwrap_or([0u8; 32]);
        let mut hasher = Sha256::new();
        hasher.update(cid_bytes);
        let expected: [u8; 32] = hasher.finalize().into();
        assert_eq!(witness.body.payload_digest, expected);
        assert_eq!(witness.body.scope, GATHERER_WITNESS_SCOPE);
    }

    #[test]
    fn full_phase_check_admits_and_archive_round_trips() {
        let mut archive = sample_archive("pure");
        let (witness, attestation) = issued_pair(&archive);
        let segment = encode_receipt_segment(&[
            ReceiptItem::B19(witness),
            ReceiptItem::VerifierAttestation(Box::new(attestation)),
        ])
        .unwrap_or_default();
        archive.phases[0].receipts = segment;
        // The segment survives the §11.1 archive writer/reader.
        let bytes = write_archive(&archive).unwrap_or_default();
        assert!(!bytes.is_empty());
        let back = read_archive(&bytes).unwrap_or_else(|_| sample_archive("pure"));
        assert_eq!(back, archive);
        let registry = registry_with(&[("gatherer-1", &key(7)), ("verifier-1", &key(11))]);
        let checks = check_archive_receipts(&registry, &back, 500)
            .unwrap_or_else(|_| panic!("archive receipt check failed"));
        assert_eq!(checks.len(), 1);
        assert!(checks[0].is_admissible());
        assert_eq!(checks[0].gatherer_witnesses.len(), 1);
        assert_eq!(checks[0].verifier_attestations.len(), 1);
        assert!(checks[0].fraud_evidence.is_empty());
    }

    #[test]
    fn missing_verifier_role_is_reported_not_admitted() {
        let archive = sample_archive("pure");
        let (witness, _) = issued_pair(&archive);
        let segment = encode_receipt_segment(&[ReceiptItem::B19(witness)]).unwrap_or_default();
        let registry = registry_with(&[("gatherer-1", &key(7))]);
        let check = check_phase_receipts(&registry, &archive.phases[0].record, &segment, 500)
            .unwrap_or_else(|_| panic!("phase check failed"));
        assert!(!check.is_admissible());
        assert_eq!(check.missing_role(), Some(ReceiptRole::ComputeVerifier));
    }

    #[test]
    fn divergent_output_is_fraud_evidence_not_admission() {
        let archive = sample_archive("pure");
        let verifier = key(11);
        let attestation = issue_compute_verifier_attestation(
            &verifier,
            "verifier-1",
            &archive,
            0,
            &blob_cid(b"not-the-real-output"),
            42,
        )
        .unwrap_or_else(|_| panic!("attestation issuance failed"));
        let registry = registry_with(&[("verifier-1", &key(11))]);
        let record = &archive.phases[0].record;
        let outcome = verify_compute_verifier_attestation(&registry, record, &attestation)
            .unwrap_or_else(|_| panic!("attestation verification failed"));
        match outcome {
            VerifierAttestationCheck::ContentFalse { evidence } => {
                assert_eq!(
                    evidence.asserted_output_bundle_cid,
                    blob_cid(b"not-the-real-output")
                );
                assert_eq!(
                    evidence.expected_output_bundle_cid,
                    record.outputs.output_bundle_cid
                );
            }
            VerifierAttestationCheck::Verified { .. } => {
                panic!("divergent attestation must not verify as content-true");
            }
        }
    }

    #[test]
    fn wrong_scope_witness_is_wrong_role() {
        let archive = sample_archive("pure");
        let gatherer = key(7);
        let issuer = Issuer::new("gatherer-1", gatherer, [5u8; 32], 10_000);
        let record = &archive.phases[0].record;
        let cid_bytes = record
            .phase_record_cid()
            .unwrap_or_else(|_| blob_cid(b"x"))
            .digest()
            .unwrap_or([0u8; 32]);
        let challenge = record.prev_phase_receipt_cid.digest().unwrap_or([0u8; 32]);
        let foreign = issuer
            .verify_present(&cid_bytes, challenge, "id-pcap/other/v1", ctx())
            .unwrap_or_else(|_| panic!("foreign receipt issuance failed"));
        let registry = registry_with(&[("gatherer-1", &key(7))]);
        let result = verify_gatherer_witness(&registry, record, &foreign, 500);
        assert!(matches!(
            result,
            Err(ReceiptBindingError::WrongRole {
                expected: ReceiptRole::GathererWitness,
                ..
            })
        ));
    }

    #[test]
    fn unbound_and_expired_witnesses_are_refused() {
        let archive = sample_archive("pure");
        let (witness, _) = issued_pair(&archive);
        let record = &archive.phases[0].record;
        let empty = BindingRegistry::new();
        assert!(verify_gatherer_witness(&empty, record, &witness, 500).is_err());
        let registry = registry_with(&[("gatherer-1", &key(7))]);
        let expired = verify_gatherer_witness(&registry, record, &witness, 2_000);
        assert!(matches!(
            expired,
            Err(ReceiptBindingError::Receipt(ReceiptError::Expired))
        ));
    }

    #[test]
    fn sign_time_refusal_for_impure_kernel() {
        let archive = sample_archive("impure-experimental");
        let gatherer = key(7);
        let issuer = Issuer::new("gatherer-1", gatherer, [5u8; 32], 10_000);
        let result = issue_gatherer_witness(&issuer, &archive, 0, ctx());
        assert!(matches!(
            result,
            Err(ReceiptBindingError::PurityViolation { phase: 0 })
        ));
        let verifier = key(11);
        let record = &archive.phases[0].record;
        let result = issue_compute_verifier_attestation(
            &verifier,
            "verifier-1",
            &archive,
            0,
            &record.outputs.output_bundle_cid.clone(),
            42,
        );
        assert!(matches!(
            result,
            Err(ReceiptBindingError::PurityViolation { phase: 0 })
        ));
    }

    #[test]
    fn garbage_and_trailing_bytes_invalidate_segment() {
        assert!(matches!(
            split_receipt_segment(&[0xFF, 0x00, 0x01]),
            Err(ReceiptBindingError::MalformedFrame(_))
        ));
        let archive = sample_archive("pure");
        let (witness, _) = issued_pair(&archive);
        let mut segment = encode_receipt_segment(&[ReceiptItem::B19(witness)]).unwrap_or_default();
        segment.push(0x00);
        assert!(matches!(
            split_receipt_segment(&segment),
            Err(ReceiptBindingError::MalformedFrame(_))
        ));
        // Truncated frame: declared by the domain but cut short.
        let truncated = &segment[..segment.len() - 10];
        assert!(split_receipt_segment(truncated).is_err());
    }

    #[test]
    fn tampered_statement_signature_is_refused() {
        let archive = sample_archive("pure");
        let (_, mut attestation) = issued_pair(&archive);
        attestation.statement.fuel_spent += 1;
        let registry = registry_with(&[("verifier-1", &key(11))]);
        let result =
            verify_compute_verifier_attestation(&registry, &archive.phases[0].record, &attestation);
        assert!(matches!(
            result,
            Err(ReceiptBindingError::Binding(BindingError::BadSignature))
        ));
    }

    #[test]
    fn fraud_evidence_blocks_admission_even_with_valid_roles() {
        let archive = sample_archive("pure");
        let (witness, honest_attestation) = issued_pair(&archive);
        let dissenting_verifier = key(19);
        let fraud_attestation = issue_compute_verifier_attestation(
            &dissenting_verifier,
            "verifier-2",
            &archive,
            0,
            &blob_cid(b"recomputed-divergent-output"),
            42,
        )
        .unwrap_or_else(|_| panic!("fraud attestation issuance failed"));
        let segment = encode_receipt_segment(&[
            ReceiptItem::B19(witness),
            ReceiptItem::VerifierAttestation(Box::new(honest_attestation)),
            ReceiptItem::VerifierAttestation(Box::new(fraud_attestation)),
        ])
        .unwrap_or_default();
        let registry = registry_with(&[
            ("gatherer-1", &key(7)),
            ("verifier-1", &key(11)),
            ("verifier-2", &key(19)),
        ]);
        let check = check_phase_receipts(&registry, &archive.phases[0].record, &segment, 500)
            .unwrap_or_else(|_| panic!("phase check failed"));
        assert_eq!(check.missing_role(), None);
        assert_eq!(check.fraud_evidence.len(), 1);
        assert!(
            !check.is_admissible(),
            "phase with valid fraud evidence must never be admissible"
        );
    }

    #[test]
    fn same_signer_cannot_satisfy_both_receipt_roles() {
        let archive = sample_archive("pure");
        let colluding = key(23);
        let issuer = Issuer::new("shared-host", colluding.clone(), [5u8; 32], 10_000);
        let witness = issue_gatherer_witness(&issuer, &archive, 0, ctx())
            .unwrap_or_else(|_| panic!("witness issuance failed"));
        let record = &archive.phases[0].record;
        let attestation = issue_compute_verifier_attestation(
            &colluding,
            "shared-host",
            &archive,
            0,
            &record.outputs.output_bundle_cid.clone(),
            record.runtime_profile.fuel_spent,
        )
        .unwrap_or_else(|_| panic!("attestation issuance failed"));
        let segment = encode_receipt_segment(&[
            ReceiptItem::B19(witness),
            ReceiptItem::VerifierAttestation(Box::new(attestation)),
        ])
        .unwrap_or_default();
        let registry = registry_with(&[("shared-host", &key(23))]);
        let check = check_phase_receipts(&registry, record, &segment, 500)
            .unwrap_or_else(|_| panic!("phase check failed"));
        assert_eq!(check.missing_role(), None);
        assert!(!check.has_distinct_role_signers());
        assert!(
            !check.is_admissible(),
            "same B05-bound signer must not satisfy both Gatherer Witness and Compute Verifier roles"
        );
    }

    #[test]
    fn duplicate_signer_receipts_in_segment_are_rejected() {
        let archive = sample_archive("pure");
        let (witness, attestation) = issued_pair(&archive);
        let registry = registry_with(&[("gatherer-1", &key(7)), ("verifier-1", &key(11))]);

        let dup_witness_seg = encode_receipt_segment(&[
            ReceiptItem::B19(witness.clone()),
            ReceiptItem::B19(witness),
            ReceiptItem::VerifierAttestation(Box::new(attestation.clone())),
        ])
        .unwrap_or_default();
        assert!(matches!(
            check_phase_receipts(&registry, &archive.phases[0].record, &dup_witness_seg, 500),
            Err(ReceiptBindingError::MalformedFrame(_))
        ));

        let (witness2, _) = issued_pair(&archive);
        let dup_verifier_seg = encode_receipt_segment(&[
            ReceiptItem::B19(witness2),
            ReceiptItem::VerifierAttestation(Box::new(attestation.clone())),
            ReceiptItem::VerifierAttestation(Box::new(attestation)),
        ])
        .unwrap_or_default();
        assert!(matches!(
            check_phase_receipts(&registry, &archive.phases[0].record, &dup_verifier_seg, 500),
            Err(ReceiptBindingError::MalformedFrame(_))
        ));
    }
}
