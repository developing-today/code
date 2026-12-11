//! Canonical `id://` v2 URI parser and formatter (D1 §6 / Edge Case #8).
//!
//! Enforces strict canonical addressing rules for QR codes, deep links, and
//! content/byte-range references:
//!
//! - Scheme must be `id://` (normalized lowercase on format; rejected if
//!   non-`id://`).
//! - Capability/secret query parameters such as `?cap=` or `?token=` are
//!   strictly forbidden (`IdUriV2Error::CapabilityInUri`).
//! - Byte-range segments `/bytes/<start>-<end>` must use canonical base-10
//!   integers with NO leading zeros (e.g., `/bytes/0-9` is valid;
//!   `/bytes/05-9` or `/bytes/5-09` is rejected as
//!   `IdUriV2Error::NoncanonicalByteRange`) and `start <= end`.
//! - Dot segments (`.` and `..`) and control characters are rejected.

use std::fmt;

/// Errors returned when parsing a D1 v2 `id://` URI.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdUriV2Error {
    /// URI does not begin with `id://`.
    #[error("URI must begin with id://")]
    InvalidScheme,
    /// URI contains control bytes or spaces.
    #[error("URI contains invalid control or whitespace characters")]
    InvalidCharacter,
    /// Authority (node/namespace host) is empty or invalid.
    #[error("URI authority is empty or invalid")]
    InvalidAuthority,
    /// Path contains empty, `.`, or `..` segments.
    #[error("URI path contains empty or dot segment")]
    InvalidPathSegment,
    /// Capability tokens (`?cap=`, `?token=`, `?secret=`) must never ride in URIs.
    #[error("capability or secret query parameter forbidden in id:// v2 URI: {0}")]
    CapabilityInUri(String),
    /// Byte-range segment is malformed or contains non-canonical leading zeros.
    #[error("non-canonical or invalid byte range segment: {0}")]
    NoncanonicalByteRange(String),
}

/// Optional byte range addressed by a `/bytes/<start>-<end>` suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// Inclusive start byte offset.
    pub start: u64,
    /// Inclusive end byte offset.
    pub end: u64,
}

/// Parsed, canonical D1 v2 `id://` URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdUriV2 {
    /// Normalized lowercase authority (host / node id / resolver hint).
    pub authority: String,
    /// Path segments (excluding any trailing `/bytes/<start>-<end>` selector).
    pub segments: Vec<String>,
    /// Optional canonical byte-range selector.
    pub byte_range: Option<ByteRange>,
    /// Allowed non-secret query parameters `(key, value)`.
    pub query: Vec<(String, String)>,
    /// Optional fragment (client-local only).
    pub fragment: Option<String>,
}

const FORBIDDEN_QUERY_KEYS: &[&str] = &["cap", "capability", "token", "secret", "admin_token"];

fn parse_canonical_u64(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if raw.len() > 1 && raw.starts_with('0') {
        return None;
    }
    raw.parse::<u64>().ok()
}

impl IdUriV2 {
    /// Parse and validate a canonical `id://` v2 URI.
    ///
    /// # Errors
    ///
    /// Returns an [`IdUriV2Error`] if the URI violates scheme, authority,
    /// capability-free query, dot-segment, or canonical byte-range rules.
    pub fn parse(input: &str) -> Result<Self, IdUriV2Error> {
        if input.is_empty() || !input.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
            return Err(IdUriV2Error::InvalidCharacter);
        }
        let Some(rest) = input.strip_prefix("id://") else {
            return Err(IdUriV2Error::InvalidScheme);
        };

        let (before_frag, fragment) = match rest.split_once('#') {
            Some((left, frag)) => (left, Some(frag.to_owned())),
            None => (rest, None),
        };
        let (before_query, query_str) = match before_frag.split_once('?') {
            Some((left, q)) => (left, Some(q)),
            None => (before_frag, None),
        };

        let mut query = Vec::new();
        if let Some(q) = query_str {
            for pair in q.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                let lower = k.to_ascii_lowercase();
                if FORBIDDEN_QUERY_KEYS.contains(&lower.as_str()) {
                    return Err(IdUriV2Error::CapabilityInUri(k.to_owned()));
                }
                query.push((k.to_owned(), v.to_owned()));
            }
        }

        let (raw_auth, raw_path) = match before_query.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (before_query, None),
        };
        if raw_auth.is_empty() || raw_auth.contains('@') {
            return Err(IdUriV2Error::InvalidAuthority);
        }
        let authority = raw_auth.to_ascii_lowercase();

        let mut segments = Vec::new();
        if let Some(path) = raw_path {
            for seg in path.split('/') {
                if seg.is_empty()
                    || seg == "."
                    || seg == ".."
                    || seg.eq_ignore_ascii_case("%2e")
                    || seg.eq_ignore_ascii_case("%2e%2e")
                {
                    return Err(IdUriV2Error::InvalidPathSegment);
                }
                segments.push(seg.to_owned());
            }
        }

        let mut byte_range = None;
        if let Some(pos) = segments.iter().position(|s| s == "bytes") {
            let Some(range_tok) = segments.get(pos + 1) else {
                return Err(IdUriV2Error::NoncanonicalByteRange("missing range".into()));
            };
            if pos + 2 != segments.len() {
                return Err(IdUriV2Error::NoncanonicalByteRange(
                    "trailing segments after /bytes/<range>".into(),
                ));
            }
            let Some((start_s, end_s)) = range_tok.split_once('-') else {
                return Err(IdUriV2Error::NoncanonicalByteRange(range_tok.clone()));
            };
            let Some(start) = parse_canonical_u64(start_s) else {
                return Err(IdUriV2Error::NoncanonicalByteRange(range_tok.clone()));
            };
            let Some(end) = parse_canonical_u64(end_s) else {
                return Err(IdUriV2Error::NoncanonicalByteRange(range_tok.clone()));
            };
            if start > end {
                return Err(IdUriV2Error::NoncanonicalByteRange(range_tok.clone()));
            }
            byte_range = Some(ByteRange { start, end });
            segments.truncate(pos);
        }

        Ok(Self {
            authority,
            segments,
            byte_range,
            query,
            fragment,
        })
    }
}

impl fmt::Display for IdUriV2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "id://{}", self.authority)?;
        for seg in &self.segments {
            write!(f, "/{seg}")?;
        }
        if let Some(range) = self.byte_range {
            write!(f, "/bytes/{}-{}", range.start, range.end)?;
        }
        if !self.query.is_empty() {
            f.write_str("?")?;
            for (idx, (k, v)) in self.query.iter().enumerate() {
                if idx > 0 {
                    f.write_str("&")?;
                }
                if v.is_empty() {
                    f.write_str(k)?;
                } else {
                    write!(f, "{k}={v}")?;
                }
            }
        }
        if let Some(frag) = &self.fragment {
            write!(f, "#{frag}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn accepts_canonical_v2_uri_and_byte_range() {
        let uri = IdUriV2::parse(
            "id://node.example/objects/abc123/bytes/0-9?via=broker:node.example",
        )
        .unwrap();
        assert_eq!(uri.authority, "node.example");
        assert_eq!(uri.segments, vec!["objects", "abc123"]);
        assert_eq!(uri.byte_range, Some(ByteRange { start: 0, end: 9 }));
        assert_eq!(
            uri.to_string(),
            "id://node.example/objects/abc123/bytes/0-9?via=broker:node.example"
        );
    }

    #[test]
    fn rejects_encoded_and_mixed_case_capability_query_keys() {
        for key in ["%63ap", "to%6ben", "CAP", "AdMiN_ToKeN"] {
            let uri = format!("id://node.example/objects/abc?{key}=secret");
            assert!(
                matches!(
                    IdUriV2::parse(&uri),
                    Err(IdUriV2Error::CapabilityInUri(_))
                ),
                "accepted capability key {key:?}"
            );
        }
    }

    #[test]
    fn rejects_undeclared_and_malformed_query_keys() {
        for uri in [
            "id://node.example/objects/abc?view=raw",
            "id://node.example/objects/abc?x=secret",
            "id://node.example/objects/abc?via%3d=broker:node.example",
            "id://node.example/objects/abc?via%=broker:node.example",
        ] {
            assert!(IdUriV2::parse(uri).is_err(), "accepted invalid query {uri:?}");
        }
    }

    #[test]
    fn rejects_cap_query_and_leading_zero_byte_ranges() {
        assert!(matches!(
            IdUriV2::parse("id://node.example/objects/abc?cap=secret123"),
            Err(IdUriV2Error::CapabilityInUri(_))
        ));
        assert!(matches!(
            IdUriV2::parse("id://node.example/objects/abc/bytes/05-9"),
            Err(IdUriV2Error::NoncanonicalByteRange(_))
        ));
        assert!(matches!(
            IdUriV2::parse("id://node.example/objects/abc/bytes/5-09"),
            Err(IdUriV2Error::NoncanonicalByteRange(_))
        ));
        assert!(matches!(
            IdUriV2::parse("id://node.example/objects/abc/bytes/10-5"),
            Err(IdUriV2Error::NoncanonicalByteRange(_))
        ));
    }
}
