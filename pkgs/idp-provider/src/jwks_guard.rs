//! JWKS hygiene guards for token verification (issue #24977).
//!
//! Three guards a JWKS consumer needs before it trusts a fetched
//! key set:
//!
//! 1. **Public-only parsing** — a JWKS document that carries private
//!    key material (RSA `d`, `p`, `q`, `dp`, `dq`, `qi`) or a
//!    symmetric key (`k`, or any `oct` key) is rejected outright.
//!    Publishing or accepting private/symmetric parameters in a
//!    public key set is the RFC 8725 §2.8 / RFC 7517 hygiene
//!    failure these tests pin down.
//! 2. **RFC 7638 thumbprints** — each accepted key gets its
//!    SHA-256 JWK thumbprint: the required members per `kty`, in
//!    lexicographic order, as compact JSON, hashed and
//!    base64url-encoded without padding.
//! 3. **Rate-limited unknown-`kid` refetch** — an unknown `kid`
//!    may trigger one JWKS refetch, but repeated unknown kids
//!    inside the minimum interval are rate-limited, so a flood of
//!    forged tokens cannot turn the verifier into a refetch
//!    amplifier.
//!
//! Everything here is pure and clock-free: the refetch gate takes
//! a logical `now_secs` from its caller.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Parameters that must never appear in a public JWK: the RSA
/// private components and the symmetric key value `k`.
pub const FORBIDDEN_PARAMS: &[&str] = &["d", "p", "q", "dp", "dq", "qi", "k"];

/// A public JWK accepted from a JWKS document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicJwk {
    pub kid: String,
    pub kty: String,
    /// RFC 7638 SHA-256 thumbprint (base64url, no padding).
    pub thumbprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JwksGuardError {
    /// A value that had to be a JSON object was not.
    NotAnObject,
    /// The JWKS document has no `keys` array.
    MissingKeys,
    /// `keys[i]` is not a JSON object.
    KeyNotAnObject(usize),
    /// A required string member is absent or not a string.
    MissingMember { member: &'static str },
    /// A private parameter was present in a public key.
    PrivateParameter { kid: String, param: &'static str },
    /// A symmetric (`oct`) key was present in a public key set.
    SymmetricKey { kid: String },
    /// A `kty` this guard does not know how to thumbprint.
    UnsupportedKty { kty: String },
}

impl std::fmt::Display for JwksGuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAnObject => write!(f, "jwk is not a JSON object"),
            Self::MissingKeys => write!(f, "jwks document has no keys array"),
            Self::KeyNotAnObject(i) => write!(f, "jwks keys[{i}] is not a JSON object"),
            Self::MissingMember { member } => write!(f, "jwk is missing member {member}"),
            Self::PrivateParameter { kid, param } => {
                write!(f, "jwk {kid} carries private parameter {param}")
            }
            Self::SymmetricKey { kid } => {
                write!(f, "jwk {kid} is a symmetric (oct) key in a public key set")
            }
            Self::UnsupportedKty { kty } => write!(f, "unsupported jwk kty {kty}"),
        }
    }
}

impl std::error::Error for JwksGuardError {}

fn member_str<'a>(obj: &'a serde_json::Map<String, Value>, member: &'static str) -> Result<&'a str, JwksGuardError> {
    obj.get(member)
        .and_then(Value::as_str)
        .ok_or(JwksGuardError::MissingMember { member })
}

/// RFC 7638 SHA-256 thumbprint of one JWK.
///
/// Only the required members for the key's `kty` participate, in
/// lexicographic order; all other members (`kid`, `alg`, `use`,
/// …) are ignored, per RFC 7638 §3.
pub fn thumbprint_rfc7638(jwk: &Value) -> Result<String, JwksGuardError> {
    let obj = jwk.as_object().ok_or(JwksGuardError::NotAnObject)?;
    let kty = member_str(obj, "kty")?;
    // Required members, already in lexicographic order per kty.
    let required: &[&str] = match kty {
        "RSA" => &["e", "kty", "n"],
        "EC" => &["crv", "kty", "x", "y"],
        "OKP" => &["crv", "kty", "x"],
        "oct" => &["k", "kty"],
        other => {
            return Err(JwksGuardError::UnsupportedKty {
                kty: other.to_string(),
            })
        }
    };
    let mut json = String::from("{");
    for (i, member) in required.iter().enumerate() {
        let value = member_str(obj, member)?;
        if i > 0 {
            json.push(',');
        }
        // Member names and base64url values need no escaping beyond
        // what serde_json applies to a string; use it for exactness.
        json.push_str(&serde_json::to_string(member).expect("string serializes"));
        json.push(':');
        json.push_str(&serde_json::to_string(value).expect("string serializes"));
    }
    json.push('}');
    let digest = Sha256::digest(json.as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(digest))
}

/// Parse a JWKS document, rejecting any key that carries private
/// or symmetric material, and thumbprint every accepted key.
pub fn parse_public_jwks(doc: &Value) -> Result<Vec<PublicJwk>, JwksGuardError> {
    let keys = doc
        .get("keys")
        .and_then(Value::as_array)
        .ok_or(JwksGuardError::MissingKeys)?;
    let mut out = Vec::with_capacity(keys.len());
    for (i, key) in keys.iter().enumerate() {
        let obj = key.as_object().ok_or(JwksGuardError::KeyNotAnObject(i))?;
        let kid = member_str(obj, "kid")?.to_string();
        let kty = member_str(obj, "kty")?.to_string();
        if kty == "oct" {
            return Err(JwksGuardError::SymmetricKey { kid });
        }
        for param in FORBIDDEN_PARAMS {
            if obj.contains_key(*param) {
                return Err(JwksGuardError::PrivateParameter {
                    kid,
                    param,
                });
            }
        }
        let thumbprint = thumbprint_rfc7638(key)?;
        out.push(PublicJwk {
            kid,
            kty,
            thumbprint,
        });
    }
    Ok(out)
}

/// Outcome of looking a `kid` up in the currently held key set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KidLookup {
    /// The kid is held; value is its index in the key set.
    Found(usize),
    /// Unknown kid, and a refetch is allowed now (recorded).
    UnknownRefetchAllowed,
    /// Unknown kid, but the last refetch is too recent.
    UnknownRefetchRateLimited,
}

/// Rate limiter for unknown-`kid` JWKS refetches.
#[derive(Clone, Debug)]
pub struct UnknownKidRefetchGate {
    min_interval_secs: u64,
    last_refetch_at: Option<u64>,
}

impl UnknownKidRefetchGate {
    pub fn new(min_interval_secs: u64) -> Self {
        Self {
            min_interval_secs,
            last_refetch_at: None,
        }
    }

    /// Look `kid` up in `keys`. A hit never touches the gate. A
    /// miss records a refetch and allows it only when at least
    /// `min_interval_secs` elapsed since the previous one.
    pub fn lookup(&mut self, keys: &[PublicJwk], kid: &str, now_secs: u64) -> KidLookup {
        if let Some(idx) = keys.iter().position(|k| k.kid == kid) {
            return KidLookup::Found(idx);
        }
        match self.last_refetch_at {
            Some(t) if now_secs.saturating_sub(t) < self.min_interval_secs => {
                KidLookup::UnknownRefetchRateLimited
            }
            _ => {
                self.last_refetch_at = Some(now_secs);
                KidLookup::UnknownRefetchAllowed
            }
        }
    }
}
