//! Boundary-tagged secret redaction and replay-attestation framing for
//! `ID-PCAP-v1` phase captures (#22910).
//!
//! A captured phase must be shareable without leaking the secrets that fed
//! it, yet still let the owner prove which input was used. The research
//! supplement (`doc/2026-12-11T10-25-00Z_research_supplement-pcap-redaction-replay-attestation`)
//! sets out the three rules this module encodes:
//!
//! 1. **Tag at the boundary, not after serialization.** A host import that
//!    handles a credential wraps it in [`SecretInput`] the moment it crosses
//!    into the capture path. [`CaptureWriter::capture`] turns a secret into a
//!    [`RedactionSentinel`] before anything is stored, so the capture record
//!    never holds the raw bytes and no regex scrub is needed afterwards.
//! 2. **Salted commitments.** A sentinel commits to
//!    `BLAKE3("id-pcap-redact-v1" || field_salt || raw_bytes)` with a random
//!    32-byte salt per field, so short secrets such as PINs cannot be found
//!    by a dictionary attack against the shared capture, while the owner who
//!    kept `(salt, raw_bytes)` can still open it with
//!    [`RedactionSentinel::opens_to`].
//! 3. **Unambiguous signing and reproducible replay.** Phase receipts are
//!    signed over the DSSE pre-authentication encoding ([`pae`]), and a
//!    cross-architecture replay verifier only accepts a [`ReplayProfile`]
//!    with Wasm NaN canonicalization, a fixed fuel ceiling and a pinned
//!    `SOURCE_DATE_EPOCH`.

use std::fmt;

use rand::RngExt as _;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Domain tag prefixed to every redaction commitment.
pub const REDACT_DOMAIN: &[u8] = b"id-pcap-redact-v1";

/// DSSE `payloadType` for an `ID-PCAP-v1` phase receipt.
pub const PHASE_RECEIPT_PAYLOAD_TYPE: &str = "application/vnd.id.pcap-receipt.v1+cbor";

/// Length of a per-field redaction salt, in bytes.
pub const SALT_LEN: usize = 32;

/// A secret value tagged at the host-import boundary.
///
/// The bytes are zeroed on drop and never printed: `Debug` shows only the
/// length, so a secret that reaches a log line or a panic message stays out
/// of it.
pub struct SecretInput {
    bytes: Zeroizing<Vec<u8>>,
}

impl SecretInput {
    /// Tags `bytes` as secret.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes: Zeroizing::new(bytes),
        }
    }

    /// Length of the secret in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether the secret is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The raw bytes, for the host code that must actually use the secret.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretInput(<{} bytes redacted>)", self.bytes.len())
    }
}

/// The random per-field salt the owner keeps to open a sentinel later.
///
/// Zeroed on drop and never printed, since salt plus a guessed secret is
/// enough to test the guess.
pub struct FieldSalt(Zeroizing<[u8; SALT_LEN]>);

impl FieldSalt {
    /// Draws a fresh salt from the thread RNG.
    #[must_use]
    pub fn random() -> Self {
        let mut salt = [0_u8; SALT_LEN];
        rand::rng().fill(&mut salt);
        Self(Zeroizing::new(salt))
    }

    /// Rebuilds a salt the owner stored earlier.
    #[must_use]
    pub fn from_bytes(bytes: [u8; SALT_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The salt bytes, for the owner's private store.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; SALT_LEN] {
        &self.0
    }
}

impl fmt::Debug for FieldSalt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FieldSalt(<redacted>)")
    }
}

fn commitment(salt: &FieldSalt, raw: &[u8]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(REDACT_DOMAIN);
    hasher.update(salt.as_bytes());
    hasher.update(raw);
    hasher.finalize()
}

/// What a capture stores in place of a secret field.
///
/// Serializes as `{"redacted": true, "commitment": "<64 hex>", "byte_len": N}`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SentinelWire", into = "SentinelWire")]
pub struct RedactionSentinel {
    commitment: [u8; 32],
    byte_len: u64,
}

impl RedactionSentinel {
    /// Commits to `secret` under `salt`.
    #[must_use]
    pub fn commit(secret: &SecretInput, salt: &FieldSalt) -> Self {
        Self {
            commitment: *commitment(salt, secret.expose()).as_bytes(),
            byte_len: u64::try_from(secret.len()).unwrap_or(u64::MAX),
        }
    }

    /// The commitment bytes.
    #[must_use]
    pub const fn commitment(&self) -> &[u8; 32] {
        &self.commitment
    }

    /// Length of the secret that was redacted.
    #[must_use]
    pub const fn byte_len(&self) -> u64 {
        self.byte_len
    }

    /// Whether `(salt, raw)` opens this sentinel. The digest comparison is
    /// constant-time.
    #[must_use]
    pub fn opens_to(&self, salt: &FieldSalt, raw: &[u8]) -> bool {
        u64::try_from(raw.len()).is_ok_and(|len| len == self.byte_len)
            && commitment(salt, raw) == blake3::Hash::from_bytes(self.commitment)
    }
}

impl fmt::Debug for RedactionSentinel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedactionSentinel")
            .field("commitment", &hex(&self.commitment))
            .field("byte_len", &self.byte_len)
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SentinelWire {
    redacted: bool,
    commitment: String,
    byte_len: u64,
}

impl From<RedactionSentinel> for SentinelWire {
    fn from(sentinel: RedactionSentinel) -> Self {
        Self {
            redacted: true,
            commitment: hex(&sentinel.commitment),
            byte_len: sentinel.byte_len,
        }
    }
}

impl TryFrom<SentinelWire> for RedactionSentinel {
    type Error = SentinelError;

    fn try_from(wire: SentinelWire) -> Result<Self, Self::Error> {
        if !wire.redacted {
            return Err(SentinelError::NotRedacted);
        }
        Ok(Self {
            commitment: unhex32(&wire.commitment).ok_or(SentinelError::BadCommitment)?,
            byte_len: wire.byte_len,
        })
    }
}

/// Why a stored sentinel was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SentinelError {
    /// The `redacted` marker was `false`.
    #[error("sentinel `redacted` marker must be true")]
    NotRedacted,
    /// The commitment was not 64 lowercase hex digits.
    #[error("sentinel commitment must be 64 lowercase hex digits")]
    BadCommitment,
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn unhex32(text: &str) -> Option<[u8; 32]> {
    const fn nibble(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        }
    }
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (slot, pair) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *slot = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(out)
}

/// One input as it crosses the host-import boundary into a capture.
#[derive(Debug)]
pub enum BoundaryInput {
    /// Public bytes, captured as they are.
    Public(Vec<u8>),
    /// A secret, which the capture only ever sees as a sentinel.
    Secret(SecretInput),
}

/// One field as a capture record stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapturedField {
    /// A redaction sentinel standing in for a secret.
    Redacted(RedactionSentinel),
    /// Public bytes, stored as they came in.
    Public(Vec<u8>),
}

/// The salt the owner must keep to open one redacted field later.
#[derive(Debug)]
pub struct OwnerOpening {
    /// Index of the field in the capture record.
    pub field: usize,
    /// The field's salt.
    pub salt: FieldSalt,
}

/// Builds a capture record from boundary inputs, redacting secrets as they
/// arrive.
#[derive(Debug, Default)]
pub struct CaptureWriter {
    fields: Vec<CapturedField>,
    openings: Vec<OwnerOpening>,
}

impl CaptureWriter {
    /// An empty record.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `input`, drawing a fresh salt when it is secret.
    pub fn capture(&mut self, input: BoundaryInput) {
        self.capture_with_salt(input, FieldSalt::random);
    }

    fn capture_with_salt(&mut self, input: BoundaryInput, salt: impl FnOnce() -> FieldSalt) {
        let field = match input {
            BoundaryInput::Public(bytes) => CapturedField::Public(bytes),
            BoundaryInput::Secret(secret) => {
                let salt = salt();
                let sentinel = RedactionSentinel::commit(&secret, &salt);
                self.openings.push(OwnerOpening {
                    field: self.fields.len(),
                    salt,
                });
                CapturedField::Redacted(sentinel)
            }
        };
        self.fields.push(field);
    }

    /// Splits into the shareable record and the owner's private openings.
    #[must_use]
    pub fn finish(self) -> (Vec<CapturedField>, Vec<OwnerOpening>) {
        (self.fields, self.openings)
    }
}

/// DSSE v1 pre-authentication encoding of `payload` under `payload_type`.
///
/// The layout is `"DSSEv1" SP LEN(type) SP type SP LEN(body) SP body`, with
/// lengths in ASCII decimal. Signing this instead of the raw payload binds the payload type
/// and the exact payload length, so no reordering or whitespace change can
/// make two different receipts share a signature.
#[must_use]
pub fn pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let type_len = payload_type.len().to_string();
    let body_len = payload.len().to_string();
    let mut out = Vec::with_capacity(
        10 + type_len.len() + payload_type.len() + body_len.len() + payload.len(),
    );
    out.extend_from_slice(b"DSSEv1 ");
    out.extend_from_slice(type_len.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.as_bytes());
    out.push(b' ');
    out.extend_from_slice(body_len.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload);
    out
}

/// The bytes a phase receipt's signature covers.
#[must_use]
pub fn phase_receipt_signing_bytes(receipt: &[u8]) -> Vec<u8> {
    pae(PHASE_RECEIPT_PAYLOAD_TYPE, receipt)
}

/// How a replay was run, as a verifier reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayProfile {
    /// Whether the Wasm engine canonicalized NaN bit patterns.
    pub nan_canonicalization: bool,
    /// The fixed fuel ceiling, if one was set.
    pub fuel_ceiling: Option<u64>,
    /// The pinned `SOURCE_DATE_EPOCH`, if one was set.
    pub source_date_epoch: Option<u64>,
}

/// Why a replay profile cannot back a cross-architecture attestation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "gap", rename_all = "snake_case")]
pub enum ReplayGap {
    /// NaN payload bits may differ between x86-64 and ARM64.
    NanNotCanonicalized,
    /// No fixed fuel ceiling, so traps can land at different points.
    NoFuelCeiling,
    /// No pinned `SOURCE_DATE_EPOCH`, so module digests can differ.
    SourceDateEpochUnpinned,
    /// The two runs used different fuel ceilings.
    FuelCeilingMismatch {
        /// The original run's ceiling.
        original: u64,
        /// The replay's ceiling.
        replay: u64,
    },
    /// The two runs pinned different `SOURCE_DATE_EPOCH` values.
    SourceDateEpochMismatch {
        /// The original run's epoch.
        original: u64,
        /// The replay's epoch.
        replay: u64,
    },
}

impl ReplayProfile {
    /// The gaps that stop this one run from being bit-exact across
    /// architectures, in a fixed order. Empty means it qualifies.
    #[must_use]
    pub fn gaps(&self) -> Vec<ReplayGap> {
        let mut gaps = Vec::new();
        if !self.nan_canonicalization {
            gaps.push(ReplayGap::NanNotCanonicalized);
        }
        if matches!(self.fuel_ceiling, None | Some(0)) {
            gaps.push(ReplayGap::NoFuelCeiling);
        }
        if self.source_date_epoch.is_none() {
            gaps.push(ReplayGap::SourceDateEpochUnpinned);
        }
        gaps
    }

    /// The gaps that stop `replay` from attesting `self` across
    /// architectures: each run's own gaps, then any ceiling or epoch the two
    /// runs disagree on.
    #[must_use]
    pub fn replay_gaps(&self, replay: &Self) -> Vec<ReplayGap> {
        let mut gaps = self.gaps();
        for gap in replay.gaps() {
            if !gaps.contains(&gap) {
                gaps.push(gap);
            }
        }
        if let (Some(original), Some(other)) = (self.fuel_ceiling, replay.fuel_ceiling)
            && original != other
        {
            gaps.push(ReplayGap::FuelCeilingMismatch {
                original,
                replay: other,
            });
        }
        if let (Some(original), Some(other)) = (self.source_date_epoch, replay.source_date_epoch)
            && original != other
        {
            gaps.push(ReplayGap::SourceDateEpochMismatch {
                original,
                replay: other,
            });
        }
        gaps
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn salt(byte: u8) -> FieldSalt {
        FieldSalt::from_bytes([byte; SALT_LEN])
    }

    #[test]
    fn sentinel_opens_only_with_its_salt_and_bytes() {
        let secret = SecretInput::new(b"1234".to_vec());
        let sentinel = RedactionSentinel::commit(&secret, &salt(7));
        assert!(sentinel.opens_to(&salt(7), b"1234"));
        assert!(!sentinel.opens_to(&salt(8), b"1234"));
        assert!(!sentinel.opens_to(&salt(7), b"1235"));
        assert!(!sentinel.opens_to(&salt(7), b"12345"));
        assert_eq!(sentinel.byte_len(), 4);
    }

    #[test]
    fn commitment_matches_the_documented_construction() {
        let mut preimage = b"id-pcap-redact-v1".to_vec();
        preimage.extend_from_slice(&[3; SALT_LEN]);
        preimage.extend_from_slice(b"token");
        let sentinel = RedactionSentinel::commit(&SecretInput::new(b"token".to_vec()), &salt(3));
        assert_eq!(sentinel.commitment(), blake3::hash(&preimage).as_bytes());
    }

    #[test]
    fn different_salts_hide_equal_secrets() {
        let secret = SecretInput::new(b"0000".to_vec());
        let a = RedactionSentinel::commit(&secret, &FieldSalt::random());
        let b = RedactionSentinel::commit(&secret, &FieldSalt::random());
        assert_ne!(a.commitment(), b.commitment());
    }

    #[test]
    fn sentinel_wire_form_round_trips_and_refuses_bad_input() {
        let sentinel = RedactionSentinel::commit(&SecretInput::new(b"pw".to_vec()), &salt(1));
        let json = serde_json::to_value(&sentinel).unwrap();
        assert_eq!(json["redacted"], true);
        assert_eq!(json["byte_len"], 2);
        assert_eq!(json["commitment"].as_str().unwrap().len(), 64);
        let back: RedactionSentinel = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, sentinel);

        let mut not_redacted = json.clone();
        not_redacted["redacted"] = false.into();
        assert!(serde_json::from_value::<RedactionSentinel>(not_redacted).is_err());
        let mut upper = json.clone();
        upper["commitment"] = json["commitment"].as_str().unwrap().to_uppercase().into();
        assert!(serde_json::from_value::<RedactionSentinel>(upper).is_err());
        let mut short = json;
        short["commitment"] = "ab".into();
        assert!(serde_json::from_value::<RedactionSentinel>(short).is_err());
    }

    #[test]
    fn writer_never_stores_secret_bytes() {
        let mut writer = CaptureWriter::new();
        writer.capture(BoundaryInput::Public(b"GET /feed".to_vec()));
        writer.capture_with_salt(
            BoundaryInput::Secret(SecretInput::new(b"Bearer s3cr3t".to_vec())),
            || salt(9),
        );
        let (fields, openings) = writer.finish();
        let shared = serde_json::to_string(&fields).unwrap();
        assert!(!shared.contains("s3cr3t"));
        let secret_json = serde_json::to_string(b"Bearer s3cr3t".as_slice()).unwrap();
        assert!(!shared.contains(secret_json.trim_matches(['[', ']'])));
        assert_eq!(fields[0], CapturedField::Public(b"GET /feed".to_vec()));
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0].field, 1);
        let CapturedField::Redacted(sentinel) = &fields[1] else {
            panic!("secret field was not redacted");
        };
        assert!(sentinel.opens_to(&openings[0].salt, b"Bearer s3cr3t"));
        let back: Vec<CapturedField> = serde_json::from_str(&shared).unwrap();
        assert_eq!(back, fields);
    }

    #[test]
    fn debug_output_hides_secrets_and_salts() {
        let secret = SecretInput::new(b"hunter2".to_vec());
        assert_eq!(format!("{secret:?}"), "SecretInput(<7 bytes redacted>)");
        let shown = format!("{:?}", salt(0xab));
        assert!(!shown.contains("171") && !shown.contains("ab,"));
        let input = BoundaryInput::Secret(secret);
        assert!(!format!("{input:?}").contains("hunter2"));
    }

    #[test]
    fn pae_matches_the_dsse_spec_example() {
        // Test vector from the DSSE protocol document.
        assert_eq!(
            pae("http://example.com/HelloWorld", b"hello world"),
            b"DSSEv1 29 http://example.com/HelloWorld 11 hello world".to_vec()
        );
        assert_eq!(pae("", b""), b"DSSEv1 0  0 ".to_vec());
    }

    #[test]
    fn pae_separates_type_from_body() {
        assert_ne!(pae("a b", b"c"), pae("a", b"b c"));
        let signed = phase_receipt_signing_bytes(b"\x01\x02");
        assert!(signed.starts_with(b"DSSEv1 39 application/vnd.id.pcap-receipt.v1+cbor 2 "));
        assert!(signed.ends_with(b"\x01\x02"));
    }

    #[test]
    fn replay_profile_needs_nan_fuel_and_epoch() {
        let pinned = ReplayProfile {
            nan_canonicalization: true,
            fuel_ceiling: Some(1_000_000),
            source_date_epoch: Some(1_700_000_000),
        };
        assert_eq!(pinned.gaps(), Vec::new());
        assert_eq!(pinned.replay_gaps(&pinned), Vec::new());

        let loose = ReplayProfile {
            nan_canonicalization: false,
            fuel_ceiling: None,
            source_date_epoch: None,
        };
        assert_eq!(
            loose.gaps(),
            vec![
                ReplayGap::NanNotCanonicalized,
                ReplayGap::NoFuelCeiling,
                ReplayGap::SourceDateEpochUnpinned
            ]
        );
        assert_eq!(pinned.replay_gaps(&loose), loose.gaps());
    }

    #[test]
    fn replay_profile_flags_disagreeing_runs() {
        let original = ReplayProfile {
            nan_canonicalization: true,
            fuel_ceiling: Some(10),
            source_date_epoch: Some(1),
        };
        let replay = ReplayProfile {
            fuel_ceiling: Some(20),
            source_date_epoch: Some(2),
            ..original
        };
        assert_eq!(
            original.replay_gaps(&replay),
            vec![
                ReplayGap::FuelCeilingMismatch {
                    original: 10,
                    replay: 20
                },
                ReplayGap::SourceDateEpochMismatch {
                    original: 1,
                    replay: 2
                }
            ]
        );
        let json = serde_json::to_value(ReplayGap::FuelCeilingMismatch {
            original: 10,
            replay: 20,
        })
        .unwrap();
        assert_eq!(json["gap"], "fuel_ceiling_mismatch");
    }

    #[test]
    fn zero_fuel_ceiling_is_reported_as_missing_fuel_ceiling() {
        let zero_fuel = ReplayProfile {
            nan_canonicalization: true,
            fuel_ceiling: Some(0),
            source_date_epoch: Some(1_700_000_000),
        };
        assert_eq!(zero_fuel.gaps(), vec![ReplayGap::NoFuelCeiling]);

        let valid = ReplayProfile {
            nan_canonicalization: true,
            fuel_ceiling: Some(1_000_000),
            source_date_epoch: Some(1_700_000_000),
        };
        assert!(
            zero_fuel
                .replay_gaps(&valid)
                .contains(&ReplayGap::NoFuelCeiling)
        );
        assert!(
            valid
                .replay_gaps(&zero_fuel)
                .contains(&ReplayGap::NoFuelCeiling)
        );
    }

    #[test]
    fn replay_profile_and_sentinel_reject_unknown_serde_fields() {
        let profile = ReplayProfile {
            nan_canonicalization: true,
            fuel_ceiling: Some(1_000_000),
            source_date_epoch: Some(1_700_000_000),
        };
        let mut profile_val = serde_json::to_value(profile).unwrap();
        assert_eq!(
            serde_json::from_value::<ReplayProfile>(profile_val.clone()).unwrap(),
            profile
        );
        profile_val
            .as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<ReplayProfile>(profile_val).is_err());

        let salt = FieldSalt::from_bytes([7u8; SALT_LEN]);
        let secret = SecretInput::new(b"redacted-sample".to_vec());
        let sentinel = RedactionSentinel::commit(&secret, &salt);
        let mut sentinel_val = serde_json::to_value(&sentinel).unwrap();
        sentinel_val
            .as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<RedactionSentinel>(sentinel_val).is_err());
    }
}
