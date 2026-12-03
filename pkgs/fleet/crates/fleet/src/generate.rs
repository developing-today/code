//! GEN-01: the typed, in-memory generation contract (#18642, parent
//! #9162; design `generators.md` GEN-01 in draft PR #9245).
//!
//! This module is the API seam later generator slices consume
//! (passwords, tokens, SSH, iroh, PKI). It settles four things and
//! nothing more:
//!
//! - **Typed request and result.** [`GenerateRequest`] names a
//!   contract version, an [`Algorithm`], a [`Format`] and a
//!   [`Classification`]. [`GeneratedArtifact`] carries a stable opaque
//!   [`ArtifactId`], the same identity fields, and the material.
//! - **Pure generation.** [`generate`] takes the request, an explicit
//!   [`EntropySource`] and an optional explicit [`Signer`]. It returns
//!   bytes in memory and performs no file, provider, stdout or network
//!   effect. There is no ambient signer lookup: a signer is used only
//!   when the caller passes one.
//! - **Fail before drawing.** Every check on the request and the signer
//!   runs before the first byte of entropy is drawn, so a refused
//!   request consumes none. An entropy failure is fatal: it returns
//!   [`GenerateError::EntropyUnavailable`] and no artifact.
//! - **Redaction.** Secret material lives in [`SecretBytes`], an owned
//!   zeroizing buffer whose `Debug` prints only its length. Errors
//!   carry static reasons only. [`GeneratedArtifact::receipt`] is the
//!   ordinary serialization and never contains material. The only way
//!   to bytes is an explicit call: [`SecretBytes::expose`], or
//!   [`materialize`] under an [`OutputPolicy`] that allows a reveal.
//!
//! Production entropy is [`OsEntropy`], the operating system CSPRNG
//! through `getrandom`. The [`EntropySource`] and [`Signer`] traits are
//! narrow seams so tests can inject deterministic or failing fixtures;
//! no production path constructs one of those fixtures.
//!
//! The first API-only ASCII password sampler is included here; later
//! slices add passphrases, Unicode and token algorithms, encodings,
//! key pairs and formats, CLI or MCP registration, persistence and
//! provider writes. The existing
//! `fleet secrets get/list` resolver is untouched, and the module is
//! linked only into builds with the `generate` feature (full).

use std::fmt;

use num_bigint::BigUint;
use zeroize::Zeroizing;

/// The contract version this module implements. A request naming any
/// other version is refused before entropy is drawn.
pub const CONTRACT_VERSION: u16 = 1;

/// The largest [`Algorithm::RandomBytes`] length accepted, in bytes.
/// Larger requests are a policy the contract will not satisfy.
pub const MAX_RANDOM_BYTES: usize = 4096;

/// Length of an [`ArtifactId`], in bytes.
pub const ARTIFACT_ID_LEN: usize = 16;

/// The largest password length accepted by the first ASCII policy.
pub const MAX_PASSWORD_LENGTH: usize = 256;

/// A stable opaque identity for one generated object.
///
/// The ID is drawn from the same entropy source as the material, is
/// independent of any display name or path ([`GenerateRequest::locator`]),
/// and is the identity later slices persist. Renaming the locator never
/// changes it, and two artifacts with the same locator are still two
/// objects.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArtifactId([u8; ARTIFACT_ID_LEN]);

impl ArtifactId {
    /// The ID's raw bytes.
    pub fn as_bytes(&self) -> &[u8; ARTIFACT_ID_LEN] {
        &self.0
    }
}

impl fmt::Display for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("gen-")?;
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for ArtifactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArtifactId({self})")
    }
}

/// Whether generated material is secret or public.
///
/// Secret material is only ever held in [`SecretBytes`]. Public
/// material is held as plain bytes and can never be read back as
/// secret material: [`GeneratedArtifact::secret`] returns `None` for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Classification {
    Secret,
    Public,
}

impl Classification {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Classification::Secret => "secret",
            Classification::Public => "public",
        }
    }
}

/// What to generate. Later slices add variants; the wire name of an
/// existing variant never changes meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Algorithm {
    /// `len` uniformly random bytes from the entropy source.
    RandomBytes { len: usize },
    /// An ASCII password sampled from a validated policy.
    AsciiPassword { len: usize },
}

impl Algorithm {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Algorithm::RandomBytes { .. } => "random-bytes",
            Algorithm::AsciiPassword { .. } => "ascii-password",
        }
    }

    /// Whether this algorithm takes a signer. None does in this slice.
    pub fn uses_signer(self) -> bool {
        match self {
            Algorithm::RandomBytes { .. } => false,
            Algorithm::AsciiPassword { .. } => false,
        }
    }

    /// The formats this algorithm can produce.
    fn supports(self, format: Format) -> bool {
        match (self, format) {
            (Algorithm::RandomBytes { .. }, Format::Raw) => true,
            (Algorithm::AsciiPassword { .. }, Format::Ascii) => true,
            _ => false,
        }
    }
}

/// The byte format of the material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Format {
    /// The bytes as generated, with no encoding.
    Raw,
    /// Visible ASCII text.
    Ascii,
}

impl Format {
    /// The stable wire name used in receipts.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Raw => "raw",
            Format::Ascii => "ascii",
        }
    }
}

/// A versioned generation request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateRequest {
    /// Must equal [`CONTRACT_VERSION`].
    pub version: u16,
    pub algorithm: Algorithm,
    pub format: Format,
    pub classification: Classification,
    /// An optional display name or path. It is a locator, never the
    /// identity, and it appears in receipts, so it must not hold
    /// secret material.
    pub locator: Option<String>,
    /// Policy used only by [`Algorithm::AsciiPassword`].
    pub password_policy: Option<PasswordPolicy>,
}

impl GenerateRequest {
    /// A version-1 request for secret random bytes in raw format.
    pub fn secret_random_bytes(len: usize) -> Self {
        GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::RandomBytes { len },
            format: Format::Raw,
            classification: Classification::Secret,
            locator: None,
            password_policy: None,
        }
    }

    /// A version-1 secret ASCII password request.
    pub fn ascii_password(policy: PasswordPolicy) -> Self {
        GenerateRequest {
            version: CONTRACT_VERSION,
            algorithm: Algorithm::AsciiPassword { len: policy.length },
            format: Format::Ascii,
            classification: Classification::Secret,
            locator: None,
            password_policy: Some(policy),
        }
    }
}

/// ASCII character classes supported by the first password slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CharacterClass {
    /// ASCII uppercase letters `A` through `Z`.
    Uppercase,
    /// ASCII lowercase letters `a` through `z`.
    Lowercase,
    /// ASCII digits `0` through `9`.
    Digit,
    /// ASCII punctuation characters.
    Symbol,
}

impl CharacterClass {
    fn bit(self) -> u8 {
        match self {
            CharacterClass::Uppercase => 1,
            CharacterClass::Lowercase => 2,
            CharacterClass::Digit => 4,
            CharacterClass::Symbol => 8,
        }
    }

    fn contains(self, byte: u8) -> bool {
        match self {
            CharacterClass::Uppercase => byte.is_ascii_uppercase(),
            CharacterClass::Lowercase => byte.is_ascii_lowercase(),
            CharacterClass::Digit => byte.is_ascii_digit(),
            CharacterClass::Symbol => byte.is_ascii_punctuation(),
        }
    }
}

/// Constraints for an API-only ASCII password request.
///
/// The default is 32 characters from visible non-space ASCII, with no
/// required class or exclusions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordPolicy {
    /// Requested output length, in ASCII bytes.
    pub length: usize,
    /// A set of distinct visible non-space ASCII characters.
    pub alphabet: Vec<u8>,
    /// Character classes that each output must contain at least once.
    pub required_classes: Vec<CharacterClass>,
    /// Printable ASCII characters removed from the alphabet.
    pub excluded: Vec<u8>,
}

impl Default for PasswordPolicy {
    fn default() -> Self {
        PasswordPolicy {
            length: 32,
            alphabet: (b'!'..=b'~').collect(),
            required_classes: Vec::new(),
            excluded: Vec::new(),
        }
    }
}

struct PreparedPasswordPolicy {
    length: usize,
    alphabet: Vec<u8>,
    character_classes: Vec<u8>,
    required_mask: u8,
    /// `completions[remaining][missing]` is the exact number of valid
    /// suffixes of that length that satisfy the still-missing classes.
    completions: Vec<Vec<BigUint>>,
}

impl PreparedPasswordPolicy {
    fn new(policy: &PasswordPolicy) -> Result<Self, GenerateError> {
        if policy.length == 0 || policy.length > MAX_PASSWORD_LENGTH {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password length is outside the supported range",
            ));
        }

        let mut seen = [false; 128];
        for byte in &policy.alphabet {
            if !(b'!'..=b'~').contains(byte) {
                return Err(GenerateError::InvalidRequest(
                    "password alphabet must contain visible non-space ASCII only",
                ));
            }
            if seen[*byte as usize] {
                return Err(GenerateError::InvalidRequest(
                    "password alphabet contains duplicate characters",
                ));
            }
            seen[*byte as usize] = true;
        }
        if policy.alphabet.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password alphabet is empty",
            ));
        }

        let mut excluded = [false; 128];
        for byte in &policy.excluded {
            if !(b' '..=b'~').contains(byte) {
                return Err(GenerateError::InvalidRequest(
                    "excluded characters must be printable ASCII",
                ));
            }
            excluded[*byte as usize] = true;
        }
        let alphabet: Vec<u8> = policy
            .alphabet
            .iter()
            .copied()
            .filter(|byte| !excluded[*byte as usize])
            .collect();
        if alphabet.is_empty() {
            return Err(GenerateError::PolicyUnsatisfiable(
                "exclusions remove every password character",
            ));
        }

        let mut required_mask = 0;
        for class in &policy.required_classes {
            required_mask |= class.bit();
        }
        let character_classes: Vec<u8> = alphabet
            .iter()
            .map(|byte| {
                let mut mask = 0;
                for class in [
                    CharacterClass::Uppercase,
                    CharacterClass::Lowercase,
                    CharacterClass::Digit,
                    CharacterClass::Symbol,
                ] {
                    if class.contains(*byte) {
                        mask |= class.bit();
                    }
                }
                mask
            })
            .collect();

        let present_mask = character_classes
            .iter()
            .fold(0, |mask, classes| mask | *classes);
        if required_mask & !present_mask != 0 {
            return Err(GenerateError::PolicyUnsatisfiable(
                "required class is absent from the password alphabet",
            ));
        }

        let mut completions = vec![vec![BigUint::from(0u8); 16]; policy.length + 1];
        completions[0][0] = BigUint::from(1u8);
        for remaining in 1..=policy.length {
            for missing in 0u8..16 {
                let total =
                    character_classes
                        .iter()
                        .fold(BigUint::from(0u8), |mut total, classes| {
                            let next_missing = missing & !*classes;
                            total += &completions[remaining - 1][next_missing as usize];
                            total
                        });
                completions[remaining][missing as usize] = total;
            }
        }

        if completions[policy.length][required_mask as usize] == BigUint::from(0u8) {
            return Err(GenerateError::PolicyUnsatisfiable(
                "password constraints have no valid output",
            ));
        }

        Ok(PreparedPasswordPolicy {
            length: policy.length,
            alphabet,
            character_classes,
            required_mask,
            completions,
        })
    }

    fn unrank(&self, mut rank: BigUint) -> Result<Zeroizing<Vec<u8>>, GenerateError> {
        let total = &self.completions[self.length][self.required_mask as usize];
        if &rank >= total {
            return Err(GenerateError::InvalidRequest(
                "password sample rank is outside the valid output space",
            ));
        }

        let mut result = Zeroizing::new(Vec::with_capacity(self.length));
        let mut missing = self.required_mask;
        for position in 0..self.length {
            let remaining = self.length - position - 1;
            let mut selected = None;
            for (byte, classes) in self.alphabet.iter().zip(&self.character_classes) {
                let next_missing = missing & !*classes;
                let count = &self.completions[remaining][next_missing as usize];
                if &rank < count {
                    selected = Some((*byte, next_missing));
                    break;
                }
                rank -= count;
            }
            let Some((byte, next_missing)) = selected else {
                return Err(GenerateError::IntegrityFailure(
                    "password sample rank did not map to a valid output",
                ));
            };
            result.push(byte);
            missing = next_missing;
        }
        if missing != 0 {
            return Err(GenerateError::IntegrityFailure(
                "password output does not satisfy its required classes",
            ));
        }
        Ok(result)
    }
}

fn uniform_below(
    upper: &BigUint,
    entropy: &mut dyn EntropySource,
) -> Result<BigUint, GenerateError> {
    if upper == &BigUint::from(0u8) {
        return Err(GenerateError::PolicyUnsatisfiable(
            "password constraints have no valid output",
        ));
    }
    if upper == &BigUint::from(1u8) {
        return Ok(BigUint::from(0u8));
    }

    let bits = upper.bits();
    let byte_len = ((bits + 7) / 8) as usize;
    let excess_bits = (byte_len * 8) as u64 - bits;
    loop {
        let mut bytes = vec![0u8; byte_len];
        entropy
            .fill(&mut bytes)
            .map_err(|_| GenerateError::EntropyUnavailable)?;
        if excess_bits != 0 {
            let mask = (1u8 << (8 - excess_bits)) - 1;
            if let Some(last) = bytes.last_mut() {
                *last &= mask;
            }
        }
        let candidate = BigUint::from_bytes_le(&bytes);
        if &candidate < upper {
            return Ok(candidate);
        }
    }
}

fn sample_password(
    policy: &PasswordPolicy,
    entropy: &mut dyn EntropySource,
) -> Result<Zeroizing<Vec<u8>>, GenerateError> {
    // All policy validation and completion counting happens before the
    // first entropy draw, so an impossible request consumes none.
    let prepared = PreparedPasswordPolicy::new(policy)?;
    let total = &prepared.completions[prepared.length][prepared.required_mask as usize];
    let rank = uniform_below(total, entropy)?;
    prepared.unrank(rank)
}

/// Why generation or materialization refused. Every variant carries a
/// static reason only, so no error can carry material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GenerateError {
    /// The request is malformed or names an unsupported version.
    InvalidRequest(&'static str),
    /// The request is well formed but asks for something the policy
    /// will not produce (for example a zero or oversized length).
    PolicyUnsatisfiable(&'static str),
    /// The entropy source failed. Fatal: no artifact is returned.
    EntropyUnavailable,
    /// The algorithm and format, or the algorithm and a supplied
    /// signer, are not a supported combination.
    UnsupportedCapability(&'static str),
    /// A supplied signer cannot sign (for example a public-only key or
    /// a certificate without its private key).
    SignerDenied(&'static str),
    /// A sink or output policy refused the material.
    SinkDenied(&'static str),
    /// The generated material does not match what was requested.
    IntegrityFailure(&'static str),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenerateError::InvalidRequest(r) => write!(f, "invalid generation request: {r}"),
            GenerateError::PolicyUnsatisfiable(r) => {
                write!(f, "generation policy unsatisfiable: {r}")
            }
            GenerateError::EntropyUnavailable => {
                f.write_str("entropy unavailable; nothing was generated")
            }
            GenerateError::UnsupportedCapability(r) => {
                write!(f, "unsupported generation capability: {r}")
            }
            GenerateError::SignerDenied(r) => write!(f, "signer denied: {r}"),
            GenerateError::SinkDenied(r) => write!(f, "sink denied: {r}"),
            GenerateError::IntegrityFailure(r) => write!(f, "generation integrity failure: {r}"),
        }
    }
}

impl std::error::Error for GenerateError {}

/// The entropy source failed to fill a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntropyError;

/// The narrow entropy seam. Production uses [`OsEntropy`]; tests inject
/// deterministic or failing fixtures.
pub trait EntropySource {
    /// Fill `buf` entirely with random bytes, or fail.
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError>;
}

/// The operating system CSPRNG, through `getrandom`. The only
/// production entropy source.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsEntropy;

impl EntropySource for OsEntropy {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
        getrandom::fill(buf).map_err(|_| EntropyError)
    }
}

/// The narrow signer seam. A signer is only ever passed explicitly to
/// [`generate`]; nothing in this module looks one up.
pub trait Signer {
    /// Whether this signer holds private key material it can sign
    /// with. A public-only key or a bare certificate returns `false`
    /// and is refused with [`GenerateError::SignerDenied`].
    fn holds_private_key(&self) -> bool;
}

/// Owned secret bytes, zeroized on drop. `Debug` shows only the length,
/// and the type has no `Display`, `PartialEq` or serialization, so the
/// bytes leave only through [`SecretBytes::expose`].
pub struct SecretBytes(Zeroizing<Vec<u8>>);

impl SecretBytes {
    /// The secret bytes. Every call site is an explicit reveal.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// The number of secret bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no secret bytes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes(<redacted, {} bytes>)", self.0.len())
    }
}

/// Generated material, by classification.
#[derive(Debug)]
pub enum Material {
    Secret(SecretBytes),
    Public(Vec<u8>),
}

impl Material {
    fn len(&self) -> usize {
        match self {
            Material::Secret(s) => s.len(),
            Material::Public(p) => p.len(),
        }
    }

    fn classification(&self) -> Classification {
        match self {
            Material::Secret(_) => Classification::Secret,
            Material::Public(_) => Classification::Public,
        }
    }
}

/// One generated object, in memory.
#[derive(Debug)]
pub struct GeneratedArtifact {
    id: ArtifactId,
    version: u16,
    algorithm: Algorithm,
    format: Format,
    locator: Option<String>,
    material: Material,
}

impl GeneratedArtifact {
    pub fn id(&self) -> ArtifactId {
        self.id
    }

    pub fn version(&self) -> u16 {
        self.version
    }

    pub fn algorithm(&self) -> Algorithm {
        self.algorithm
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn classification(&self) -> Classification {
        self.material.classification()
    }

    pub fn locator(&self) -> Option<&str> {
        self.locator.as_deref()
    }

    /// Change the display name or path. The [`ArtifactId`] is unchanged.
    pub fn relocate(&mut self, locator: Option<String>) {
        self.locator = locator;
    }

    /// The secret material, or `None` when the artifact is public. A
    /// public value can never be used as secret material.
    pub fn secret(&self) -> Option<&SecretBytes> {
        match &self.material {
            Material::Secret(s) => Some(s),
            Material::Public(_) => None,
        }
    }

    /// The public material, or `None` when the artifact is secret.
    pub fn public(&self) -> Option<&[u8]> {
        match &self.material {
            Material::Public(p) => Some(p),
            Material::Secret(_) => None,
        }
    }

    /// The ordinary, provenance-safe serialization: identity, version,
    /// algorithm, format, classification, locator and length. It never
    /// contains material, secret or public.
    pub fn receipt(&self) -> serde_json::Value {
        serde_json::json!({
            "contract_version": self.version,
            "id": self.id.to_string(),
            "algorithm": self.algorithm.as_str(),
            "format": self.format.as_str(),
            "classification": self.classification().as_str(),
            "locator": self.locator,
            "length": self.material.len(),
        })
    }
}

/// Check the request and signer. Runs before any entropy is drawn.
fn check(request: &GenerateRequest, signer: Option<&dyn Signer>) -> Result<(), GenerateError> {
    if request.version != CONTRACT_VERSION {
        return Err(GenerateError::InvalidRequest(
            "unsupported contract version",
        ));
    }
    if !request.algorithm.supports(request.format) {
        return Err(GenerateError::UnsupportedCapability(
            "algorithm does not produce this format",
        ));
    }
    match request.algorithm {
        Algorithm::RandomBytes { len } => {
            if request.password_policy.is_some() {
                return Err(GenerateError::InvalidRequest(
                    "password policy supplied for a non-password algorithm",
                ));
            }
            if len == 0 {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "length must be at least one byte",
                ));
            }
            if len > MAX_RANDOM_BYTES {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "length exceeds the random-bytes limit",
                ));
            }
        }
        Algorithm::AsciiPassword { len } => {
            let Some(policy) = request.password_policy.as_ref() else {
                return Err(GenerateError::InvalidRequest(
                    "ASCII password request has no policy",
                ));
            };
            if request.format != Format::Ascii
                || request.classification != Classification::Secret
                || policy.length != len
            {
                return Err(GenerateError::InvalidRequest(
                    "ASCII password request fields do not match its policy",
                ));
            }
            if len == 0 || len > MAX_PASSWORD_LENGTH {
                return Err(GenerateError::PolicyUnsatisfiable(
                    "password length is outside the supported range",
                ));
            }
        }
    }
    if let Some(signer) = signer {
        if !signer.holds_private_key() {
            return Err(GenerateError::SignerDenied("signer holds no private key"));
        }
        if !request.algorithm.uses_signer() {
            return Err(GenerateError::UnsupportedCapability(
                "algorithm does not take a signer",
            ));
        }
    }
    Ok(())
}

/// Generate one artifact in memory.
///
/// Pure apart from the entropy draw: no file, provider, stdout or
/// network effect, and no signer other than the one passed. All checks
/// run before entropy is drawn; on any error, including an entropy
/// failure, no artifact is returned.
pub fn generate(
    request: &GenerateRequest,
    entropy: &mut dyn EntropySource,
    signer: Option<&dyn Signer>,
) -> Result<GeneratedArtifact, GenerateError> {
    check(request, signer)?;

    let bytes = match request.algorithm {
        Algorithm::RandomBytes { len } => {
            let mut bytes = Zeroizing::new(vec![0u8; len]);
            entropy
                .fill(&mut bytes)
                .map_err(|_| GenerateError::EntropyUnavailable)?;
            bytes
        }
        Algorithm::AsciiPassword { .. } => {
            let policy = request
                .password_policy
                .as_ref()
                .ok_or(GenerateError::InvalidRequest(
                    "ASCII password request has no policy",
                ))?;
            sample_password(policy, entropy)?
        }
    };
    let len = bytes.len();
    let mut id = [0u8; ARTIFACT_ID_LEN];
    entropy
        .fill(&mut id)
        .map_err(|_| GenerateError::EntropyUnavailable)?;

    if bytes.len() != len {
        return Err(GenerateError::IntegrityFailure(
            "material length differs from the request",
        ));
    }
    let material = match request.classification {
        Classification::Secret => Material::Secret(SecretBytes(bytes)),
        Classification::Public => Material::Public(bytes.to_vec()),
    };
    Ok(GeneratedArtifact {
        id: ArtifactId(id),
        version: request.version,
        algorithm: request.algorithm,
        format: request.format,
        locator: request.locator.clone(),
        material,
    })
}

/// What [`materialize`] may hand a sink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputPolicy {
    /// Whether secret material may be handed to the sink. Off by
    /// default: a secret artifact is refused unless the caller opts in.
    pub reveal_secret: bool,
}

/// Where materialized bytes go. Implementations own the effect (a file,
/// a provider, stdout); this module performs none itself.
pub trait Sink {
    /// Accept the artifact's receipt and its material bytes.
    fn accept(&mut self, receipt: &serde_json::Value, material: &[u8])
        -> Result<(), GenerateError>;
}

/// Hand an artifact to an explicit sink under an explicit policy. The
/// only path that gives a sink material; [`generate`] never calls it.
pub fn materialize(
    artifact: &GeneratedArtifact,
    sink: &mut dyn Sink,
    policy: OutputPolicy,
) -> Result<(), GenerateError> {
    let material: &[u8] = match &artifact.material {
        Material::Secret(s) => {
            if !policy.reveal_secret {
                return Err(GenerateError::SinkDenied(
                    "output policy does not allow a secret reveal",
                ));
            }
            s.expose()
        }
        Material::Public(p) => p,
    };
    sink.accept(&artifact.receipt(), material)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Oracle fixture: deterministic entropy that counts draws, so a
    /// test can prove a refused request drew nothing.
    struct CountingEntropy {
        next: u8,
        draws: usize,
    }

    impl CountingEntropy {
        fn new(start: u8) -> Self {
            CountingEntropy {
                next: start,
                draws: 0,
            }
        }
    }

    impl EntropySource for CountingEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            for b in buf.iter_mut() {
                *b = self.next;
                self.next = self.next.wrapping_add(1);
            }
            Ok(())
        }
    }

    struct ZeroEntropy {
        draws: usize,
    }

    impl EntropySource for ZeroEntropy {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            buf.fill(0);
            Ok(())
        }
    }

    /// Oracle fixture: entropy that always fails.
    struct FailingEntropy {
        draws: usize,
    }

    impl EntropySource for FailingEntropy {
        fn fill(&mut self, _buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            Err(EntropyError)
        }
    }

    /// Oracle fixture: entropy that fills the material and then fails
    /// on the ID draw, the partial-failure case.
    struct FailSecondDraw {
        draws: usize,
    }

    impl EntropySource for FailSecondDraw {
        fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
            self.draws += 1;
            if self.draws == 1 {
                buf.fill(0xAB);
                Ok(())
            } else {
                Err(EntropyError)
            }
        }
    }

    /// Oracle fixture: a signer stub with a chosen private-key answer.
    struct StubSigner {
        private: bool,
    }

    impl Signer for StubSigner {
        fn holds_private_key(&self) -> bool {
            self.private
        }
    }

    /// Oracle fixture: a sink that records what it was given.
    #[derive(Default)]
    struct RecordingSink {
        calls: usize,
        material: Vec<u8>,
    }

    impl Sink for RecordingSink {
        fn accept(
            &mut self,
            _receipt: &serde_json::Value,
            material: &[u8],
        ) -> Result<(), GenerateError> {
            self.calls += 1;
            self.material = material.to_vec();
            Ok(())
        }
    }

    /// The marker byte pattern the fixture writes, as lowercase hex,
    /// so scans can look for the material in any rendering.
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn assert_no_material(text: &str, material: &[u8]) {
        assert!(
            !text.contains(&hex(material)),
            "hex of material leaked: {text}"
        );
        let decimal = format!("{material:?}");
        assert!(
            !text.contains(&decimal),
            "decimal list of material leaked: {text}"
        );
    }

    #[test]
    fn secret_random_bytes_round_trip() {
        let mut e = CountingEntropy::new(0x10);
        let a = generate(&GenerateRequest::secret_random_bytes(8), &mut e, None).unwrap();
        assert_eq!(
            a.secret().unwrap().expose(),
            &[0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17]
        );
        assert_eq!(a.classification(), Classification::Secret);
        assert_eq!(a.algorithm(), Algorithm::RandomBytes { len: 8 });
        assert_eq!(a.format(), Format::Raw);
        assert_eq!(a.version(), CONTRACT_VERSION);
        assert!(a.public().is_none());
        assert_eq!(e.draws, 2, "one draw for material, one for the id");
    }

    #[test]
    fn entropy_failure_returns_no_artifact() {
        let mut e = FailingEntropy { draws: 0 };
        let r = generate(&GenerateRequest::secret_random_bytes(32), &mut e, None);
        assert!(matches!(r, Err(GenerateError::EntropyUnavailable)));
        assert_eq!(e.draws, 1);
    }

    #[test]
    fn entropy_failure_after_material_returns_no_artifact() {
        let mut e = FailSecondDraw { draws: 0 };
        let r = generate(&GenerateRequest::secret_random_bytes(32), &mut e, None);
        assert!(matches!(r, Err(GenerateError::EntropyUnavailable)));
        assert_eq!(e.draws, 2);
    }

    #[test]
    fn refused_requests_draw_no_entropy() {
        let cases: Vec<(GenerateRequest, Option<StubSigner>)> = vec![
            (
                GenerateRequest {
                    version: CONTRACT_VERSION + 1,
                    ..GenerateRequest::secret_random_bytes(16)
                },
                None,
            ),
            (GenerateRequest::secret_random_bytes(0), None),
            (
                GenerateRequest::secret_random_bytes(MAX_RANDOM_BYTES + 1),
                None,
            ),
            (
                GenerateRequest::secret_random_bytes(16),
                Some(StubSigner { private: false }),
            ),
            (
                GenerateRequest::secret_random_bytes(16),
                Some(StubSigner { private: true }),
            ),
        ];
        for (req, signer) in cases {
            let mut e = CountingEntropy::new(0);
            let r = generate(&req, &mut e, signer.as_ref().map(|s| s as &dyn Signer));
            assert!(r.is_err(), "request should be refused: {req:?}");
            assert_eq!(e.draws, 0, "refused request drew entropy: {req:?}");
        }
    }

    #[test]
    fn error_classes_are_distinct() {
        let mut e = CountingEntropy::new(0);
        let bad_version = GenerateRequest {
            version: 0,
            ..GenerateRequest::secret_random_bytes(16)
        };
        assert!(matches!(
            generate(&bad_version, &mut e, None),
            Err(GenerateError::InvalidRequest(_))
        ));
        assert!(matches!(
            generate(&GenerateRequest::secret_random_bytes(0), &mut e, None),
            Err(GenerateError::PolicyUnsatisfiable(_))
        ));
        let public_only = StubSigner { private: false };
        assert!(matches!(
            generate(
                &GenerateRequest::secret_random_bytes(16),
                &mut e,
                Some(&public_only)
            ),
            Err(GenerateError::SignerDenied(_))
        ));
        let private = StubSigner { private: true };
        assert!(matches!(
            generate(
                &GenerateRequest::secret_random_bytes(16),
                &mut e,
                Some(&private)
            ),
            Err(GenerateError::UnsupportedCapability(_))
        ));
    }

    #[test]
    fn public_value_is_not_secret_material() {
        let mut e = CountingEntropy::new(0x40);
        let req = GenerateRequest {
            classification: Classification::Public,
            ..GenerateRequest::secret_random_bytes(4)
        };
        let a = generate(&req, &mut e, None).unwrap();
        assert!(
            a.secret().is_none(),
            "public material must not read as secret"
        );
        assert_eq!(a.public().unwrap(), &[0x40, 0x41, 0x42, 0x43]);
        assert_eq!(a.classification(), Classification::Public);
    }

    #[test]
    fn debug_errors_and_receipt_never_show_secret_bytes() {
        let mut e = CountingEntropy::new(0xC0);
        let mut req = GenerateRequest::secret_random_bytes(24);
        req.locator = Some("hosts/example/session".to_string());
        let a = generate(&req, &mut e, None).unwrap();
        let material = a.secret().unwrap().expose().to_vec();

        let debug = format!("{a:?}");
        assert!(debug.contains("redacted"), "{debug}");
        assert_no_material(&debug, &material);
        assert_no_material(&format!("{:?}", a.secret().unwrap()), &material);

        let receipt = a.receipt().to_string();
        assert_no_material(&receipt, &material);
        assert!(
            receipt.contains("\"classification\":\"secret\""),
            "{receipt}"
        );
        assert!(receipt.contains("\"length\":24"), "{receipt}");

        let mut sink = RecordingSink::default();
        let err = materialize(&a, &mut sink, OutputPolicy::default()).unwrap_err();
        assert_no_material(&err.to_string(), &material);
        assert_no_material(&format!("{err:?}"), &material);
        assert_eq!(sink.calls, 0);
    }

    #[test]
    fn materialize_refuses_secret_without_reveal_policy() {
        let mut e = CountingEntropy::new(1);
        let a = generate(&GenerateRequest::secret_random_bytes(4), &mut e, None).unwrap();
        let mut sink = RecordingSink::default();
        assert!(matches!(
            materialize(&a, &mut sink, OutputPolicy::default()),
            Err(GenerateError::SinkDenied(_))
        ));
        assert_eq!(
            sink.calls, 0,
            "a refused materialization must not reach the sink"
        );
        materialize(
            &a,
            &mut sink,
            OutputPolicy {
                reveal_secret: true,
            },
        )
        .unwrap();
        assert_eq!(sink.calls, 1);
        assert_eq!(sink.material, a.secret().unwrap().expose());
    }

    #[test]
    fn relocate_keeps_identity_and_same_locator_does_not_alias() {
        let mut e = CountingEntropy::new(0);
        let mut req = GenerateRequest::secret_random_bytes(8);
        req.locator = Some("a".to_string());
        let mut first = generate(&req, &mut e, None).unwrap();
        let second = generate(&req, &mut e, None).unwrap();
        assert_ne!(
            first.id(),
            second.id(),
            "same locator must not alias two objects"
        );

        let id = first.id();
        first.relocate(Some("b".to_string()));
        assert_eq!(first.id(), id, "a rename must preserve identity");
        assert_eq!(first.locator(), Some("b"));
    }

    #[test]
    fn artifact_id_renders_as_opaque_hex() {
        let id = ArtifactId([0xab; ARTIFACT_ID_LEN]);
        let s = id.to_string();
        assert!(s.starts_with("gen-"));
        assert_eq!(s.len(), 4 + 2 * ARTIFACT_ID_LEN);
    }

    #[test]
    fn os_entropy_fills_a_buffer() {
        let a = generate(
            &GenerateRequest::secret_random_bytes(32),
            &mut OsEntropy,
            None,
        )
        .unwrap();
        assert_eq!(a.secret().unwrap().len(), 32);
    }

    /// Oracle: the password request's declared alphabet and exact
    /// requested size determine the complete output invariant.
    #[test]
    fn default_ascii_password_has_expected_length_and_alphabet() {
        let mut e = CountingEntropy::new(0);
        let a = generate(
            &GenerateRequest::ascii_password(PasswordPolicy::default()),
            &mut e,
            None,
        )
        .unwrap();
        let password = a.secret().unwrap().expose();
        assert_eq!(password.len(), 32);
        assert!(password.iter().all(|byte| (b'!'..=b'~').contains(byte)));
        assert_eq!(a.algorithm(), Algorithm::AsciiPassword { len: 32 });
        assert_eq!(a.format(), Format::Ascii);
    }

    /// Oracle: explicit required classes are predicates over every
    /// generated character sequence, not post-generation decoration.
    #[test]
    fn constrained_ascii_password_satisfies_required_classes() {
        let policy = PasswordPolicy {
            length: 8,
            alphabet: b"Aa0!bB".to_vec(),
            required_classes: vec![CharacterClass::Uppercase, CharacterClass::Digit],
            excluded: b"!b".to_vec(),
        };
        let mut e = CountingEntropy::new(0);
        let a = generate(&GenerateRequest::ascii_password(policy), &mut e, None).unwrap();
        let password = a.secret().unwrap().expose();
        assert!(password.iter().any(u8::is_ascii_uppercase));
        assert!(password.iter().any(u8::is_ascii_digit));
        assert!(password.iter().all(|byte| b"Aa0!bB".contains(byte)));
        assert!(password.iter().all(|byte| !b"!b".contains(byte)));
    }

    /// Oracle: enumerate the complete reduced policy space, then show
    /// every integer rank maps to one distinct valid output.
    #[test]
    fn reduced_password_space_unranks_every_valid_output_once() {
        use std::collections::BTreeSet;

        let policy = PasswordPolicy {
            length: 2,
            alphabet: vec![b'A', b'0', b'a', b'!'],
            required_classes: vec![CharacterClass::Uppercase, CharacterClass::Digit],
            excluded: vec![b'!'],
        };
        let prepared = PreparedPasswordPolicy::new(&policy).unwrap();
        let count = prepared.completions[2][prepared.required_mask as usize]
            .to_string()
            .parse::<usize>()
            .unwrap();
        let unranked: BTreeSet<Vec<u8>> = (0..count)
            .map(|rank| prepared.unrank(BigUint::from(rank)).unwrap().to_vec())
            .collect();

        let mut expected = BTreeSet::new();
        for first in &policy.alphabet {
            for second in &policy.alphabet {
                let output = vec![*first, *second];
                if policy.excluded.contains(first) || policy.excluded.contains(second) {
                    continue;
                }
                if policy
                    .required_classes
                    .iter()
                    .all(|class| output.iter().any(|byte| class.contains(*byte)))
                {
                    expected.insert(output);
                }
            }
        }
        assert_eq!(count, expected.len(), "DP count matches enumeration oracle");
        assert_eq!(unranked, expected, "each valid output has exactly one rank");
    }

    /// Oracle: every malformed or impossible password policy is rejected
    /// before the injected entropy source is called.
    #[test]
    fn invalid_password_policies_draw_no_entropy() {
        let impossible = PasswordPolicy {
            length: 4,
            alphabet: b"abc".to_vec(),
            required_classes: vec![CharacterClass::Digit],
            excluded: Vec::new(),
        };
        let empty_after_exclusion = PasswordPolicy {
            length: 4,
            alphabet: b"ab".to_vec(),
            required_classes: Vec::new(),
            excluded: b"ab".to_vec(),
        };
        let empty_alphabet = PasswordPolicy {
            length: 4,
            alphabet: Vec::new(),
            required_classes: Vec::new(),
            excluded: Vec::new(),
        };
        for policy in [impossible, empty_after_exclusion, empty_alphabet] {
            let mut entropy = CountingEntropy::new(0);
            let result = generate(&GenerateRequest::ascii_password(policy), &mut entropy, None);
            assert!(result.is_err());
            assert_eq!(entropy.draws, 0, "refused policy drew entropy");
        }

        let duplicate_alphabet = PasswordPolicy {
            length: 4,
            alphabet: b"aba".to_vec(),
            required_classes: Vec::new(),
            excluded: Vec::new(),
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(generate(
            &GenerateRequest::ascii_password(duplicate_alphabet),
            &mut entropy,
            None
        )
        .is_err());
        assert_eq!(entropy.draws, 0, "duplicate alphabet drew entropy");

        let public_request = GenerateRequest {
            classification: Classification::Public,
            ..GenerateRequest::ascii_password(PasswordPolicy::default())
        };
        let mut entropy = CountingEntropy::new(0);
        assert!(generate(&public_request, &mut entropy, None).is_err());
        assert_eq!(entropy.draws, 0, "public password request drew entropy");
    }

    /// Oracle: the generated API preserves the GEN-01 secret-material
    /// redaction and receipt contract for the new password algorithm.
    #[test]
    fn ascii_password_is_secret_and_redacted() {
        let mut entropy = ZeroEntropy { draws: 0 };
        let artifact = generate(
            &GenerateRequest::ascii_password(PasswordPolicy::default()),
            &mut entropy,
            None,
        )
        .unwrap();
        let password = artifact.secret().unwrap().expose().to_vec();
        let debug = format!("{artifact:?}");
        let receipt = artifact.receipt().to_string();
        assert_eq!(artifact.classification(), Classification::Secret);
        assert_no_material(&debug, &password);
        assert_no_material(&receipt, &password);
        assert_eq!(entropy.draws, 2, "one rank draw and one artifact ID draw");
    }

    #[test]
    fn password_entropy_failure_returns_no_artifact() {
        let mut entropy = FailingEntropy { draws: 0 };
        let result = generate(
            &GenerateRequest::ascii_password(PasswordPolicy::default()),
            &mut entropy,
            None,
        );
        assert!(matches!(result, Err(GenerateError::EntropyUnavailable)));
        assert_eq!(entropy.draws, 1);
    }

    // PBT oracle: for all supported lengths and class masks, generated
    // bytes remain in the alphabet, satisfy requested classes, and have
    // the requested length.
    proptest::proptest! {
        #[test]
        fn password_outputs_obey_generated_policy(length in 4usize..64, mask in 0u8..16) {
            let mut policy = PasswordPolicy::default();
            policy.length = length;
            policy.required_classes = [
                CharacterClass::Uppercase,
                CharacterClass::Lowercase,
                CharacterClass::Digit,
                CharacterClass::Symbol,
            ].into_iter().enumerate()
                .filter_map(|(bit, class)| ((mask & (1 << bit)) != 0).then_some(class))
                .collect();
            let mut entropy = ZeroEntropy { draws: 0 };
            let artifact = generate(&GenerateRequest::ascii_password(policy.clone()), &mut entropy, None).unwrap();
            let password = artifact.secret().unwrap().expose();
            proptest::prop_assert_eq!(password.len(), length);
            proptest::prop_assert!(password.iter().all(|byte| policy.alphabet.contains(byte)));
            for class in &policy.required_classes {
                proptest::prop_assert!(password.iter().any(|byte| class.contains(*byte)));
            }
        }
    }
}
