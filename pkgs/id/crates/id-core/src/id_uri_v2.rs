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
    /// Query keys must use their exact canonical spelling and valid escapes.
    #[error("invalid or non-canonical query key in id:// v2 URI: {0}")]
    InvalidQueryKey(String),
    /// The key is well-formed but is not part of the v2 query vocabulary.
    #[error("undeclared query parameter in id:// v2 URI: {0}")]
    UndeclaredQueryParameter(String),
    /// Byte-range segment is malformed or contains non-canonical leading zeros.
    #[error("non-canonical or invalid byte range segment: {0}")]
    NoncanonicalByteRange(String),
}

impl IdUriV2Error {
    /// Stable machine-readable error code for structured diagnostics.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidScheme => "invalid_scheme",
            Self::InvalidCharacter => "invalid_character",
            Self::InvalidAuthority => "invalid_authority",
            Self::InvalidPathSegment => "invalid_path_segment",
            Self::CapabilityInUri(_) => "capability_in_uri",
            Self::InvalidQueryKey(_) => "invalid_query_key",
            Self::UndeclaredQueryParameter(_) => "undeclared_query_parameter",
            Self::NoncanonicalByteRange(_) => "noncanonical_byte_range",
        }
    }
}

/// Optional byte range addressed by a `/bytes/<start>-<end>` suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// Inclusive start byte offset.
    pub start: u64,
    /// Inclusive end byte offset.
    pub end: u64,
}

impl ByteRange {
    /// Whether the range is empty because its end precedes its start.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.end < self.start
    }

    /// Number of bytes covered by this inclusive range (saturating at `u64::MAX`).
    #[must_use]
    pub const fn len(self) -> u64 {
        if self.end < self.start {
            0
        } else {
            (self.end - self.start).saturating_add(1)
        }
    }

    /// Whether `offset` falls within `[start, end]` inclusive.
    #[must_use]
    pub const fn contains(self, offset: u64) -> bool {
        offset >= self.start && offset <= self.end
    }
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
const DECLARED_QUERY_KEYS: &[&str] = &["via"];

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn decode_query_key(raw: &str) -> Result<String, IdUriV2Error> {
    const fn hex_value(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }

    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let (Some(high), Some(low)) = (
                bytes.get(index + 1).copied().and_then(hex_value),
                bytes.get(index + 2).copied().and_then(hex_value),
            ) else {
                return Err(IdUriV2Error::InvalidQueryKey(raw.to_owned()));
            };
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }

    String::from_utf8(decoded).map_err(|_| IdUriV2Error::InvalidQueryKey(raw.to_owned()))
}

fn validate_query_key(raw: &str) -> Result<(), IdUriV2Error> {
    let decoded = decode_query_key(raw)?;
    let lowercase = decoded.to_ascii_lowercase();
    if FORBIDDEN_QUERY_KEYS.contains(&lowercase.as_str()) {
        return Err(IdUriV2Error::CapabilityInUri(raw.to_owned()));
    }
    if raw != decoded || decoded != decoded.to_ascii_lowercase() {
        return Err(IdUriV2Error::InvalidQueryKey(raw.to_owned()));
    }
    if !DECLARED_QUERY_KEYS.contains(&decoded.as_str()) {
        return Err(IdUriV2Error::UndeclaredQueryParameter(raw.to_owned()));
    }
    Ok(())
}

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
    /// Whether this URI carries a `/bytes/<start>-<end>` selector.
    #[must_use]
    pub const fn has_byte_range(&self) -> bool {
        self.byte_range.is_some()
    }

    /// Whether this URI carries a client-local fragment.
    #[must_use]
    pub const fn has_fragment(&self) -> bool {
        self.fragment.is_some()
    }

    /// First query parameter value matching `key`, if present.
    #[must_use]
    pub fn query_value(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// All declared `via` resolver hints, in URI order.
    #[must_use]
    pub fn via_hints(&self) -> Vec<&str> {
        self.query
            .iter()
            .filter(|(k, _)| k == "via")
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// Parse and validate a canonical `id://` v2 URI.
    ///
    /// # Errors
    ///
    /// Returns an [`IdUriV2Error`] if the URI violates scheme, authority,
    /// the closed capability-free query grammar, dot-segment, or canonical
    /// byte-range rules.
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
                validate_query_key(k)?;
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
            "id://node.example/objects/abc123/bytes/0-9?via=broker:node.example&via=pkarr:key",
        )
        .unwrap();
        assert_eq!(uri.authority, "node.example");
        assert_eq!(uri.segments, vec!["objects", "abc123"]);
        assert_eq!(uri.byte_range, Some(ByteRange { start: 0, end: 9 }));
        assert_eq!(
            uri.query,
            vec![
                ("via".to_owned(), "broker:node.example".to_owned()),
                ("via".to_owned(), "pkarr:key".to_owned()),
            ]
        );
        assert_eq!(
            uri.to_string(),
            "id://node.example/objects/abc123/bytes/0-9?via=broker:node.example&via=pkarr:key"
        );
    }

    #[test]
    fn rejects_encoded_and_mixed_case_capability_query_keys() {
        for key in FORBIDDEN_QUERY_KEYS {
            let literal = format!("id://node.example/objects/abc?{key}=secret");
            assert!(matches!(
                IdUriV2::parse(&literal),
                Err(IdUriV2Error::CapabilityInUri(_))
            ));

            // Oracle: every forbidden key remains forbidden when any one
            // ASCII byte is percent-encoded; classification is performed on
            // the decoded key, not only its raw spelling.
            for index in 0..key.len() {
                let encoded = format!(
                    "{}%{:02X}{}",
                    &key[..index],
                    key.as_bytes()[index],
                    &key[index + 1..]
                );
                let uri = format!("id://node.example/objects/abc?{encoded}=secret");
                assert!(
                    matches!(IdUriV2::parse(&uri), Err(IdUriV2Error::CapabilityInUri(_))),
                    "accepted capability key {encoded:?}"
                );
            }
        }

        for key in ["%63ap", "to%6ben", "CAP", "ToKeN", "AdMiN_ToKeN"] {
            let uri = format!("id://node.example/objects/abc?{key}=secret");
            assert!(
                matches!(IdUriV2::parse(&uri), Err(IdUriV2Error::CapabilityInUri(_))),
                "accepted capability key {key:?}"
            );
        }
    }

    #[test]
    fn rejects_undeclared_and_malformed_query_keys() {
        for (uri, expected) in [
            (
                "id://node.example/objects/abc?view=raw",
                IdUriV2Error::UndeclaredQueryParameter("view".to_owned()),
            ),
            (
                "id://node.example/objects/abc?x=secret",
                IdUriV2Error::UndeclaredQueryParameter("x".to_owned()),
            ),
            (
                "id://node.example/objects/abc?via%3d=broker:node.example",
                IdUriV2Error::InvalidQueryKey("via%3d".to_owned()),
            ),
            (
                "id://node.example/objects/abc?via%=broker:node.example",
                IdUriV2Error::InvalidQueryKey("via%".to_owned()),
            ),
        ] {
            assert_eq!(IdUriV2::parse(uri).unwrap_err(), expected, "{uri:?}");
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

    #[test]
    fn byte_range_query_and_error_code_helpers_work() {
        let range = ByteRange { start: 4, end: 9 };
        assert_eq!(range.len(), 6);
        assert!(range.contains(4));
        assert!(range.contains(9));
        assert!(!range.contains(3));
        assert!(!range.contains(10));

        let uri =
            IdUriV2::parse("id://node.example/objects/abc/bytes/4-9?via=broker:a&via=pkarr:b#sec1")
                .unwrap();
        assert!(uri.has_byte_range());
        assert!(uri.has_fragment());
        assert_eq!(uri.query_value("via"), Some("broker:a"));
        assert_eq!(uri.query_value("missing"), None);
        assert_eq!(uri.via_hints(), vec!["broker:a", "pkarr:b"]);

        assert_eq!(IdUriV2Error::InvalidScheme.code(), "invalid_scheme");
        assert_eq!(
            IdUriV2Error::CapabilityInUri("cap".to_owned()).code(),
            "capability_in_uri"
        );
        assert_eq!(
            IdUriV2Error::NoncanonicalByteRange("05-9".to_owned()).code(),
            "noncanonical_byte_range"
        );
    }
}
