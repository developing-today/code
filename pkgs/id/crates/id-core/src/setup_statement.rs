//! Native-setup genesis artefacts: the signed `RecoverySet` and the
//! setup statement (#20411; design #5884 §§4–8, #5888 §3.3).
//!
//! A native ID is born from exactly two signed objects, in this order:
//!
//! 1. the **setup statement**, the genesis self-certificate (`prev: null`)
//!    that commits to the recovery set by hash, and
//! 2. the **`RecoverySet`, generation 1**: the ten slot commitments from
//!    [`crate::recovery_codes`], signed by the identity key.
//!
//! Both are public: they hold no secret, and the service (when one is
//! involved) stores them like any other signed ID-graph object.
//!
//! # Encodings
//!
//! Both objects are maps in the repo's canonical CBOR profile
//! ([`crate::canonical_cbor`]), every field critical: a reader refuses
//! a field it does not know rather than act on part of an artefact.
//!
//! ```text
//! recovery_set_hash = SHA-256( canonical_cbor(RecoverySet) )
//! set_sig           = Ed25519( identity, "id-recovery-set/v1\0" || canonical_cbor(RecoverySet) )
//! setup_hash        = SHA-256( "id-setup-v1" || canonical_cbor(SetupStatement) )
//! setup_sig         = Ed25519( identity, "id-setup-v1" || setup_hash )
//! ```
//!
//! The `"id-setup-v1"` prefix on both the setup hash and its signature,
//! and the distinct recovery-set domain, mean neither signature verifies
//! as the other or as any other ID-graph signature (#5884 §4).
//!
//! `created_at` is advisory and day-granular in every published form
//! (#5884 §4, §12): it is the Unix time of the start of a UTC day, and a
//! reader refuses any other value. Order comes from the signed chain.
//!
//! [`verify_setup`] runs the five offline checks of #5884 §8, and
//! [`GenesisIndex`] holds invariant 6 (one genesis per identity).
//!
//! # Genesis record
//!
//! A publisher stores both artefacts as one canonical CBOR map, the
//! genesis record ([`GenesisArtefacts::to_record_bytes`]). Each object
//! keeps its own canonical encoding inside it as a byte string, so the
//! hashes and signatures are checked over exactly the bytes that were
//! signed:
//!
//! ```text
//! { "version": 1,
//!   "setup": bstr(canonical_cbor(SetupStatement)), "setup_hash": bstr(32), "setup_sig": bstr(64),
//!   "recovery_set": bstr(canonical_cbor(RecoverySet)), "recovery_set_sig": bstr(64) }
//! ```
//!
//! This record is this repo's choice; #5884 and #5888 fix the two
//! objects but not a combined wire form.

use std::collections::HashMap;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SLOT_COUNT, RecoveryCommitment};

/// Domain prefix of the setup hash and of the setup signature.
pub const SETUP_DOMAIN: &[u8] = b"id-setup-v1";
/// The `ceremony` value of a native setup statement.
pub const SETUP_CEREMONY: &str = "native-setup-v1";
/// The only setup-statement `version` this reader knows.
pub const SETUP_STATEMENT_VERSION: u64 = 1;
/// Domain prefix of a `RecoverySet` signature.
pub const RECOVERY_SET_DOMAIN: &[u8] = b"id-recovery-set/v1\0";
/// The only `RecoverySet` `version` this reader knows.
pub const RECOVERY_SET_VERSION: u64 = 1;
/// The generation of the set that a setup publishes.
pub const GENESIS_SET_GENERATION: u64 = 1;
/// Seconds in a UTC day, the granularity of `created_at`.
pub const SECONDS_PER_DAY: u64 = 86_400;
/// The only genesis-record `version` this reader knows.
pub const GENESIS_RECORD_VERSION: u64 = 1;

const GENESIS_RECORD_FIELDS: &[&str] = &[
    "recovery_set",
    "recovery_set_sig",
    "setup",
    "setup_hash",
    "setup_sig",
    "version",
];

const RECOVERY_SET_FIELDS: &[&str] = &[
    "created_at",
    "identity",
    "set_generation",
    "slots",
    "version",
];
const SETUP_FIELDS: &[&str] = &[
    "ceremony",
    "created_at",
    "custody_variant",
    "identity",
    "prev",
    "recovery_set",
    "version",
];

/// Why a setup artefact could not be built, decoded or verified.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    /// The bytes are not in the canonical CBOR profile.
    #[error("not canonical CBOR: {0}")]
    Encoding(CborError),
    /// The artefact is not a map.
    #[error("artefact is not a map")]
    NotAMap,
    /// A field this reader does not know (every field is critical).
    #[error("unknown field {0:?}")]
    UnknownField(String),
    /// A required field is absent.
    #[error("missing field {0:?}")]
    MissingField(&'static str),
    /// A field has the wrong type or shape.
    #[error("field {0:?} is malformed")]
    MalformedField(&'static str),
    /// A `version` this reader does not know.
    #[error("unsupported version {0}")]
    UnsupportedVersion(u64),
    /// A `ceremony` other than [`SETUP_CEREMONY`].
    #[error("unknown ceremony {0:?}")]
    UnknownCeremony(String),
    /// A `custody_variant` other than a, b, c or d-ready.
    #[error("unknown custody variant {0:?}")]
    UnknownCustodyVariant(String),
    /// `created_at` is not the start of a UTC day.
    #[error("created_at {0} is not day-granular")]
    NotDayGranular(u64),
    /// `set_generation` is zero.
    #[error("set generation must be at least 1")]
    ZeroGeneration,
    /// The signing key is not the identity key the artefact names.
    #[error("signing key is not the identity key")]
    WrongKey,
}

impl From<CborError> for SetupError {
    fn from(err: CborError) -> Self {
        Self::Encoding(err)
    }
}

/// Which parent (#5684) custody variant the user chose at setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CustodyVariant {
    /// (a) service custody, entered only through #5886's enrolment.
    A,
    /// (b) device-local custody.
    B,
    /// (c) the third parent variant.
    C,
    /// (d) ready for pseudo-login delegation after genesis.
    DReady,
}

impl CustodyVariant {
    /// The wire form: `a`, `b`, `c` or `d-ready`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::B => "b",
            Self::C => "c",
            Self::DReady => "d-ready",
        }
    }

    /// Parse the wire form.
    pub fn parse(text: &str) -> Result<Self, SetupError> {
        match text {
            "a" => Ok(Self::A),
            "b" => Ok(Self::B),
            "c" => Ok(Self::C),
            "d-ready" => Ok(Self::DReady),
            other => Err(SetupError::UnknownCustodyVariant(other.to_owned())),
        }
    }
}

/// An advisory, day-granular creation time: Unix seconds at the start
/// of a UTC day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdvisoryDay(u64);

impl AdvisoryDay {
    /// The day containing `unix_seconds`, rounded down.
    pub const fn containing(unix_seconds: u64) -> Self {
        Self(unix_seconds - unix_seconds % SECONDS_PER_DAY)
    }

    /// A published value: refused unless it is already a day start.
    pub const fn from_published(unix_seconds: u64) -> Result<Self, SetupError> {
        if unix_seconds.is_multiple_of(SECONDS_PER_DAY) {
            Ok(Self(unix_seconds))
        } else {
            Err(SetupError::NotDayGranular(unix_seconds))
        }
    }

    /// The day start in Unix seconds.
    pub const fn unix_seconds(self) -> u64 {
        self.0
    }
}

/// The #5888 recovery set: the identity, its generation and the ten
/// slot commitments. Never holds a code or a recovery key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoverySet {
    /// The identity public key (the 32-byte identity id).
    pub identity: [u8; 32],
    /// Monotonic, predecessor-linked; 1 for the set a setup publishes.
    pub set_generation: u64,
    /// `SHA-256(recovery_pk_i)` for slots 0..=9, in slot order.
    pub slots: [RecoveryCommitment; RECOVERY_SLOT_COUNT],
    /// Advisory creation day.
    pub created_at: AdvisoryDay,
}

impl RecoverySet {
    /// The generation-1 set for freshly generated codes.
    pub const fn genesis(
        identity: [u8; 32],
        codes: &GeneratedRecoveryCodes,
        created_at: AdvisoryDay,
    ) -> Self {
        Self {
            identity,
            set_generation: GENESIS_SET_GENERATION,
            slots: *codes.commitments(),
            created_at,
        }
    }

    fn to_value(&self) -> Value {
        Value::Map(vec![
            (text("version"), Value::UInt(RECOVERY_SET_VERSION)),
            (text("identity"), Value::Bytes(self.identity.to_vec())),
            (text("set_generation"), Value::UInt(self.set_generation)),
            (
                text("slots"),
                Value::Array(
                    self.slots
                        .iter()
                        .map(|slot| Value::Bytes(slot.0.to_vec()))
                        .collect(),
                ),
            ),
            (
                text("created_at"),
                Value::UInt(self.created_at.unix_seconds()),
            ),
        ])
    }

    /// The canonical CBOR encoding.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, SetupError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// `SHA-256(canonical_cbor(set))`: the commitment a setup statement
    /// carries in its `recovery_set` field.
    pub fn hash(&self) -> Result<[u8; 32], SetupError> {
        Ok(Sha256::digest(self.canonical_bytes()?).into())
    }

    /// `"id-recovery-set/v1\0" || canonical_cbor(set)`.
    pub fn signing_bytes(&self) -> Result<Vec<u8>, SetupError> {
        let body = self.canonical_bytes()?;
        let mut out = Vec::with_capacity(RECOVERY_SET_DOMAIN.len() + body.len());
        out.extend_from_slice(RECOVERY_SET_DOMAIN);
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Sign with the identity key the set names.
    pub fn sign(self, identity_key: &SigningKey) -> Result<SignedRecoverySet, SetupError> {
        if identity_key.verifying_key().to_bytes() != self.identity {
            return Err(SetupError::WrongKey);
        }
        let signature = identity_key.sign(&self.signing_bytes()?).to_bytes();
        Ok(SignedRecoverySet {
            set: self,
            signature,
        })
    }

    /// Strictly decode a canonical encoding.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, SetupError> {
        let fields = Fields::decode(bytes, RECOVERY_SET_FIELDS)?;
        let version = fields.uint("version")?;
        if version != RECOVERY_SET_VERSION {
            return Err(SetupError::UnsupportedVersion(version));
        }
        let set_generation = fields.uint("set_generation")?;
        if set_generation == 0 {
            return Err(SetupError::ZeroGeneration);
        }
        let Value::Array(items) = fields.get("slots")? else {
            return Err(SetupError::MalformedField("slots"));
        };
        if items.len() != RECOVERY_SLOT_COUNT {
            return Err(SetupError::MalformedField("slots"));
        }
        let mut slots = [RecoveryCommitment([0; 32]); RECOVERY_SLOT_COUNT];
        for (slot, item) in slots.iter_mut().zip(items) {
            *slot = RecoveryCommitment(bytes32(item).ok_or(SetupError::MalformedField("slots"))?);
        }
        Ok(Self {
            identity: fields.bytes32("identity")?,
            set_generation,
            slots,
            created_at: AdvisoryDay::from_published(fields.uint("created_at")?)?,
        })
    }
}

/// A recovery set with the identity key's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedRecoverySet {
    /// The set.
    pub set: RecoverySet,
    /// Ed25519 over [`RecoverySet::signing_bytes`].
    pub signature: [u8; 64],
}

impl SignedRecoverySet {
    /// Whether the signature verifies against the identity the set names.
    pub fn signature_verifies(&self) -> bool {
        self.set
            .signing_bytes()
            .is_ok_and(|message| verify(&self.set.identity, &message, &self.signature))
    }
}

/// The #5884 §4 genesis self-certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupStatement {
    /// The identity public key (the 32-byte identity id).
    pub identity: [u8; 32],
    /// The custody variant the user chose.
    pub custody_variant: CustodyVariant,
    /// [`RecoverySet::hash`] of the generation-1 set.
    pub recovery_set: [u8; 32],
    /// `None` is the genesis marker; anything else is not a setup.
    pub prev: Option<[u8; 32]>,
    /// Advisory creation day.
    pub created_at: AdvisoryDay,
}

impl SetupStatement {
    /// The genesis statement for `set`.
    pub fn genesis(
        custody_variant: CustodyVariant,
        set: &RecoverySet,
        created_at: AdvisoryDay,
    ) -> Result<Self, SetupError> {
        Ok(Self {
            identity: set.identity,
            custody_variant,
            recovery_set: set.hash()?,
            prev: None,
            created_at,
        })
    }

    fn to_value(&self) -> Value {
        Value::Map(vec![
            (text("version"), Value::UInt(SETUP_STATEMENT_VERSION)),
            (text("identity"), Value::Bytes(self.identity.to_vec())),
            (text("ceremony"), text(SETUP_CEREMONY)),
            (text("custody_variant"), text(self.custody_variant.as_str())),
            (
                text("recovery_set"),
                Value::Bytes(self.recovery_set.to_vec()),
            ),
            (
                text("prev"),
                self.prev
                    .map_or(Value::Null, |prev| Value::Bytes(prev.to_vec())),
            ),
            (
                text("created_at"),
                Value::UInt(self.created_at.unix_seconds()),
            ),
        ])
    }

    /// The canonical CBOR encoding.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, SetupError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// `SHA-256("id-setup-v1" || canonical_cbor(statement))`.
    pub fn setup_hash(&self) -> Result<[u8; 32], SetupError> {
        let mut hasher = Sha256::new();
        hasher.update(SETUP_DOMAIN);
        hasher.update(self.canonical_bytes()?);
        Ok(hasher.finalize().into())
    }

    /// Sign with the identity key the statement names.
    pub fn sign(self, identity_key: &SigningKey) -> Result<SignedSetupStatement, SetupError> {
        if identity_key.verifying_key().to_bytes() != self.identity {
            return Err(SetupError::WrongKey);
        }
        let setup_hash = self.setup_hash()?;
        let signature = identity_key
            .sign(&setup_signing_bytes(&setup_hash))
            .to_bytes();
        Ok(SignedSetupStatement {
            statement: self,
            setup_hash,
            signature,
        })
    }

    /// Strictly decode a canonical encoding.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, SetupError> {
        let fields = Fields::decode(bytes, SETUP_FIELDS)?;
        let version = fields.uint("version")?;
        if version != SETUP_STATEMENT_VERSION {
            return Err(SetupError::UnsupportedVersion(version));
        }
        let ceremony = fields.text("ceremony")?;
        if ceremony != SETUP_CEREMONY {
            return Err(SetupError::UnknownCeremony(ceremony.to_owned()));
        }
        let prev = match fields.get("prev")? {
            Value::Null => None,
            other => Some(bytes32(other).ok_or(SetupError::MalformedField("prev"))?),
        };
        Ok(Self {
            identity: fields.bytes32("identity")?,
            custody_variant: CustodyVariant::parse(fields.text("custody_variant")?)?,
            recovery_set: fields.bytes32("recovery_set")?,
            prev,
            created_at: AdvisoryDay::from_published(fields.uint("created_at")?)?,
        })
    }
}

/// A setup statement as published: the statement, its `setup_hash` and
/// the identity key's signature over `"id-setup-v1" || setup_hash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedSetupStatement {
    /// The statement.
    pub statement: SetupStatement,
    /// The published `setup_hash`.
    pub setup_hash: [u8; 32],
    /// Ed25519 over `"id-setup-v1" || setup_hash`.
    pub signature: [u8; 64],
}

/// The two genesis artefacts, signed in ceremony order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenesisArtefacts {
    /// Signed first.
    pub setup: SignedSetupStatement,
    /// Signed second, and published before the identity is presented
    /// as created (#5888 §9).
    pub recovery_set: SignedRecoverySet,
}

impl GenesisArtefacts {
    /// Build and sign both artefacts for a new identity: the setup
    /// statement first, then the generation-1 recovery set (#5884 §5).
    pub fn sign(
        identity_key: &SigningKey,
        custody_variant: CustodyVariant,
        codes: &GeneratedRecoveryCodes,
        created_at: AdvisoryDay,
    ) -> Result<Self, SetupError> {
        let set = RecoverySet::genesis(identity_key.verifying_key().to_bytes(), codes, created_at);
        let setup =
            SetupStatement::genesis(custody_variant, &set, created_at)?.sign(identity_key)?;
        let recovery_set = set.sign(identity_key)?;
        Ok(Self {
            setup,
            recovery_set,
        })
    }

    /// Run the #5884 §8 offline checks on both artefacts.
    pub fn verify(&self) -> Result<VerifiedSetup, SetupCheckFailure> {
        verify_setup(&self.setup, &self.recovery_set)
    }

    /// The genesis record: both artefacts with their hash and signatures,
    /// the unit a publisher stores (see [`GENESIS_RECORD_VERSION`]).
    pub fn to_record_bytes(&self) -> Result<Vec<u8>, SetupError> {
        let value = Value::Map(vec![
            (text("version"), Value::UInt(GENESIS_RECORD_VERSION)),
            (
                text("setup"),
                Value::Bytes(self.setup.statement.canonical_bytes()?),
            ),
            (
                text("setup_hash"),
                Value::Bytes(self.setup.setup_hash.to_vec()),
            ),
            (
                text("setup_sig"),
                Value::Bytes(self.setup.signature.to_vec()),
            ),
            (
                text("recovery_set"),
                Value::Bytes(self.recovery_set.set.canonical_bytes()?),
            ),
            (
                text("recovery_set_sig"),
                Value::Bytes(self.recovery_set.signature.to_vec()),
            ),
        ]);
        Ok(encode_canonical(&value)?)
    }

    /// Strictly decode a genesis record. Decoding checks shape only:
    /// call [`Self::verify`] before trusting what it says.
    pub fn from_record_bytes(bytes: &[u8]) -> Result<Self, SetupError> {
        let fields = Fields::decode(bytes, GENESIS_RECORD_FIELDS)?;
        let version = fields.uint("version")?;
        if version != GENESIS_RECORD_VERSION {
            return Err(SetupError::UnsupportedVersion(version));
        }
        let statement = SetupStatement::from_canonical_bytes(fields.bytes("setup")?)?;
        let set = RecoverySet::from_canonical_bytes(fields.bytes("recovery_set")?)?;
        Ok(Self {
            setup: SignedSetupStatement {
                statement,
                setup_hash: fields.bytes32("setup_hash")?,
                signature: fields.bytes64("setup_sig")?,
            },
            recovery_set: SignedRecoverySet {
                set,
                signature: fields.bytes64("recovery_set_sig")?,
            },
        })
    }
}

/// The first of the #5884 §8 checks that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SetupCheckFailure {
    /// Check 1: the published `setup_hash` is not the recomputed one.
    #[error("setup_hash does not match the statement")]
    SetupHashMismatch,
    /// Check 2: `setup_sig` does not verify against the identity key.
    #[error("setup signature does not verify")]
    BadSetupSignature,
    /// Check 3: `prev` is not null.
    #[error("statement is not a genesis (prev is set)")]
    NotGenesis,
    /// Check 4: the recovery set is not the one the statement commits to.
    #[error("recovery set does not match the statement's commitment")]
    RecoverySetMismatch,
    /// Check 5: the set's own signature does not verify.
    #[error("recovery set signature does not verify")]
    BadRecoverySetSignature,
    /// Check 5: the set is not generation 1.
    #[error("recovery set is not generation 1")]
    NotFirstGeneration,
    /// The artefacts could not be encoded.
    #[error("artefact encoding failed")]
    Encoding,
}

/// A setup that passed all five checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedSetup {
    /// The identity that now exists.
    pub identity: [u8; 32],
    /// Its genesis `setup_hash`.
    pub setup_hash: [u8; 32],
}

/// The #5884 §8 offline verification: all five checks pass, or the
/// setup is not valid. No server attestation substitutes for a check.
pub fn verify_setup(
    setup: &SignedSetupStatement,
    recovery_set: &SignedRecoverySet,
) -> Result<VerifiedSetup, SetupCheckFailure> {
    let statement = &setup.statement;
    let recomputed = statement
        .setup_hash()
        .map_err(|_err| SetupCheckFailure::Encoding)?;
    if recomputed != setup.setup_hash {
        return Err(SetupCheckFailure::SetupHashMismatch);
    }
    if !verify(
        &statement.identity,
        &setup_signing_bytes(&recomputed),
        &setup.signature,
    ) {
        return Err(SetupCheckFailure::BadSetupSignature);
    }
    if statement.prev.is_some() {
        return Err(SetupCheckFailure::NotGenesis);
    }
    let set_hash = recovery_set
        .set
        .hash()
        .map_err(|_err| SetupCheckFailure::Encoding)?;
    if set_hash != statement.recovery_set || recovery_set.set.identity != statement.identity {
        return Err(SetupCheckFailure::RecoverySetMismatch);
    }
    if !recovery_set.signature_verifies() {
        return Err(SetupCheckFailure::BadRecoverySetSignature);
    }
    if recovery_set.set.set_generation != GENESIS_SET_GENERATION {
        return Err(SetupCheckFailure::NotFirstGeneration);
    }
    Ok(VerifiedSetup {
        identity: statement.identity,
        setup_hash: recomputed,
    })
}

/// Why [`GenesisIndex::admit`] refused a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GenesisRejection {
    /// The artefacts failed a #5884 §8 check.
    #[error("setup is not valid: {0}")]
    Invalid(SetupCheckFailure),
    /// The identity already has a different genesis (#5884 §7 inv. 6).
    #[error("identity already has a genesis")]
    SecondGenesis {
        /// The genesis already admitted.
        existing: [u8; 32],
    },
}

/// The verifier-side record of admitted geneses: at most one per
/// identity (#5884 §7 invariant 6). Re-admitting the same genesis is
/// idempotent; a different one for the same identity is refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenesisIndex {
    by_identity: HashMap<[u8; 32], [u8; 32]>,
}

impl GenesisIndex {
    /// An empty index.
    pub fn new() -> Self {
        Self::default()
    }

    /// Verify and admit a setup.
    pub fn admit(
        &mut self,
        setup: &SignedSetupStatement,
        recovery_set: &SignedRecoverySet,
    ) -> Result<VerifiedSetup, GenesisRejection> {
        let verified = verify_setup(setup, recovery_set).map_err(GenesisRejection::Invalid)?;
        match self.by_identity.get(&verified.identity) {
            Some(existing) if *existing != verified.setup_hash => {
                Err(GenesisRejection::SecondGenesis {
                    existing: *existing,
                })
            }
            Some(_) => Ok(verified),
            None => {
                self.by_identity
                    .insert(verified.identity, verified.setup_hash);
                Ok(verified)
            }
        }
    }

    /// The admitted genesis `setup_hash` for `identity`, if any.
    pub fn genesis_of(&self, identity: &[u8; 32]) -> Option<[u8; 32]> {
        self.by_identity.get(identity).copied()
    }
}

fn setup_signing_bytes(setup_hash: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(SETUP_DOMAIN.len() + setup_hash.len());
    out.extend_from_slice(SETUP_DOMAIN);
    out.extend_from_slice(setup_hash);
    out
}

fn verify(identity: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    VerifyingKey::from_bytes(identity).is_ok_and(|key| {
        key.verify_strict(message, &Signature::from_bytes(signature))
            .is_ok()
    })
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn bytes32(value: &Value) -> Option<[u8; 32]> {
    match value {
        Value::Bytes(bytes) => bytes.as_slice().try_into().ok(),
        _ => None,
    }
}

/// A decoded artefact map whose every key is known.
struct Fields(Vec<(String, Value)>);

impl Fields {
    fn decode(bytes: &[u8], known: &[&str]) -> Result<Self, SetupError> {
        let Value::Map(entries) = decode_canonical(bytes)? else {
            return Err(SetupError::NotAMap);
        };
        let mut fields = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            let Value::Text(name) = key else {
                return Err(SetupError::NotAMap);
            };
            if !known.contains(&name.as_str()) {
                return Err(SetupError::UnknownField(name));
            }
            fields.push((name, value));
        }
        Ok(Self(fields))
    }

    fn get(&self, name: &'static str) -> Result<&Value, SetupError> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
            .ok_or(SetupError::MissingField(name))
    }

    fn uint(&self, name: &'static str) -> Result<u64, SetupError> {
        match self.get(name)? {
            Value::UInt(n) => Ok(*n),
            _ => Err(SetupError::MalformedField(name)),
        }
    }

    fn text(&self, name: &'static str) -> Result<&str, SetupError> {
        match self.get(name)? {
            Value::Text(t) => Ok(t.as_str()),
            _ => Err(SetupError::MalformedField(name)),
        }
    }

    fn bytes32(&self, name: &'static str) -> Result<[u8; 32], SetupError> {
        bytes32(self.get(name)?).ok_or(SetupError::MalformedField(name))
    }

    fn bytes(&self, name: &'static str) -> Result<&[u8], SetupError> {
        match self.get(name)? {
            Value::Bytes(bytes) => Ok(bytes.as_slice()),
            _ => Err(SetupError::MalformedField(name)),
        }
    }

    fn bytes64(&self, name: &'static str) -> Result<[u8; 64], SetupError> {
        self.bytes(name)?
            .try_into()
            .map_err(|_err| SetupError::MalformedField(name))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::recovery_codes::RecoverySlot;
    use proptest::prelude::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    const VECTOR_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

    fn vector_set() -> RecoverySet {
        let mut slots = [RecoveryCommitment([0; 32]); RECOVERY_SLOT_COUNT];
        for (byte, slot) in (0u8..).zip(slots.iter_mut()) {
            *slot = RecoveryCommitment([byte; 32]);
        }
        RecoverySet {
            identity: [0x11; 32],
            set_generation: 1,
            slots,
            created_at: AdvisoryDay::from_published(VECTOR_DAY).unwrap(),
        }
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn codes_for(identity_key: &SigningKey, seed: u8) -> GeneratedRecoveryCodes {
        let identity = identity_key.verifying_key().to_bytes();
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13])
    }

    fn genesis(seed: u8) -> GenesisArtefacts {
        let identity_key = key(seed);
        GenesisArtefacts::sign(
            &identity_key,
            CustodyVariant::B,
            &codes_for(&identity_key, seed),
            AdvisoryDay::containing(VECTOR_DAY + 3_600),
        )
        .unwrap()
    }

    /// Oracle: cross-implementation agreement (#5884 §4, §12). The
    /// hashes were computed by an independent canonical-CBOR encoder.
    #[test]
    fn setup_hash_vector() {
        let set = vector_set();
        assert_eq!(set.canonical_bytes().unwrap().len(), 432);
        assert_eq!(
            hex(&set.hash().unwrap()),
            "389aa9bcac623f42ac113e2e7caee5b8674363bbf692684f11d64a14c297b9ed"
        );
        let statement = SetupStatement::genesis(CustodyVariant::B, &set, set.created_at).unwrap();
        assert_eq!(
            hex(&statement.canonical_bytes().unwrap()),
            "a76470726576f66776657273696f6e0168636572656d6f6e796f6e61746976652d73657475702d76316869\
             64656e74697479582011111111111111111111111111111111111111111111111111111111111111116a63\
             7265617465645f61741a6b15f7006c7265636f766572795f7365745820389aa9bcac623f42ac113e2e7cae\
             e5b8674363bbf692684f11d64a14c297b9ed6f637573746f64795f76617269616e746162"
        );
        assert_eq!(
            hex(&statement.setup_hash().unwrap()),
            "385ca057bb21ad0db1e2664f231314bec835d1060aa2f4037fb5484122016dea"
        );
    }

    #[test]
    fn genesis_passes_all_five_checks() {
        let artefacts = genesis(7);
        let verified = verify_setup(&artefacts.setup, &artefacts.recovery_set).unwrap();
        assert_eq!(verified.identity, key(7).verifying_key().to_bytes());
        assert_eq!(verified.setup_hash, artefacts.setup.setup_hash);
        assert_eq!(artefacts.recovery_set.set.set_generation, 1);
        assert_eq!(
            artefacts.setup.statement.created_at.unix_seconds(),
            VECTOR_DAY
        );
    }

    /// Oracle: the set commits to the codes, so a code opens its slot's
    /// commitment inside the signed set.
    #[test]
    fn signed_set_holds_the_code_commitments() {
        let identity_key = key(9);
        let identity = identity_key.verifying_key().to_bytes();
        let codes = codes_for(&identity_key, 9);
        let artefacts = GenesisArtefacts::sign(
            &identity_key,
            CustodyVariant::A,
            &codes,
            AdvisoryDay::containing(VECTOR_DAY),
        )
        .unwrap();
        for slot in RecoverySlot::all() {
            let commitment = artefacts.recovery_set.set.slots[usize::from(slot.index())];
            assert!(codes.code(slot).matches(&identity, slot, &commitment));
        }
    }

    #[test]
    fn check_1_published_hash_must_match() {
        let mut artefacts = genesis(1);
        artefacts.setup.setup_hash[0] ^= 1;
        assert_eq!(
            verify_setup(&artefacts.setup, &artefacts.recovery_set),
            Err(SetupCheckFailure::SetupHashMismatch)
        );
    }

    #[test]
    fn check_2_signature_must_be_the_identity_key() {
        let artefacts = genesis(1);
        let other = genesis(2);
        let mut forged = artefacts.setup.clone();
        forged.signature = other.setup.signature;
        assert_eq!(
            verify_setup(&forged, &artefacts.recovery_set),
            Err(SetupCheckFailure::BadSetupSignature)
        );
    }

    #[test]
    fn check_3_prev_must_be_null() {
        let identity_key = key(3);
        let base = genesis(3);
        let mut statement = base.setup.statement.clone();
        statement.prev = Some([0xaa; 32]);
        let signed = statement.sign(&identity_key).unwrap();
        assert_eq!(
            verify_setup(&signed, &base.recovery_set),
            Err(SetupCheckFailure::NotGenesis)
        );
    }

    /// Oracle: hash-commitment match (#5884 §13 item 2).
    #[test]
    fn check_4_set_must_match_the_commitment() {
        let identity_key = key(4);
        let base = genesis(4);
        let mut set = base.recovery_set.set.clone();
        set.slots[5] = RecoveryCommitment([0x55; 32]);
        let resigned = set.sign(&identity_key).unwrap();
        assert_eq!(
            verify_setup(&base.setup, &resigned),
            Err(SetupCheckFailure::RecoverySetMismatch)
        );
        // Another identity's valid set is not this identity's either.
        let other = genesis(5);
        assert_eq!(
            verify_setup(&base.setup, &other.recovery_set),
            Err(SetupCheckFailure::RecoverySetMismatch)
        );
    }

    #[test]
    fn check_5_set_signature_and_generation() {
        let identity_key = key(6);
        let base = genesis(6);
        let mut unsigned = base.recovery_set.clone();
        unsigned.signature[10] ^= 1;
        assert_eq!(
            verify_setup(&base.setup, &unsigned),
            Err(SetupCheckFailure::BadRecoverySetSignature)
        );
        let mut set = base.recovery_set.set;
        set.set_generation = 2;
        let second = set.sign(&identity_key).unwrap();
        let statement =
            SetupStatement::genesis(CustodyVariant::B, &second.set, second.set.created_at)
                .unwrap()
                .sign(&identity_key)
                .unwrap();
        assert_eq!(
            verify_setup(&statement, &second),
            Err(SetupCheckFailure::NotFirstGeneration)
        );
    }

    /// Oracle: domain separation non-replay (#5884 §4, §13 item 2).
    #[test]
    fn signatures_do_not_cross_domains() {
        let artefacts = genesis(8);
        let identity = artefacts.setup.statement.identity;
        // The setup signature does not verify as a recovery-set signature...
        let mut swapped_set = artefacts.recovery_set.clone();
        swapped_set.signature = artefacts.setup.signature;
        assert!(!swapped_set.signature_verifies());
        // ...nor the set signature as a setup signature...
        let mut swapped_setup = artefacts.setup.clone();
        swapped_setup.signature = artefacts.recovery_set.signature;
        assert_eq!(
            verify_setup(&swapped_setup, &artefacts.recovery_set),
            Err(SetupCheckFailure::BadSetupSignature)
        );
        // ...nor the setup signature over the bare hash without its domain.
        assert!(!verify(
            &identity,
            &artefacts.setup.setup_hash,
            &artefacts.setup.signature
        ));
        // A signature over the bare statement bytes is not a setup signature.
        let bare = key(8)
            .sign(&artefacts.setup.statement.canonical_bytes().unwrap())
            .to_bytes();
        swapped_setup.signature = bare;
        assert_eq!(
            verify_setup(&swapped_setup, &artefacts.recovery_set),
            Err(SetupCheckFailure::BadSetupSignature)
        );
    }

    #[test]
    fn signing_needs_the_identity_key() {
        let base = genesis(1);
        assert_eq!(
            base.setup.statement.clone().sign(&key(2)),
            Err(SetupError::WrongKey)
        );
        assert_eq!(
            base.recovery_set.set.sign(&key(2)),
            Err(SetupError::WrongKey)
        );
    }

    /// Oracle: genesis uniqueness (#5884 §7 invariant 6).
    #[test]
    fn one_genesis_per_identity() {
        let identity_key = key(12);
        let first = genesis(12);
        let mut index = GenesisIndex::new();
        index.admit(&first.setup, &first.recovery_set).unwrap();
        // Re-admitting the same genesis is idempotent.
        index.admit(&first.setup, &first.recovery_set).unwrap();
        // A second, valid genesis for the same identity is refused.
        let second = GenesisArtefacts::sign(
            &identity_key,
            CustodyVariant::C,
            &codes_for(&identity_key, 99),
            AdvisoryDay::containing(VECTOR_DAY + 2 * SECONDS_PER_DAY),
        )
        .unwrap();
        assert!(verify_setup(&second.setup, &second.recovery_set).is_ok());
        assert_eq!(
            index.admit(&second.setup, &second.recovery_set),
            Err(GenesisRejection::SecondGenesis {
                existing: first.setup.setup_hash
            })
        );
        assert_eq!(
            index.genesis_of(&identity_key.verifying_key().to_bytes()),
            Some(first.setup.setup_hash)
        );
        // An invalid setup is refused as invalid, and admits nothing.
        let mut bad = genesis(13);
        bad.setup.setup_hash[1] ^= 1;
        assert_eq!(
            index.admit(&bad.setup, &bad.recovery_set),
            Err(GenesisRejection::Invalid(
                SetupCheckFailure::SetupHashMismatch
            ))
        );
        assert_eq!(index.genesis_of(&key(13).verifying_key().to_bytes()), None);
    }

    #[test]
    fn decoding_is_strict() {
        let artefacts = genesis(20);
        let statement = &artefacts.setup.statement;
        let set = &artefacts.recovery_set.set;
        // Every field is critical.
        let mut extra = statement.to_value();
        if let Value::Map(entries) = &mut extra {
            entries.push((text("note"), text("hi")));
        }
        assert_eq!(
            SetupStatement::from_canonical_bytes(&encode_canonical(&extra).unwrap()),
            Err(SetupError::UnknownField("note".to_owned()))
        );
        // Missing, wrong-version, wrong-ceremony, wrong-variant and
        // non-day timestamps are all refused.
        let edit = |name: &str, replacement: Option<Value>| {
            let Value::Map(entries) = statement.to_value() else {
                unreachable!()
            };
            let entries = entries
                .into_iter()
                .filter_map(|(key, value)| match &key {
                    Value::Text(k) if k == name => replacement.clone().map(|r| (key, r)),
                    _ => Some((key, value)),
                })
                .collect();
            SetupStatement::from_canonical_bytes(&encode_canonical(&Value::Map(entries)).unwrap())
        };
        assert_eq!(edit("prev", None), Err(SetupError::MissingField("prev")));
        assert_eq!(
            edit("version", Some(Value::UInt(2))),
            Err(SetupError::UnsupportedVersion(2))
        );
        assert_eq!(
            edit("ceremony", Some(text("other-setup"))),
            Err(SetupError::UnknownCeremony("other-setup".to_owned()))
        );
        assert_eq!(
            edit("custody_variant", Some(text("e"))),
            Err(SetupError::UnknownCustodyVariant("e".to_owned()))
        );
        assert_eq!(
            edit("created_at", Some(Value::UInt(VECTOR_DAY + 1))),
            Err(SetupError::NotDayGranular(VECTOR_DAY + 1))
        );
        assert_eq!(
            edit("identity", Some(Value::Bytes(vec![1; 31]))),
            Err(SetupError::MalformedField("identity"))
        );
        // A recovery set must carry exactly ten 32-byte commitments.
        let Value::Map(mut entries) = set.to_value() else {
            unreachable!()
        };
        for (key, value) in &mut entries {
            if *key == text("slots") {
                *value = Value::Array(vec![Value::Bytes(vec![0; 32]); RECOVERY_SLOT_COUNT - 1]);
            }
        }
        assert_eq!(
            RecoverySet::from_canonical_bytes(&encode_canonical(&Value::Map(entries)).unwrap()),
            Err(SetupError::MalformedField("slots"))
        );
        assert_eq!(
            RecoverySet::from_canonical_bytes(&[0xa0]),
            Err(SetupError::MissingField("version"))
        );
        assert!(matches!(
            SetupStatement::from_canonical_bytes(&[0xa0, 0x00]),
            Err(SetupError::Encoding(CborError::TrailingBytes))
        ));
    }

    #[test]
    fn advisory_day_rounds_down() {
        assert_eq!(
            AdvisoryDay::containing(VECTOR_DAY + 86_399).unix_seconds(),
            VECTOR_DAY
        );
        assert_eq!(
            AdvisoryDay::containing(VECTOR_DAY).unix_seconds(),
            VECTOR_DAY
        );
        for variant in [
            CustodyVariant::A,
            CustodyVariant::B,
            CustodyVariant::C,
            CustodyVariant::DReady,
        ] {
            assert_eq!(CustodyVariant::parse(variant.as_str()), Ok(variant));
        }
    }

    /// The genesis record carries both artefacts byte-exactly: decoding
    /// gives back the same objects, and they still pass every check.
    #[test]
    fn genesis_record_round_trips_and_verifies() {
        let artefacts = genesis(9);
        let bytes = artefacts.to_record_bytes().unwrap();
        let decoded = GenesisArtefacts::from_record_bytes(&bytes).unwrap();
        assert_eq!(decoded, artefacts);
        assert_eq!(
            decoded.verify().unwrap().setup_hash,
            artefacts.setup.setup_hash
        );
        assert_eq!(decoded.to_record_bytes().unwrap(), bytes);
    }

    /// Oracle: a record holds no secret, only the public artefacts
    /// (#20411 acceptance: no signing secret or code in public form).
    #[test]
    fn genesis_record_holds_no_secret() {
        let identity_key = key(9);
        let codes = codes_for(&identity_key, 9);
        let bytes = genesis(9).to_record_bytes().unwrap();
        let holds = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(!holds(&identity_key.to_bytes()));
        for slot in RecoverySlot::all() {
            let code = codes.code(slot);
            assert!(!holds(code.seed().as_bytes()));
            assert!(!holds(code.canonical().as_bytes()));
        }
    }

    /// Decoding is strict, and a record that decodes is still only
    /// trusted after the §8 checks.
    #[test]
    #[allow(clippy::type_complexity)] // one-off edit-closure type in a test - see #30153
    fn genesis_record_decoding_is_strict() {
        let artefacts = genesis(9);
        let record = |edit: &dyn Fn(&mut Vec<(Value, Value)>)| {
            let Value::Map(mut entries) =
                decode_canonical(&artefacts.to_record_bytes().unwrap()).unwrap()
            else {
                panic!("record is a map");
            };
            edit(&mut entries);
            encode_canonical(&Value::Map(entries)).unwrap()
        };
        let set_field = |name: &'static str, value: Value| {
            record(&move |entries: &mut Vec<(Value, Value)>| {
                for (key, slot) in entries.iter_mut() {
                    if *key == text(name) {
                        *slot = value.clone();
                    }
                }
            })
        };

        assert_eq!(
            GenesisArtefacts::from_record_bytes(&set_field("version", Value::UInt(2))),
            Err(SetupError::UnsupportedVersion(2))
        );
        assert_eq!(
            GenesisArtefacts::from_record_bytes(&record(&|entries| {
                entries.push((text("extra"), Value::Null));
            })),
            Err(SetupError::UnknownField("extra".to_owned()))
        );
        assert_eq!(
            GenesisArtefacts::from_record_bytes(&record(&|entries| {
                entries.retain(|(key, _)| *key != text("setup_sig"));
            })),
            Err(SetupError::MissingField("setup_sig"))
        );
        assert_eq!(
            GenesisArtefacts::from_record_bytes(&set_field(
                "recovery_set_sig",
                Value::Bytes(vec![0; 63])
            )),
            Err(SetupError::MalformedField("recovery_set_sig"))
        );
        assert_eq!(
            GenesisArtefacts::from_record_bytes(&set_field("setup", Value::Text("x".to_owned()))),
            Err(SetupError::MalformedField("setup"))
        );
        // A non-canonical inner statement (a trailing byte) is refused.
        let mut inner = artefacts.setup.statement.canonical_bytes().unwrap();
        inner.push(0);
        assert!(matches!(
            GenesisArtefacts::from_record_bytes(&set_field("setup", Value::Bytes(inner))),
            Err(SetupError::Encoding(_))
        ));
        // A substituted recovery set decodes but fails check 4.
        let other = genesis(10).recovery_set.set.canonical_bytes().unwrap();
        let substituted =
            GenesisArtefacts::from_record_bytes(&set_field("recovery_set", Value::Bytes(other)))
                .unwrap();
        assert_eq!(
            substituted.verify(),
            Err(SetupCheckFailure::RecoverySetMismatch)
        );
        // A flipped setup signature decodes but fails check 2.
        let mut sig = artefacts.setup.signature.to_vec();
        sig[0] ^= 1;
        let tampered =
            GenesisArtefacts::from_record_bytes(&set_field("setup_sig", Value::Bytes(sig)))
                .unwrap();
        assert_eq!(tampered.verify(), Err(SetupCheckFailure::BadSetupSignature));
    }

    fn arb_variant() -> impl Strategy<Value = CustodyVariant> {
        prop_oneof![
            Just(CustodyVariant::A),
            Just(CustodyVariant::B),
            Just(CustodyVariant::C),
            Just(CustodyVariant::DReady),
        ]
    }

    proptest! {
        /// Oracle: canonical encoding round-trips, so the hash a
        /// verifier recomputes from published bytes is the signer's.
        #[test]
        fn statement_round_trips(
            identity in proptest::array::uniform32(any::<u8>()),
            recovery_set in proptest::array::uniform32(any::<u8>()),
            prev in proptest::option::of(proptest::array::uniform32(any::<u8>())),
            variant in arb_variant(),
            day in 0u64..200_000,
        ) {
            let statement = SetupStatement {
                identity,
                custody_variant: variant,
                recovery_set,
                prev,
                created_at: AdvisoryDay::from_published(day * SECONDS_PER_DAY).unwrap(),
            };
            let bytes = statement.canonical_bytes().unwrap();
            let decoded = SetupStatement::from_canonical_bytes(&bytes).unwrap();
            prop_assert_eq!(decoded.setup_hash().unwrap(), statement.setup_hash().unwrap());
            prop_assert_eq!(decoded, statement);
        }

        #[test]
        fn set_round_trips(
            identity in proptest::array::uniform32(any::<u8>()),
            fill in any::<u8>(),
            generation in 1u64..u64::MAX,
            day in 0u64..200_000,
        ) {
            let mut slots = [RecoveryCommitment([0; 32]); RECOVERY_SLOT_COUNT];
            for (offset, slot) in (0u8..).zip(slots.iter_mut()) {
                *slot = RecoveryCommitment([fill.wrapping_add(offset); 32]);
            }
            let set = RecoverySet {
                identity,
                set_generation: generation,
                slots,
                created_at: AdvisoryDay::from_published(day * SECONDS_PER_DAY).unwrap(),
            };
            let decoded = RecoverySet::from_canonical_bytes(&set.canonical_bytes().unwrap()).unwrap();
            prop_assert_eq!(decoded.hash().unwrap(), set.hash().unwrap());
            prop_assert_eq!(decoded, set);
        }

        /// Every valid genesis record round-trips byte for byte.
        #[test]
        fn genesis_record_round_trips(seed in 1u8..=255) {
            let artefacts = genesis(seed);
            let bytes = artefacts.to_record_bytes().unwrap();
            let decoded = GenesisArtefacts::from_record_bytes(&bytes).unwrap();
            prop_assert!(decoded.verify().is_ok());
            prop_assert_eq!(decoded.to_record_bytes().unwrap(), bytes);
            prop_assert_eq!(decoded, artefacts);
        }

        /// Oracle: any change to the set breaks the statement's
        /// commitment (check 4), whichever slot it touches.
        #[test]
        fn any_slot_change_breaks_the_commitment(seed in 1u8..200, slot in 0usize..RECOVERY_SLOT_COUNT, flip in 1u8..=255) {
            let identity_key = key(seed);
            let base = genesis(seed);
            let mut set = base.recovery_set.set.clone();
            set.slots[slot].0[0] ^= flip;
            let resigned = set.sign(&identity_key).unwrap();
            prop_assert_eq!(
                verify_setup(&base.setup, &resigned),
                Err(SetupCheckFailure::RecoverySetMismatch)
            );
        }
    }
}
