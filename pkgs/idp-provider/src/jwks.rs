//! JWKS verifier contract (issue #24977). Oracles: RFC 7517 §4 —
//! a JWK is a JSON object whose `kty` member identifies the key
//! family, with `kid` selecting among keys in a set; RFC 7517 §5 —
//! a JWK Set is a JSON object with a `keys` array; RFC 7518 §6 —
//! the per-family public members (RSA: `e`, `n`; EC: `crv`, `x`,
//! `y`; OKP: `crv`, `x`) and the private members (`d`, `p`, `q`,
//! `dp`, `dq`, `qi`, `oth`) plus the symmetric member `k`, none of
//! which may ever appear in key material a verifier accepts from a
//! public JWKS document — a set carrying private or symmetric
//! parameters is compromised or misconfigured, so parsing fails
//! closed; RFC 7638 §3 — the JWK thumbprint is the base64url
//! SHA-256 of the canonical JSON built from only the required
//! members (plus `kty`) in lexicographic order, so extra members
//! (`kid`, `use`, `alg`) and input member order cannot change it.
//!
//! Rotation behaviour: a verifier resolves a token's `kid`
//! against its cached set; an unknown `kid` may mean the issuer
//! rotated keys, so exactly one refetch is permitted — but
//! refetches are rate-limited by a caller-supplied cooldown over
//! an abstract clock, so a stream of forged unknown `kid`s cannot
//! turn the verifier into a request amplifier against the issuer.
//! Every refetch attempt (successful, still-unknown, or failed)
//! consumes the cooldown. The module is deliberately
//! transport-free (the fetch is a caller-supplied closure) so the
//! contract can be tested in the crate's normal test path.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Members that carry private or symmetric key material (RFC 7518
/// §6.3.2, §6.4.1, §6.5.1 and §6.4). Any one of them present in a
/// JWK offered to the verifier rejects the key — and the set that
/// carried it.
pub const PRIVATE_OR_SYMMETRIC_MEMBERS: [&str; 8] =
    ["d", "p", "q", "dp", "dq", "qi", "oth", "k"];

/// Why a JWK or JWK Set could not be accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JwkError {
    /// The JWK (or JWKS document) is not a JSON object.
    NotAnObject,
    /// A required member is absent.
    MissingMember(&'static str),
    /// A member is present but is not a JSON string.
    MemberNotString(&'static str),
    /// The key carries this private or symmetric member.
    PrivateMaterial(&'static str),
    /// `kty` is not a public asymmetric family this verifier
    /// accepts (`RSA`, `EC`, `OKP`); symmetric `oct` keys are
    /// rejected here as well as by the `k` member check.
    UnsupportedKty(String),
    /// A base64url member does not decode (unpadded base64url,
    /// RFC 7515 Appendix C).
    InvalidBase64Url(&'static str),
    /// The JWKS document has no `keys` array (RFC 7517 §5).
    MissingKeys,
    /// Two keys in one set share a `kid`, so `kid` selection
    /// would be ambiguous.
    DuplicateKid(String),
}

fn member_str<'a>(obj: &'a serde_json::Map<String, Value>, name: &'static str) -> Result<&'a str, JwkError> {
    match obj.get(name) {
        None => Err(JwkError::MissingMember(name)),
        Some(Value::String(s)) => Ok(s.as_str()),
        Some(_) => Err(JwkError::MemberNotString(name)),
    }
}

fn optional_str(obj: &serde_json::Map<String, Value>, name: &'static str) -> Result<Option<String>, JwkError> {
    match obj.get(name) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(JwkError::MemberNotString(name)),
    }
}

/// One verified public key: parsed from a JWK that carried no
/// private or symmetric material and whose required public
/// members are present and well-formed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Jwk {
    kty: String,
    kid: Option<String>,
    key_use: Option<String>,
    alg: Option<String>,
    /// The RFC 7638 required members for this `kty` (excluding
    /// `kty` itself), in lexicographic order.
    required: Vec<(&'static str, String)>,
}

impl Jwk {
    /// Parse and validate one JWK (RFC 7517 §4, RFC 7518 §6).
    /// Fails closed: private or symmetric members, an unsupported
    /// `kty`, a missing required member, or a malformed
    /// base64url member each reject the key.
    pub fn parse(value: &Value) -> Result<Jwk, JwkError> {
        let obj = value.as_object().ok_or(JwkError::NotAnObject)?;
        for name in PRIVATE_OR_SYMMETRIC_MEMBERS {
            if obj.contains_key(name) {
                return Err(JwkError::PrivateMaterial(name));
            }
        }
        let kty = member_str(obj, "kty")?;
        // (member name, is base64url) in lexicographic order.
        let spec: &[(&'static str, bool)] = match kty {
            "RSA" => &[("e", true), ("n", true)],
            "EC" => &[("crv", false), ("x", true), ("y", true)],
            "OKP" => &[("crv", false), ("x", true)],
            other => return Err(JwkError::UnsupportedKty(other.to_string())),
        };
        let mut required = Vec::with_capacity(spec.len());
        for &(name, is_b64) in spec {
            let v = member_str(obj, name)?;
            if v.is_empty() {
                return Err(JwkError::MissingMember(name));
            }
            if is_b64 && URL_SAFE_NO_PAD.decode(v).is_err() {
                return Err(JwkError::InvalidBase64Url(name));
            }
            required.push((name, v.to_string()));
        }
        Ok(Jwk {
            kty: kty.to_string(),
            kid: optional_str(obj, "kid")?,
            key_use: optional_str(obj, "use")?,
            alg: optional_str(obj, "alg")?,
            required,
        })
    }

    /// The key family (`kty`), e.g. `"RSA"`.
    pub fn kty(&self) -> &str {
        &self.kty
    }

    /// The key id (`kid`) selecting this key, if the JWK named one.
    pub fn kid(&self) -> Option<&str> {
        self.kid.as_deref()
    }

    /// The declared public key use (`use`), if present.
    pub fn key_use(&self) -> Option<&str> {
        self.key_use.as_deref()
    }

    /// The declared algorithm (`alg`), if present.
    pub fn alg(&self) -> Option<&str> {
        self.alg.as_deref()
    }

    /// One member's value by name: a required member, or `kty`,
    /// `kid`, `use`, `alg`.
    pub fn member(&self, name: &str) -> Option<&str> {
        match name {
            "kty" => Some(&self.kty),
            "kid" => self.kid.as_deref(),
            "use" => self.key_use.as_deref(),
            "alg" => self.alg.as_deref(),
            _ => self
                .required
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.as_str()),
        }
    }

    /// The RFC 7638 §3 canonical JSON: only the required members
    /// and `kty`, names in lexicographic order, no whitespace.
    /// This exact string is the thumbprint hash input.
    pub fn thumbprint_input(&self) -> String {
        let mut all: Vec<(&str, &str)> = self
            .required
            .iter()
            .map(|(n, v)| (*n, v.as_str()))
            .collect();
        all.push(("kty", &self.kty));
        all.sort_by(|a, b| a.0.cmp(b.0));
        let mut out = String::from("{");
        for (i, (name, value)) in all.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(name);
            out.push_str("\":\"");
            escape_json_string(value, &mut out);
            out.push('"');
        }
        out.push('}');
        out
    }

    /// The RFC 7638 §3 JWK thumbprint: base64url (unpadded)
    /// SHA-256 of [`Jwk::thumbprint_input`]. Invariant under
    /// extra members and input member order by construction.
    pub fn thumbprint(&self) -> String {
        URL_SAFE_NO_PAD.encode(Sha256::digest(self.thumbprint_input().as_bytes()))
    }
}

/// Minimal JSON string escaping for the thumbprint canonical
/// form. Thumbprint member values are base64url strings and
/// curve names, so this is defence in depth, not load-bearing.
fn escape_json_string(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
}

/// A parsed JWK Set (RFC 7517 §5): every key validated, `kid`s
/// unique among the keys that carry one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Jwks {
    keys: Vec<Jwk>,
}

impl Jwks {
    /// Parse a JWKS document. Fails closed: any key in the set
    /// carrying private or symmetric material rejects the whole
    /// document, as does a duplicated `kid`.
    pub fn parse(doc: &Value) -> Result<Jwks, JwkError> {
        let obj = doc.as_object().ok_or(JwkError::NotAnObject)?;
        let arr = obj
            .get("keys")
            .and_then(Value::as_array)
            .ok_or(JwkError::MissingKeys)?;
        let mut keys: Vec<Jwk> = Vec::with_capacity(arr.len());
        for value in arr {
            let key = Jwk::parse(value)?;
            if let Some(kid) = key.kid() {
                if keys.iter().any(|k| k.kid() == Some(kid)) {
                    return Err(JwkError::DuplicateKid(kid.to_string()));
                }
            }
            keys.push(key);
        }
        Ok(Jwks { keys })
    }

    /// The key selected by `kid`, if the set carries one.
    pub fn get(&self, kid: &str) -> Option<&Jwk> {
        self.keys.iter().find(|k| k.kid() == Some(kid))
    }

    /// Every key in the set, in document order.
    pub fn keys(&self) -> &[Jwk] {
        &self.keys
    }

    /// Number of keys in the set.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// True when the set carries no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Marker error returned by a caller-supplied JWKS fetch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FetchError;

/// How one [`KeyCache::resolve`] call ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResolveOutcome {
    /// The `kid` was already in the cached set; no fetch ran.
    Cached,
    /// The `kid` was unknown, one refetch ran, and the fresh set
    /// carries the key.
    Refreshed,
    /// The `kid` is unknown and the refetch cooldown has not
    /// elapsed; no fetch ran.
    RateLimited,
    /// One refetch ran and the fresh set still has no such `kid`.
    UnknownAfterRefetch,
    /// One refetch ran and the fetch itself failed; the previous
    /// set is kept.
    FetchFailed,
}

/// A verifier's cached key set with rate-limited refetch on
/// unknown `kid` (key rotation vs. refetch-storm defence). The
/// clock is abstract — callers pass seconds from any monotonic
/// source — so the policy is testable without real time.
pub struct KeyCache {
    jwks: Jwks,
    refetch_cooldown_secs: u64,
    last_refetch_at: Option<u64>,
}

impl KeyCache {
    /// A cache over `jwks` that permits at most one refetch per
    /// `refetch_cooldown_secs`.
    pub fn new(jwks: Jwks, refetch_cooldown_secs: u64) -> KeyCache {
        KeyCache {
            jwks,
            refetch_cooldown_secs,
            last_refetch_at: None,
        }
    }

    /// The key selected by `kid` in the current set, if any.
    pub fn get(&self, kid: &str) -> Option<&Jwk> {
        self.jwks.get(kid)
    }

    /// When the last refetch attempt ran, if any ever has.
    pub fn last_refetch_at(&self) -> Option<u64> {
        self.last_refetch_at
    }

    /// Resolve `kid`, refetching at most once and only outside
    /// the cooldown. A cached key never triggers a fetch. Every
    /// attempt — successful, still-unknown, or failed — records
    /// `now` as the last refetch time, so unknown-`kid` floods
    /// and a flapping issuer both stay rate-limited; a failed
    /// fetch keeps the previous set.
    pub fn resolve<F>(&mut self, kid: &str, now: u64, fetch: F) -> ResolveOutcome
    where
        F: FnOnce() -> Result<Jwks, FetchError>,
    {
        if self.jwks.get(kid).is_some() {
            return ResolveOutcome::Cached;
        }
        if let Some(last) = self.last_refetch_at {
            if now.saturating_sub(last) < self.refetch_cooldown_secs {
                return ResolveOutcome::RateLimited;
            }
        }
        self.last_refetch_at = Some(now);
        match fetch() {
            Ok(fresh) => {
                self.jwks = fresh;
                if self.jwks.get(kid).is_some() {
                    ResolveOutcome::Refreshed
                } else {
                    ResolveOutcome::UnknownAfterRefetch
                }
            }
            Err(FetchError) => ResolveOutcome::FetchFailed,
        }
    }
}
