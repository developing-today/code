//! The pre-join world facts record (#18843 step 2, IDEA-0479): one
//! signed, versioned record that states a *world's* facts before a
//! client joins it — operator identity, ruleset/facet, the capability
//! set the world will exercise, and its persistence policy (the
//! Ultima Online facet lesson from `pkgs/id/book/research/` Track A:
//! legitimacy is a pre-join surface).
//!
//! This is the world-side counterpart of [`crate::platform_declaration`],
//! in the same format family: format v1 is an ed25519 signature over a
//! domain-separated canonical encoding, epochs are forward-only, and
//! the digest is the content address other records cite. It is NOT a
//! rendering of the platform declaration — the mismatch is the design
//! premise (recorded on #18843 by lane 1811-B-HB, verdict 7371414941):
//! a platform declaration describes what a *platform* offers, signed
//! by the platform identity; a facts record describes what a *world*
//! will exercise, signed by the world operator, and cites the
//! platform declaration it runs on by digest. The exercised set is
//! validated against that cited declaration: exercised ⊆ offered is a
//! checkable rule, not a hope.
//!
//! The discovery binding (PR #18908's `Announcement::facts_hash`) is
//! served by [`WorldFacts::digest_bytes`]: the raw 32 bytes of the
//! SHA-256 digest whose hex form [`WorldFacts::digest`] returns. The
//! record states its hash algorithm on itself
//! ([`WorldFacts::hash_algorithm`] / [`FACTS_HASH_ALGORITHM`]) because
//! the binding is algorithm-agnostic bytes.
//!
//! Step 3 of #18843 (client pre-join rendering, and warned
//! join-without-facts) is sequenced after this record exists and is
//! not part of this module.

use std::collections::BTreeSet;

use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _};
use sha2::{Digest as _, Sha256};

use crate::declaration::ProviderIdentity;
use crate::platform_declaration::PlatformDeclaration;
use crate::world_caps::CATALOG;

/// The world facts format version this implementation reads and
/// writes. The crypto suite is named by the format version, never
/// negotiated per record: format 1 is ed25519 over the canonical
/// encoding defined by [`WorldFacts::canonical_bytes`].
pub const WORLD_FACTS_FORMAT_VERSION: u32 = 1;

/// The hash algorithm the v1 facts digest uses, stated on the record
/// itself. The discovery binding carries the digest as raw bytes and
/// is algorithm-agnostic; a reader learns the algorithm here.
pub const FACTS_HASH_ALGORITHM: &str = "sha-256";

/// Domain separator for the world facts canonical encoding. Distinct
/// from the platform manifest domain (`id.platform-manifest.v1`) and
/// the provider manifest domain (`id.provider-manifest.v1`) so neither
/// signature can be replayed as a world facts signature.
const WORLD_FACTS_DOMAIN: &[u8] = b"id.world-facts.v1";

/// How a world's state persists. Designed here for #18843: no
/// persistence-policy field existed anywhere in the id crates before
/// this record (prose mentions only), so v1 names the three policies
/// a pre-join reader must be able to distinguish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistencePolicy {
    /// Nothing survives the session: state is gone when the world
    /// stops or the last participant leaves.
    Ephemeral,
    /// State is stored durably on the operator's own host only.
    LocalDurable,
    /// State is stored durably and replicated beyond the operator's
    /// host (the world survives the operator going offline).
    ReplicatedDurable,
}

impl PersistencePolicy {
    /// The stable wire name used in the canonical encoding.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ephemeral => "ephemeral",
            Self::LocalDurable => "local-durable",
            Self::ReplicatedDurable => "replicated-durable",
        }
    }

    /// Parse a wire name back to a policy.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "ephemeral" => Some(Self::Ephemeral),
            "local-durable" => Some(Self::LocalDurable),
            "replicated-durable" => Some(Self::ReplicatedDurable),
            _ => None,
        }
    }
}

/// One signed, versioned statement of a world's pre-join facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldFacts {
    /// Facts format version; must equal [`WORLD_FACTS_FORMAT_VERSION`].
    pub format_version: u32,
    /// The hash algorithm [`WorldFacts::digest`] uses; v1 requires
    /// exactly [`FACTS_HASH_ALGORITHM`].
    pub hash_algorithm: String,
    /// The world's name. Free-form but non-empty; the operator key,
    /// not the name, is the authority.
    pub world: String,
    /// The world operator identity: the ed25519 key that signs this
    /// record (the "operator identity" of #18843's acceptance).
    pub operator: ProviderIdentity,
    /// Forward-only epoch: a later facts record for the same world
    /// must carry a higher epoch.
    pub epoch: u64,
    /// The ruleset/facet identifier (e.g. a facet name in the Ultima
    /// Online sense). Non-empty.
    pub ruleset: String,
    /// Capability names this world will exercise, each one a name in
    /// the `world_caps` catalogue and each one offered by the cited
    /// platform declaration. Non-empty, no duplicates.
    pub exercised_capabilities: Vec<String>,
    /// How the world's state persists.
    pub persistence_policy: PersistencePolicy,
    /// Citation of the platform declaration this world runs on: the
    /// hex [`PlatformDeclaration::digest`] of that declaration.
    pub platform_digest: String,
    /// Issue time (unix seconds).
    pub issued_at: u64,
    /// Absolute expiry (unix seconds), if any.
    pub expires_at: Option<u64>,
}

/// Canonical-encoding writer, mirroring `platform_declaration.rs`'s
/// `Canon`: domain-separated, field-ordered, length-prefixed.
/// Deterministic by construction, which is what makes the digest a
/// content address and the signature meaningful.
struct Canon {
    buf: Vec<u8>,
}

impl Canon {
    fn new(domain: &[u8]) -> Self {
        let mut canon = Self { buf: Vec::new() };
        canon.bytes(domain);
        canon
    }

    fn bytes(&mut self, value: &[u8]) {
        self.buf
            .extend_from_slice(&(value.len() as u32).to_be_bytes());
        self.buf.extend_from_slice(value);
    }

    fn string(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    fn strings(&mut self, values: &[String]) {
        self.u32(u32::try_from(values.len()).unwrap_or(u32::MAX));
        for value in values {
            self.string(value);
        }
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

impl WorldFacts {
    /// The canonical bytes the signature covers and the digest hashes.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut c = Canon::new(WORLD_FACTS_DOMAIN);
        c.u32(self.format_version);
        c.string(&self.hash_algorithm);
        c.string(&self.world);
        c.bytes(&self.operator.0);
        c.u64(self.epoch);
        c.string(&self.ruleset);
        c.strings(&self.exercised_capabilities);
        c.string(self.persistence_policy.name());
        c.string(&self.platform_digest);
        c.u64(self.issued_at);
        match self.expires_at {
            Some(at) => {
                c.u32(1);
                c.u64(at);
            }
            None => c.u32(0),
        }
        c.buf
    }

    /// The facts digest as raw bytes: the SHA-256 of the canonical
    /// bytes. This is exactly what a discovery binding such as
    /// `Announcement::facts_hash` (PR #18908) carries.
    #[must_use]
    pub fn digest_bytes(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(self.canonical_bytes());
        hasher.finalize().into()
    }

    /// The facts digest: the content address other records cite, as
    /// lowercase hex of [`WorldFacts::digest_bytes`].
    #[must_use]
    pub fn digest(&self) -> String {
        to_hex(&self.digest_bytes())
    }

    /// Decode a record from its canonical bytes, the exact inverse
    /// of [`WorldFacts::canonical_bytes`]: the field order and
    /// length prefixes are the ones `Canon` writes, the input must
    /// be consumed exactly, and the decoded record must re-encode to
    /// the input byte for byte — so only canonical encodings decode.
    /// This is a structural decode only; a caller admitting the
    /// record still runs [`SignedWorldFacts::verify_signature`] and
    /// [`validate_world_facts`].
    ///
    /// # Errors
    ///
    /// Returns [`WorldFactsRefusal::MalformedEncoding`] on any
    /// structural defect or non-canonical byte.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, WorldFactsRefusal> {
        let mut reader = CanonReader { bytes, at: 0 };
        let domain = reader.bytes()?;
        if domain != WORLD_FACTS_DOMAIN {
            return Err(WorldFactsRefusal::MalformedEncoding);
        }
        let facts = Self {
            format_version: reader.u32()?,
            hash_algorithm: reader.string()?,
            world: reader.string()?,
            operator: ProviderIdentity(
                reader
                    .bytes()?
                    .try_into()
                    .map_err(|_| WorldFactsRefusal::MalformedEncoding)?,
            ),
            epoch: reader.u64()?,
            ruleset: reader.string()?,
            exercised_capabilities: reader.strings()?,
            persistence_policy: PersistencePolicy::from_name(&reader.string()?)
                .ok_or(WorldFactsRefusal::MalformedEncoding)?,
            platform_digest: reader.string()?,
            issued_at: reader.u64()?,
            expires_at: match reader.u32()? {
                0 => None,
                1 => Some(reader.u64()?),
                _ => return Err(WorldFactsRefusal::MalformedEncoding),
            },
        };
        if reader.at != bytes.len() || facts.canonical_bytes() != bytes {
            return Err(WorldFactsRefusal::MalformedEncoding);
        }
        Ok(facts)
    }
}

/// The reading half of the canonical encoding: the exact field
/// shapes [`Canon`] writes, nothing else.
struct CanonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl CanonReader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], WorldFactsRefusal> {
        let end = self
            .at
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(WorldFactsRefusal::MalformedEncoding)?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn bytes(&mut self) -> Result<&[u8], WorldFactsRefusal> {
        let len = usize::try_from(self.u32()?).map_err(|_| WorldFactsRefusal::MalformedEncoding)?;
        self.take(len)
    }

    fn string(&mut self) -> Result<String, WorldFactsRefusal> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| WorldFactsRefusal::MalformedEncoding)
    }

    fn u32(&mut self) -> Result<u32, WorldFactsRefusal> {
        Ok(u32::from_be_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| WorldFactsRefusal::MalformedEncoding)?,
        ))
    }

    fn u64(&mut self) -> Result<u64, WorldFactsRefusal> {
        Ok(u64::from_be_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| WorldFactsRefusal::MalformedEncoding)?,
        ))
    }

    fn strings(&mut self) -> Result<Vec<String>, WorldFactsRefusal> {
        let count = self.u32()?;
        let mut out = Vec::new();
        for _ in 0..count {
            out.push(self.string()?);
        }
        Ok(out)
    }
}

/// Why a world facts record was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldFactsRefusal {
    /// The signature does not verify against the declared operator.
    BadSignature,
    /// A format version this implementation does not read.
    UnsupportedFormat(u32),
    /// A hash algorithm other than the one the format names.
    UnsupportedHashAlgorithm(String),
    /// A required string field is empty.
    EmptyField(&'static str),
    /// A list field is empty where the format requires entries.
    EmptyList(&'static str),
    /// A list field contains a duplicate entry.
    DuplicateEntry(String),
    /// An exercised capability is not in the `world_caps` catalogue.
    UnknownCapability(String),
    /// An exercised capability the cited platform declaration does
    /// not offer: exercised must be a subset of offered.
    CapabilityNotOffered(String),
    /// The cited digest is not a well-formed SHA-256 hex digest.
    MalformedPlatformDigest,
    /// The cited digest does not match the platform declaration the
    /// record was validated against.
    PlatformDigestMismatch,
    /// The epoch does not advance past the previously filed one.
    EpochNotForward { previous: u64, offered: u64 },
    /// `expires_at` is not after `issued_at`.
    ExpiryNotAfterIssue,
    /// The wire bytes are not a well-formed canonical encoding of a
    /// facts record (the pkarr record body of #18843 step 3b).
    MalformedEncoding,
}

impl WorldFactsRefusal {
    /// A stable machine-readable code for the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadSignature => "bad_signature",
            Self::UnsupportedFormat(_) => "unsupported_format",
            Self::UnsupportedHashAlgorithm(_) => "unsupported_hash_algorithm",
            Self::EmptyField(_) => "empty_field",
            Self::EmptyList(_) => "empty_list",
            Self::DuplicateEntry(_) => "duplicate_entry",
            Self::UnknownCapability(_) => "unknown_capability",
            Self::CapabilityNotOffered(_) => "capability_not_offered",
            Self::MalformedPlatformDigest => "malformed_platform_digest",
            Self::PlatformDigestMismatch => "platform_digest_mismatch",
            Self::EpochNotForward { .. } => "epoch_not_forward",
            Self::ExpiryNotAfterIssue => "expiry_not_after_issue",
            Self::MalformedEncoding => "malformed_encoding",
        }
    }
}

fn check_unique(values: &[String], field: &'static str) -> Result<(), WorldFactsRefusal> {
    if values.is_empty() {
        return Err(WorldFactsRefusal::EmptyList(field));
    }
    let mut seen = BTreeSet::new();
    for value in values {
        if value.trim().is_empty() {
            return Err(WorldFactsRefusal::EmptyField(field));
        }
        if !seen.insert(value.clone()) {
            return Err(WorldFactsRefusal::DuplicateEntry(value.clone()));
        }
    }
    Ok(())
}

fn is_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Validate a world facts record against the format rules, the cited
/// `platform` declaration (digest citation + exercised ⊆ offered),
/// and, when `previous_epoch` is the epoch of the facts already filed
/// for this world, the forward-only epoch rule.
///
/// This is the pure pre-flight check: it reads no state and files
/// nothing. Signature verification is separate
/// ([`SignedWorldFacts::verify_signature`]); a caller admitting a
/// record must run both.
pub fn validate_world_facts(
    facts: &WorldFacts,
    platform: &PlatformDeclaration,
    previous_epoch: Option<u64>,
) -> Result<(), WorldFactsRefusal> {
    if facts.format_version != WORLD_FACTS_FORMAT_VERSION {
        return Err(WorldFactsRefusal::UnsupportedFormat(facts.format_version));
    }
    if facts.hash_algorithm != FACTS_HASH_ALGORITHM {
        return Err(WorldFactsRefusal::UnsupportedHashAlgorithm(
            facts.hash_algorithm.clone(),
        ));
    }
    if facts.world.trim().is_empty() {
        return Err(WorldFactsRefusal::EmptyField("world"));
    }
    if facts.ruleset.trim().is_empty() {
        return Err(WorldFactsRefusal::EmptyField("ruleset"));
    }
    if let Some(previous) = previous_epoch {
        if facts.epoch <= previous {
            return Err(WorldFactsRefusal::EpochNotForward {
                previous,
                offered: facts.epoch,
            });
        }
    }
    if let Some(expires) = facts.expires_at {
        if expires <= facts.issued_at {
            return Err(WorldFactsRefusal::ExpiryNotAfterIssue);
        }
    }
    check_unique(&facts.exercised_capabilities, "exercised_capabilities")?;
    for capability in &facts.exercised_capabilities {
        if !CATALOG.contains(&capability.as_str()) {
            return Err(WorldFactsRefusal::UnknownCapability(capability.clone()));
        }
    }
    if !is_sha256_hex(&facts.platform_digest) {
        return Err(WorldFactsRefusal::MalformedPlatformDigest);
    }
    if facts.platform_digest != platform.digest() {
        return Err(WorldFactsRefusal::PlatformDigestMismatch);
    }
    let offered: BTreeSet<&str> = platform
        .offered_capabilities
        .iter()
        .map(String::as_str)
        .collect();
    for capability in &facts.exercised_capabilities {
        if !offered.contains(capability.as_str()) {
            return Err(WorldFactsRefusal::CapabilityNotOffered(capability.clone()));
        }
    }
    Ok(())
}

/// A world facts record plus its operator signature. Single-author —
/// the world operator identity; no registry countersigns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedWorldFacts {
    /// The signed field set.
    pub facts: WorldFacts,
    /// Ed25519 signature over `facts.canonical_bytes()`.
    pub signature: [u8; 64],
}

impl SignedWorldFacts {
    /// Sign a facts record with the operator identity key.
    #[must_use]
    pub fn sign(facts: WorldFacts, key: &SigningKey) -> Self {
        let signature = key.sign(&facts.canonical_bytes()).to_bytes();
        Self { facts, signature }
    }

    /// The wire bytes of the signed record — the pkarr record body
    /// of #18843 step 3b: the 64-byte signature followed by the
    /// facts' canonical bytes. The signature covers exactly the
    /// canonical bytes that follow it, so the body is
    /// self-verifying once decoded.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.facts.canonical_bytes().len());
        out.extend_from_slice(&self.signature);
        out.extend_from_slice(&self.facts.canonical_bytes());
        out
    }

    /// Decode a signed record from its [`SignedWorldFacts::to_bytes`]
    /// wire form. Structural only, like
    /// [`WorldFacts::from_canonical_bytes`]: the signature is NOT
    /// verified here; run [`SignedWorldFacts::verify_signature`]
    /// before trusting the record.
    ///
    /// # Errors
    ///
    /// Returns [`WorldFactsRefusal::MalformedEncoding`] when the
    /// body is shorter than its signature or the canonical half
    /// does not decode.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, WorldFactsRefusal> {
        let (signature, canonical) = bytes
            .split_at_checked(64)
            .ok_or(WorldFactsRefusal::MalformedEncoding)?;
        Ok(Self {
            facts: WorldFacts::from_canonical_bytes(canonical)?,
            signature: signature
                .try_into()
                .map_err(|_| WorldFactsRefusal::MalformedEncoding)?,
        })
    }

    /// Verify the signature against the declared operator identity.
    pub fn verify_signature(&self) -> Result<(), WorldFactsRefusal> {
        let key = self
            .facts
            .operator
            .verifying_key()
            .map_err(|_| WorldFactsRefusal::BadSignature)?;
        let signature = Signature::from_bytes(&self.signature);
        key.verify(&self.facts.canonical_bytes(), &signature)
            .map_err(|_| WorldFactsRefusal::BadSignature)
    }

    /// Verify the signature AND validate the record against the cited
    /// platform declaration (including the forward-only epoch rule
    /// when `previous_epoch` is given). This is the full admission
    /// check of this slice.
    pub fn verify_and_validate(
        &self,
        platform: &PlatformDeclaration,
        previous_epoch: Option<u64>,
    ) -> Result<(), WorldFactsRefusal> {
        self.verify_signature()?;
        validate_world_facts(&self.facts, platform, previous_epoch)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::platform_declaration::roc_world_platform_declaration;
    use ed25519_dalek::SigningKey;

    fn operator_key() -> SigningKey {
        SigningKey::from_bytes(&[11_u8; 32])
    }

    fn platform_key() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn platform() -> PlatformDeclaration {
        roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&platform_key().verifying_key()),
            1,
            1_700_000_000,
        )
    }

    fn facts() -> WorldFacts {
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_string(),
            world: "tic-tac-toe-arena".to_string(),
            operator: ProviderIdentity::from_verifying_key(&operator_key().verifying_key()),
            epoch: 1,
            ruleset: "standard-facet".to_string(),
            exercised_capabilities: vec![
                "chat.say".to_string(),
                "records.read".to_string(),
                "world.info".to_string(),
            ],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: platform().digest(),
            issued_at: 1_700_000_100,
            expires_at: None,
        }
    }

    #[test]
    fn signed_facts_wire_bytes_round_trip_and_verify() {
        // Oracle: the record itself — decode(encode(x)) == x, and the
        // decoded record still verifies and digests identically.
        let signed = SignedWorldFacts::sign(facts(), &operator_key());
        let bytes = signed.to_bytes();
        assert_eq!(&bytes[64..], signed.facts.canonical_bytes().as_slice());
        let decoded = SignedWorldFacts::from_bytes(&bytes).unwrap();
        assert_eq!(decoded, signed);
        assert_eq!(decoded.verify_signature(), Ok(()));
        assert_eq!(decoded.facts.digest_bytes(), signed.facts.digest_bytes());

        let mut expiring = facts();
        expiring.expires_at = Some(1_700_003_600);
        let signed = SignedWorldFacts::sign(expiring, &operator_key());
        assert_eq!(
            SignedWorldFacts::from_bytes(&signed.to_bytes()).unwrap(),
            signed
        );
    }

    #[test]
    fn signed_facts_wire_bytes_refuse_malformed_bodies() {
        let signed = SignedWorldFacts::sign(facts(), &operator_key());
        let bytes = signed.to_bytes();
        // Shorter than the signature, empty canonical half, trailing
        // bytes, and a flipped length prefix are all refused.
        assert_eq!(
            SignedWorldFacts::from_bytes(&bytes[..63]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        assert_eq!(
            SignedWorldFacts::from_bytes(&bytes[..64]),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(
            SignedWorldFacts::from_bytes(&trailing),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        let mut flipped = bytes.clone();
        flipped[64 + 4] ^= 0xff;
        assert_eq!(
            SignedWorldFacts::from_bytes(&flipped),
            Err(WorldFactsRefusal::MalformedEncoding)
        );
        // A tampered signature still decodes (decoding is structural)
        // but does not verify.
        let mut forged = bytes.clone();
        forged[0] ^= 1;
        let decoded = SignedWorldFacts::from_bytes(&forged).unwrap();
        assert_eq!(
            decoded.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn facts_validate_and_verify_against_cited_platform() {
        let signed = SignedWorldFacts::sign(facts(), &operator_key());
        assert_eq!(signed.verify_and_validate(&platform(), None), Ok(()));
        // The digest is a stable content address for the same fields,
        // and its raw bytes are the hex digest decoded — exactly what
        // a facts_hash binding carries.
        assert_eq!(signed.facts.digest(), facts().digest());
        assert_eq!(signed.facts.digest().len(), 64);
        let bytes = signed.facts.digest_bytes();
        assert_eq!(to_hex(&bytes), signed.facts.digest());
    }

    #[test]
    fn tampered_facts_fail_signature() {
        let mut signed = SignedWorldFacts::sign(facts(), &operator_key());
        signed.facts.ruleset = "shadow-facet".to_string();
        assert_eq!(
            signed.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn platform_signature_does_not_verify_as_facts() {
        // The operator key differs from the platform key, and the
        // domain separator differs too: a platform-signed record is
        // not a facts record.
        let signed = SignedWorldFacts::sign(facts(), &platform_key());
        assert_eq!(
            signed.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );
    }

    #[test]
    fn exercised_capability_not_offered_is_refused() {
        let mut record = facts();
        // In the catalogue (gemini offers it) but roc-world does not.
        record
            .exercised_capabilities
            .push("layout.self".to_string());
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::CapabilityNotOffered(
                "layout.self".to_string()
            ))
        );
    }

    #[test]
    fn exercised_capability_outside_catalogue_is_refused() {
        let mut record = facts();
        record
            .exercised_capabilities
            .push("teleport.anywhere".to_string());
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::UnknownCapability(
                "teleport.anywhere".to_string()
            ))
        );
    }

    #[test]
    fn wrong_platform_citation_is_refused() {
        let mut record = facts();
        record.platform_digest = "0".repeat(64);
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::PlatformDigestMismatch)
        );
        record.platform_digest = "not-a-digest".to_string();
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::MalformedPlatformDigest)
        );
    }

    #[test]
    fn epoch_must_move_forward() {
        assert_eq!(
            validate_world_facts(&facts(), &platform(), Some(1)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: 1,
                offered: 1
            })
        );
        assert_eq!(validate_world_facts(&facts(), &platform(), Some(0)), Ok(()));
    }

    #[test]
    fn hash_algorithm_is_stated_and_checked() {
        let mut record = facts();
        record.hash_algorithm = "sha-512".to_string();
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::UnsupportedHashAlgorithm(
                "sha-512".to_string()
            ))
        );
    }

    #[test]
    fn persistence_policy_names_round_trip() {
        for policy in [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ] {
            assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        }
        assert_eq!(PersistencePolicy::from_name("forever"), None);
        // The policy is part of the signed content address: changing
        // it changes the digest.
        let mut other = facts();
        other.persistence_policy = PersistencePolicy::Ephemeral;
        assert_ne!(other.digest(), facts().digest());
    }

    #[test]
    fn duplicate_and_empty_entries_are_refused() {
        let mut record = facts();
        record.exercised_capabilities.push("chat.say".to_string());
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::DuplicateEntry("chat.say".to_string()))
        );
        let mut record = facts();
        record.exercised_capabilities.clear();
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::EmptyList("exercised_capabilities"))
        );
        let mut record = facts();
        record.ruleset.clear();
        assert_eq!(
            validate_world_facts(&record, &platform(), None),
            Err(WorldFactsRefusal::EmptyField("ruleset"))
        );
    }
}
