//! COSE Key Thumbprints (RFC 9679) and `ckt` URIs (#26924).
//!
//! A thumbprint names a public key by hashing only its required
//! `COSE_Key` parameters, encoded deterministically (RFC 8949
//! section 4.2.1). The canonical profile ([`crate::canonical_cbor`])
//! is that encoding for this value model: shortest integers,
//! definite lengths, map keys sorted by their encoded bytes.
//!
//! Required parameters by key type (RFC 9679 section 4):
//!
//! | kty | name      | parameters                     |
//! |-----|-----------|--------------------------------|
//! | 1   | OKP       | crv (-1), x (-2)               |
//! | 2   | EC2       | crv (-1), x (-2), y (-3)       |
//! | 3   | RSA       | n (-1), e (-2)                 |
//! | 4   | Symmetric | k (-1)                         |
//! | 5   | HSS-LMS   | pub (-1)                       |
//!
//! Everything else in a `COSE_Key` (`kid`, `alg`, `key_ops`, private
//! parameters such as `d`) is left out, so the same public key has
//! one thumbprint however it is labelled. A key type outside the
//! table, a missing or mistyped required parameter, and an EC2 key
//! with a compressed (boolean) `y` all fail closed: there is no
//! thumbprint for a key this reader cannot reduce to the table.
//!
//! The URI form (RFC 9679 section 5.7) is
//! `urn:ietf:params:oauth:ckt:<hash-name>:<base64url, no padding>`,
//! with the hash name from the IANA Named Information Hash
//! Algorithm Registry. SHA-256 is the one every implementation
//! must support; `sha-384` and `sha-512` are also computed here.
//! Any other name is refused rather than guessed at.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::canonical_cbor::{CborError, Value, encode_canonical};

/// The `ckt` URI prefix (RFC 9679 section 5.7).
pub const CKT_URI_PREFIX: &str = "urn:ietf:params:oauth:ckt:";

/// The COSE curve identifier for Ed25519 (IANA COSE Elliptic Curves).
pub const CRV_ED25519: i64 = 6;

/// A public key reduced to its RFC 9679 required parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoseKey {
    /// kty 1: an octet key pair.
    Okp {
        /// `crv` (-1): an integer or text curve identifier.
        crv: Curve,
        /// `x` (-2): the public key.
        x: Vec<u8>,
    },
    /// kty 2: an elliptic-curve key with both coordinates.
    Ec2 {
        /// `crv` (-1).
        crv: Curve,
        /// `x` (-2).
        x: Vec<u8>,
        /// `y` (-3), uncompressed.
        y: Vec<u8>,
    },
    /// kty 3: an RSA public key.
    Rsa {
        /// `n` (-1): the modulus.
        n: Vec<u8>,
        /// `e` (-2): the public exponent.
        e: Vec<u8>,
    },
    /// kty 4: a symmetric key.
    Symmetric {
        /// `k` (-1): the key bytes.
        k: Vec<u8>,
    },
    /// kty 5: an HSS-LMS public key.
    HssLms {
        /// `pub` (-1): the public key.
        public: Vec<u8>,
    },
}

/// A COSE curve identifier: registered integer or text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Curve {
    /// An integer from the COSE Elliptic Curves registry.
    Id(i64),
    /// A text curve name.
    Name(String),
}

/// A hash name from the Named Information Hash Algorithm Registry
/// that this module computes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashName {
    /// `sha-256`, required by RFC 9679.
    Sha256,
    /// `sha-384`.
    Sha384,
    /// `sha-512`.
    Sha512,
}

impl HashName {
    /// The registry's hash name string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sha256 => "sha-256",
            Self::Sha384 => "sha-384",
            Self::Sha512 => "sha-512",
        }
    }

    /// The digest length in bytes.
    #[must_use]
    pub const fn digest_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "sha-256" => Some(Self::Sha256),
            "sha-384" => Some(Self::Sha384),
            "sha-512" => Some(Self::Sha512),
            _ => None,
        }
    }

    fn digest(self, input: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha256 => Sha256::digest(input).to_vec(),
            Self::Sha384 => Sha384::digest(input).to_vec(),
            Self::Sha512 => Sha512::digest(input).to_vec(),
        }
    }
}

/// Why a key or URI was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThumbprintError {
    /// The `COSE_Key` is not a map.
    NotAMap,
    /// No `kty` (1), or one that is not an integer.
    MissingKeyType,
    /// A `kty` outside RFC 9679's table.
    UnsupportedKeyType,
    /// A required parameter is missing or has the wrong type.
    InvalidParameter {
        /// The `COSE_Key` label.
        label: i64,
    },
    /// The encoder refused the reduced key.
    Cbor(CborError),
    /// The text does not start with the `ckt` URI prefix.
    NotACktUri,
    /// A hash name this module does not compute.
    UnknownHashName,
    /// The thumbprint part is not unpadded base64url.
    InvalidEncoding,
    /// The decoded thumbprint length does not match the hash.
    WrongLength,
}

impl fmt::Display for ThumbprintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAMap => write!(f, "COSE_Key is not a map"),
            Self::MissingKeyType => write!(f, "COSE_Key has no integer kty"),
            Self::UnsupportedKeyType => write!(f, "COSE_Key kty has no RFC 9679 thumbprint"),
            Self::InvalidParameter { label } => {
                write!(f, "COSE_Key parameter {label} is missing or invalid")
            }
            Self::Cbor(e) => write!(f, "thumbprint input: {e}"),
            Self::NotACktUri => write!(f, "not a urn:ietf:params:oauth:ckt URI"),
            Self::UnknownHashName => write!(f, "unknown hash name in ckt URI"),
            Self::InvalidEncoding => write!(f, "ckt thumbprint is not unpadded base64url"),
            Self::WrongLength => write!(f, "ckt thumbprint length does not match its hash"),
        }
    }
}

impl std::error::Error for ThumbprintError {}

impl From<CborError> for ThumbprintError {
    fn from(e: CborError) -> Self {
        Self::Cbor(e)
    }
}

fn label(n: i64) -> Value {
    u64::try_from(n).map_or(Value::Int(n), Value::UInt)
}

fn curve_value(crv: &Curve) -> Value {
    match crv {
        Curve::Id(n) => label(*n),
        Curve::Name(name) => Value::Text(name.clone()),
    }
}

fn find<'v>(entries: &'v [(Value, Value)], key: i64) -> Option<&'v Value> {
    let key = label(key);
    entries.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
}

fn bytes_at(entries: &[(Value, Value)], key: i64) -> Result<Vec<u8>, ThumbprintError> {
    match find(entries, key) {
        Some(Value::Bytes(b)) => Ok(b.clone()),
        _ => Err(ThumbprintError::InvalidParameter { label: key }),
    }
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn curve_at(entries: &[(Value, Value)]) -> Result<Curve, ThumbprintError> {
    match find(entries, -1) {
        Some(Value::UInt(n)) => i64::try_from(*n)
            .map(Curve::Id)
            .map_err(|_| ThumbprintError::InvalidParameter { label: -1 }),
        Some(Value::Int(n)) => Ok(Curve::Id(*n)),
        Some(Value::Text(name)) => Ok(Curve::Name(name.clone())),
        _ => Err(ThumbprintError::InvalidParameter { label: -1 }),
    }
}

impl CoseKey {
    /// An Ed25519 public key as an OKP `COSE_Key`.
    #[must_use]
    pub fn ed25519(public: [u8; 32]) -> Self {
        Self::Okp {
            crv: Curve::Id(CRV_ED25519),
            x: public.to_vec(),
        }
    }

    /// Reduce a full `COSE_Key` map to its required parameters,
    /// ignoring every optional one.
    ///
    /// # Errors
    ///
    /// [`ThumbprintError`] when the map has no thumbprint (see the
    /// module docs).
    pub fn from_cose_key(value: &Value) -> Result<Self, ThumbprintError> {
        let Value::Map(entries) = value else {
            return Err(ThumbprintError::NotAMap);
        };
        let kty = match find(entries, 1) {
            Some(Value::UInt(n)) => *n,
            _ => return Err(ThumbprintError::MissingKeyType),
        };
        match kty {
            1 => Ok(Self::Okp {
                crv: curve_at(entries)?,
                x: bytes_at(entries, -2)?,
            }),
            2 => Ok(Self::Ec2 {
                crv: curve_at(entries)?,
                x: bytes_at(entries, -2)?,
                y: bytes_at(entries, -3)?,
            }),
            3 => Ok(Self::Rsa {
                n: bytes_at(entries, -1)?,
                e: bytes_at(entries, -2)?,
            }),
            4 => Ok(Self::Symmetric {
                k: bytes_at(entries, -1)?,
            }),
            5 => Ok(Self::HssLms {
                public: bytes_at(entries, -1)?,
            }),
            _ => Err(ThumbprintError::UnsupportedKeyType),
        }
    }

    /// The required-parameter map, the representation RFC 9679
    /// step 1 builds.
    #[must_use]
    pub fn required_parameters(&self) -> Value {
        let bytes = |b: &[u8]| Value::Bytes(b.to_vec());
        let entries = match self {
            Self::Okp { crv, x } => vec![
                (label(1), label(1)),
                (label(-1), curve_value(crv)),
                (label(-2), bytes(x)),
            ],
            Self::Ec2 { crv, x, y } => vec![
                (label(1), label(2)),
                (label(-1), curve_value(crv)),
                (label(-2), bytes(x)),
                (label(-3), bytes(y)),
            ],
            Self::Rsa { n, e } => vec![
                (label(1), label(3)),
                (label(-1), bytes(n)),
                (label(-2), bytes(e)),
            ],
            Self::Symmetric { k } => vec![(label(1), label(4)), (label(-1), bytes(k))],
            Self::HssLms { public } => vec![(label(1), label(5)), (label(-1), bytes(public))],
        };
        Value::Map(entries)
    }

    /// The deterministic encoding that is hashed (RFC 9679 step 2).
    ///
    /// # Errors
    ///
    /// [`ThumbprintError::Cbor`] if the encoder refuses the map.
    pub fn thumbprint_input(&self) -> Result<Vec<u8>, ThumbprintError> {
        Ok(encode_canonical(&self.required_parameters())?)
    }

    /// The thumbprint under `hash`.
    ///
    /// # Errors
    ///
    /// As [`Self::thumbprint_input`].
    pub fn thumbprint(&self, hash: HashName) -> Result<Vec<u8>, ThumbprintError> {
        Ok(hash.digest(&self.thumbprint_input()?))
    }

    /// The `urn:ietf:params:oauth:ckt:<hash>:<thumbprint>` URI.
    ///
    /// # Errors
    ///
    /// As [`Self::thumbprint_input`].
    pub fn ckt_uri(&self, hash: HashName) -> Result<String, ThumbprintError> {
        let thumbprint = self.thumbprint(hash)?;
        Ok(format!(
            "{CKT_URI_PREFIX}{}:{}",
            hash.as_str(),
            URL_SAFE_NO_PAD.encode(thumbprint)
        ))
    }

    /// Whether `uri` names this key.
    ///
    /// # Errors
    ///
    /// [`parse_ckt_uri`]'s errors; a well-formed URI for another key
    /// is `Ok(false)`.
    pub fn matches_ckt_uri(&self, uri: &str) -> Result<bool, ThumbprintError> {
        let (hash, thumbprint) = parse_ckt_uri(uri)?;
        Ok(self.thumbprint(hash)? == thumbprint)
    }
}

/// Split a `ckt` URI into its hash and thumbprint bytes.
///
/// # Errors
///
/// [`ThumbprintError::NotACktUri`], [`ThumbprintError::UnknownHashName`],
/// [`ThumbprintError::InvalidEncoding`] or
/// [`ThumbprintError::WrongLength`].
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
pub fn parse_ckt_uri(uri: &str) -> Result<(HashName, Vec<u8>), ThumbprintError> {
    let rest = uri
        .strip_prefix(CKT_URI_PREFIX)
        .ok_or(ThumbprintError::NotACktUri)?;
    let (name, encoded) = rest.split_once(':').ok_or(ThumbprintError::NotACktUri)?;
    let hash = HashName::parse(name).ok_or(ThumbprintError::UnknownHashName)?;
    let thumbprint = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| ThumbprintError::InvalidEncoding)?;
    // One string per thumbprint: refuse non-canonical trailing bits
    // the decoder may have tolerated.
    if URL_SAFE_NO_PAD.encode(&thumbprint) != encoded {
        return Err(ThumbprintError::InvalidEncoding);
    }
    if thumbprint.len() != hash.digest_len() {
        return Err(ThumbprintError::WrongLength);
    }
    Ok((hash, thumbprint))
}
