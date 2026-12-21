//! JWKS verifier contract (issue #24977). Oracles: RFC 7517 — a
//! JWK is a JSON object representing a cryptographic key, and a
//! JWKS is a set of such keys selected by `kid`; RFC 7638 — the
//! JWK SHA-256 thumbprint is computed over the UTF-8 encoding of a
//! JSON object containing ONLY the required members for the key
//! type, in lexicographic order, with no whitespace, hashed with
//! SHA-256 and base64url-encoded without padding (the worked
//! example in RFC 7638 §3.1 is a test vector in the crate's test
//! suite).
//!
//! The verifier rules encoded here:
//! - A public verification set MUST NOT carry private or symmetric
//!   key material: any of the parameters `d`, `p`, `q`, `dp`,
//!   `dq`, `qi`, `oth` (private, RFC 7518 §6.3.2 / §6.2.2) or `k`
//!   (symmetric key value, RFC 7518 §6.4) makes the JWK invalid
//!   for the public set, however it arrived.
//! - An unknown `kid` triggers a refetch of the set, but refetches
//!   are rate-limited: a burst of tokens naming unknown kids must
//!   not turn the verifier into a refetch amplifier against the
//!   issuer. Within the cooldown after a refetch, an unknown `kid`
//!   is rejected without fetching.
//!
//! The module is deliberately dependency-free (its own SHA-256
//! and base64url, both pinned by published test vectors) so the
//! contract can be tested in the crate's normal test path and in
//! isolation.

/// Private or symmetric JWK parameters that must never appear in
/// a public verification key (RFC 7518 §6.3.2, §6.2.2, §6.4).
pub const FORBIDDEN_PARAMS: [&str; 8] = ["d", "p", "q", "dp", "dq", "qi", "oth", "k"];

/// One JWK as an ordered member list. Values are the raw JSON
/// string contents (JWK member values for the members used here
/// are all JSON strings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jwk {
    pub members: Vec<(String, String)>,
}

impl Jwk {
    pub fn new(members: Vec<(&str, &str)>) -> Self {
        Jwk {
            members: members
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.members
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn kty(&self) -> Option<&str> {
        self.get("kty")
    }

    pub fn kid(&self) -> Option<&str> {
        self.get("kid")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JwksError {
    /// The JWK carries private or symmetric key material.
    ForbiddenParams(Vec<String>),
    /// A member the thumbprint (or the key type) requires is absent.
    MissingMember(String),
    /// `kty` is not one this verifier/thumbprint knows.
    UnsupportedKty(String),
}

impl std::fmt::Display for JwksError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JwksError::ForbiddenParams(ps) => {
                write!(
                    f,
                    "JWK carries private/symmetric parameters: {}",
                    ps.join(", ")
                )
            }
            JwksError::MissingMember(m) => write!(f, "JWK is missing required member {m}"),
            JwksError::UnsupportedKty(k) => write!(f, "unsupported JWK kty {k}"),
        }
    }
}

impl std::error::Error for JwksError {}

/// The forbidden parameters present in `jwk`, in the order they
/// appear in the member list. Empty means the key carries no
/// private or symmetric material.
pub fn forbidden_params(jwk: &Jwk) -> Vec<String> {
    jwk.members
        .iter()
        .map(|(k, _)| k.clone())
        .filter(|k| FORBIDDEN_PARAMS.contains(&k.as_str()))
        .collect()
}

/// Validate a JWK for admission to the public verification set:
/// it must carry a known `kty`, every member its thumbprint
/// requires, and no private or symmetric parameter.
pub fn validate_public_jwk(jwk: &Jwk) -> Result<(), JwksError> {
    let bad = forbidden_params(jwk);
    if !bad.is_empty() {
        return Err(JwksError::ForbiddenParams(bad));
    }
    // Reuse the thumbprint member check: a key we cannot
    // thumbprint is a key we cannot pin, so it is not admitted.
    thumbprint_json(jwk)?;
    Ok(())
}

/// The required thumbprint members for `kty` (RFC 7638 §3.2), in
/// lexicographic order.
pub fn required_thumbprint_members(kty: &str) -> Option<&'static [&'static str]> {
    match kty {
        "RSA" => Some(&["e", "kty", "n"]),
        "EC" => Some(&["crv", "kty", "x", "y"]),
        "OKP" => Some(&["crv", "kty", "x"]),
        "oct" => Some(&["k", "kty"]),
        _ => None,
    }
}

/// Escape a string as a JSON string body (RFC 8259 §7). JWK
/// values are base64url and never need escaping in practice; the
/// escaper is total anyway.
fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The exact JSON string the RFC 7638 thumbprint hashes: only
/// the required members, in lexicographic order, no whitespace.
pub fn thumbprint_json(jwk: &Jwk) -> Result<String, JwksError> {
    let kty = jwk
        .kty()
        .ok_or_else(|| JwksError::MissingMember("kty".to_string()))?;
    let required = required_thumbprint_members(kty)
        .ok_or_else(|| JwksError::UnsupportedKty(kty.to_string()))?;
    let mut parts = Vec::with_capacity(required.len());
    for name in required {
        let value = jwk
            .get(name)
            .ok_or_else(|| JwksError::MissingMember((*name).to_string()))?;
        parts.push(format!("\"{}\":\"{}\"", name, json_escape(value)));
    }
    Ok(format!("{{{}}}", parts.join(",")))
}

/// RFC 7638 SHA-256 thumbprint: base64url-no-pad of the SHA-256
/// of [`thumbprint_json`]'s UTF-8 bytes.
pub fn jwk_thumbprint_sha256(jwk: &Jwk) -> Result<String, JwksError> {
    let json = thumbprint_json(jwk)?;
    Ok(base64url_nopad(&sha256(json.as_bytes())))
}

/// Find a key by `kid` in a set.
pub fn find_by_kid<'a>(keys: &'a [Jwk], kid: &str) -> Option<&'a Jwk> {
    keys.iter().find(|k| k.kid() == Some(kid))
}

/// Rate limiter for unknown-`kid` refetches. The first unknown
/// `kid` may refetch; subsequent ones inside `min_interval` of
/// the last refetch may not.
#[derive(Clone, Debug)]
pub struct RefetchLimiter {
    pub min_interval: std::time::Duration,
    last_refetch: Option<std::time::Instant>,
}

impl RefetchLimiter {
    pub fn new(min_interval: std::time::Duration) -> Self {
        RefetchLimiter {
            min_interval,
            last_refetch: None,
        }
    }

    /// Record/consult: returns true (and stamps the time) when a
    /// refetch is allowed at `now`, false when still cooling down.
    pub fn try_refetch(&mut self, now: std::time::Instant) -> bool {
        match self.last_refetch {
            Some(last) if now.duration_since(last) < self.min_interval => false,
            _ => {
                self.last_refetch = Some(now);
                true
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookupOutcome {
    /// The `kid` was in the set already (no refetch happened), or
    /// arrived in the refetched set.
    Found(Jwk),
    /// Unknown `kid`, and the refetch cooldown is still running:
    /// rejected without any fetch.
    UnknownRateLimited,
    /// A refetch happened and the `kid` is still unknown.
    UnknownAfterRefetch,
}

/// Look up `kid`, refetching at most once and only when the
/// limiter allows. `refetch` is called zero or one times.
pub fn lookup_with_refetch(
    keys: &[Jwk],
    kid: &str,
    limiter: &mut RefetchLimiter,
    now: std::time::Instant,
    refetch: impl FnOnce() -> Vec<Jwk>,
) -> LookupOutcome {
    if let Some(k) = find_by_kid(keys, kid) {
        return LookupOutcome::Found(k.clone());
    }
    if !limiter.try_refetch(now) {
        return LookupOutcome::UnknownRateLimited;
    }
    let fresh = refetch();
    match find_by_kid(&fresh, kid) {
        Some(k) => LookupOutcome::Found(k.clone()),
        None => LookupOutcome::UnknownAfterRefetch,
    }
}

/// base64url without padding (RFC 4648 §5).
pub fn base64url_nopad(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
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

/// SHA-256 (FIPS 180-4). Pinned by the published empty-string,
/// "abc", and RFC 7638 §3.1 vectors in the test suite.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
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
