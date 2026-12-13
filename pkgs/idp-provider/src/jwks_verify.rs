//! JWKS verifier key hygiene (code#24977): unknown-`kid` refetch
//! discipline, private/symmetric parameter rejection, and RFC 7638
//! thumbprints.
//!
//! A relying party that verifies tokens against a remote JWKS has
//! three classic failure modes, and this module models the guards
//! for each:
//!
//! * **Refetch storms.** A token arrives with an unknown `kid`.
//!   Refetching the JWKS is the right response to key rotation —
//!   and a denial-of-service amplifier if every forged token can
//!   force a fetch. Refetches are rate-limited: at most one per
//!   [`RefetchLimiter`] interval, and a still-unknown `kid` after a
//!   fresh fetch is rejected, never refetched again in a loop.
//! * **Private material in a public set.** A JWKS is a *public*
//!   document. Any JWK carrying private parameters (`d`, `p`, `q`,
//!   `dp`, `dq`, `qi` — or the symmetric key value `k`, or an `oct`
//!   key at all) is rejected at ingest: accepting it would mean
//!   trusting (and potentially leaking onward) key material that
//!   must never appear in a public key set.
//! * **Thumbprint drift.** The RFC 7638 thumbprint is computed over
//!   a canonical JSON of the *required* members only, in
//!   lexicographic order with no whitespace, hashed with SHA-256
//!   and base64url-encoded without padding. Optional members
//!   (`kid`, `use`, `alg`, …) never enter the hash — two encodings
//!   of the same key thumbprint identically.
//!
//! The module is std-only: the SHA-256 below is a compact
//! FIPS 180-4 implementation so the thumbprint path has no
//! dependency surface of its own. Its oracle is the worked example
//! of RFC 7638 §3.1, reproduced in the tests.

use std::collections::BTreeMap;
use std::collections::HashMap;

/// One JWK as a member map (name → JSON string value). JWK members
/// used by public verification keys are all string-valued
/// (base64url-encoded), so a flat map is the whole model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jwk {
    pub members: BTreeMap<String, String>,
}

impl Jwk {
    pub fn new(members: &[(&str, &str)]) -> Self {
        Jwk {
            members: members
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.members.get(name).map(|s| s.as_str())
    }

    pub fn kty(&self) -> Option<&str> {
        self.get("kty")
    }

    pub fn kid(&self) -> Option<&str> {
        self.get("kid")
    }
}

/// Members that carry private or symmetric key material. Their
/// presence in a purportedly public JWK is a hard rejection.
pub const PRIVATE_MEMBERS: [&str; 7] = ["d", "p", "q", "dp", "dq", "qi", "k"];

/// Why a JWK was rejected at ingest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JwkError {
    /// A private/symmetric member was present; carries its name.
    PrivateMember(String),
    /// The key type is symmetric (`oct`): it has no public half.
    SymmetricKeyType,
    /// A member required for the key type is absent.
    MissingMember(String),
    /// The key type is not one this verifier handles.
    UnsupportedKty(String),
}

/// Validate that a JWK is a public verification key of a handled
/// type, with every required member present and no private or
/// symmetric material. Ingest accepts nothing else.
pub fn validate_public_jwk(jwk: &Jwk) -> Result<(), JwkError> {
    let kty = jwk
        .kty()
        .ok_or_else(|| JwkError::MissingMember("kty".to_string()))?;
    // A symmetric key type has no public half at all; name that
    // before the member scan (an `oct` JWK necessarily carries `k`).
    if kty == "oct" {
        return Err(JwkError::SymmetricKeyType);
    }
    for name in PRIVATE_MEMBERS {
        if jwk.members.contains_key(name) {
            return Err(JwkError::PrivateMember(name.to_string()));
        }
    }
    let required: &[&str] = match kty {
        "RSA" => &["e", "n"],
        "EC" => &["crv", "x", "y"],
        "OKP" => &["crv", "x"],
        other => return Err(JwkError::UnsupportedKty(other.to_string())),
    };
    for name in required {
        if jwk.get(name).is_none() {
            return Err(JwkError::MissingMember(name.to_string()));
        }
    }
    Ok(())
}

/// The members that enter the RFC 7638 thumbprint for a key type,
/// in the lexicographic order the RFC's canonical JSON requires.
pub fn thumbprint_members(kty: &str) -> Option<&'static [&'static str]> {
    match kty {
        "RSA" => Some(&["e", "kty", "n"]),
        "EC" => Some(&["crv", "kty", "x", "y"]),
        "OKP" => Some(&["crv", "kty", "x"]),
        _ => None,
    }
}

/// The RFC 7638 canonical JSON: the required members only, in
/// lexicographic member order, no whitespace.
pub fn thumbprint_json(jwk: &Jwk) -> Result<String, JwkError> {
    validate_public_jwk(jwk)?;
    let kty = jwk.kty().unwrap();
    let names = thumbprint_members(kty).unwrap();
    let mut out = String::from("{");
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(name);
        out.push_str("\":\"");
        out.push_str(jwk.get(name).unwrap());
        out.push('"');
    }
    out.push('}');
    Ok(out)
}

/// RFC 7638 §3: base64url-without-padding of the SHA-256 of the
/// canonical JSON's UTF-8 bytes.
pub fn jwk_thumbprint_sha256(jwk: &Jwk) -> Result<String, JwkError> {
    let json = thumbprint_json(jwk)?;
    Ok(base64url_nopad(&sha256(json.as_bytes())))
}

/// base64url (RFC 4648 §5) without padding.
pub fn base64url_nopad(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[n as usize & 63] as char);
        }
    }
    out
}

/// Rate limiter for JWKS refetches: at most one refetch per
/// interval, however many unknown-`kid` tokens arrive.
#[derive(Clone, Debug)]
pub struct RefetchLimiter {
    pub min_interval_seconds: i64,
    last_refetch_unix: Option<i64>,
    pub refetch_count: u64,
}

impl RefetchLimiter {
    pub fn new(min_interval_seconds: i64) -> Self {
        RefetchLimiter {
            min_interval_seconds,
            last_refetch_unix: None,
            refetch_count: 0,
        }
    }

    /// Seconds until a refetch is allowed at `now_unix`; 0 when one
    /// is allowed now (including the first ever).
    pub fn cooldown_remaining(&self, now_unix: i64) -> i64 {
        match self.last_refetch_unix {
            None => 0,
            Some(last) => (last + self.min_interval_seconds - now_unix).max(0),
        }
    }

    /// Record and permit a refetch at `now_unix` if the interval
    /// has elapsed; otherwise refuse without recording.
    pub fn try_refetch(&mut self, now_unix: i64) -> bool {
        if self.cooldown_remaining(now_unix) > 0 {
            return false;
        }
        self.last_refetch_unix = Some(now_unix);
        self.refetch_count += 1;
        true
    }
}

/// Why a `kid` lookup did not yield a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookupError {
    /// Unknown `kid`, and the refetch limiter is cooling down.
    RateLimited { retry_after_seconds: i64 },
    /// Unknown `kid` even in the freshly refetched set (or the
    /// refetch produced nothing): the key does not exist.
    UnknownKid,
    /// A key in the (re)fetched set failed public-key validation.
    InvalidKey(JwkError),
}

/// A verifying key store: the current JWKS by `kid`, plus the
/// refetch limiter that disciplines unknown-`kid` handling.
#[derive(Clone, Debug)]
pub struct JwksStore {
    keys: HashMap<String, Jwk>,
    pub limiter: RefetchLimiter,
}

impl JwksStore {
    /// Build a store from a JWKS, validating every key at ingest.
    /// A set containing private material builds nothing.
    pub fn from_keys(keys: Vec<Jwk>, limiter: RefetchLimiter) -> Result<Self, JwkError> {
        let mut map = HashMap::new();
        for key in keys {
            validate_public_jwk(&key)?;
            let kid = key
                .kid()
                .ok_or_else(|| JwkError::MissingMember("kid".to_string()))?;
            map.insert(kid.to_string(), key);
        }
        Ok(JwksStore { keys: map, limiter })
    }

    pub fn get(&self, kid: &str) -> Option<&Jwk> {
        self.keys.get(kid)
    }

    /// Resolve a `kid`. A miss triggers at most one rate-limited
    /// refetch (the closure stands in for the HTTP fetch of the
    /// JWKS document); the refetched set replaces the current one
    /// and is validated before the second lookup.
    pub fn resolve(
        &mut self,
        kid: &str,
        now_unix: i64,
        refetch: impl FnOnce() -> Option<Vec<Jwk>>,
    ) -> Result<&Jwk, LookupError> {
        if self.keys.contains_key(kid) {
            return Ok(&self.keys[kid]);
        }
        let retry = self.limiter.cooldown_remaining(now_unix);
        if retry > 0 {
            return Err(LookupError::RateLimited {
                retry_after_seconds: retry,
            });
        }
        if !self.limiter.try_refetch(now_unix) {
            return Err(LookupError::RateLimited {
                retry_after_seconds: self.limiter.cooldown_remaining(now_unix),
            });
        }
        let fresh = refetch().ok_or(LookupError::UnknownKid)?;
        let mut map = HashMap::new();
        for key in fresh {
            validate_public_jwk(&key).map_err(LookupError::InvalidKey)?;
            let k = key
                .kid()
                .ok_or_else(|| LookupError::InvalidKey(JwkError::MissingMember("kid".into())))?;
            map.insert(k.to_string(), key);
        }
        self.keys = map;
        self.keys.get(kid).ok_or(LookupError::UnknownKid)
    }
}

// --- SHA-256 (FIPS 180-4), compact std-only implementation. ---

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data` (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
