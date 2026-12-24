//! The `http.request` (v2) request contract (#21545).
//!
//! `http.fetch` (#1062) is a GET with no headers and no body: the
//! URL is the whole request. `http.request` is its successor for
//! programs that talk to real APIs. It adds an explicit method, a
//! short list of request headers a program may set, a bounded body,
//! and the response headers a client needs (`ETag`, `Retry-After`,
//! `Link`, rate limits).
//!
//! This module is the pure half: what a request may say, checked
//! before any connection is made, and which response headers a
//! program may see. It keeps `http.fetch`'s network rules as they
//! are. The URL passes [`validate_http_fetch_url`], the host must be
//! on the operator allowlist by [`http_fetch_entry_admits`], and the
//! executor re-checks every redirect hop the same way.
//!
//! # Secrets stay on the host
//!
//! A program can never set `Authorization`, `Cookie`, or any other
//! credential header. An operator binds a credential to an
//! allowlist entry with a [`HostHeaderBinding`], naming a header and
//! a secret by name. The executor resolves the secret on the host
//! and adds the header only to requests whose URL the binding's
//! entry admits. It works this out again for every redirect hop, so
//! a credential never follows a redirect to another host. The value
//! never enters the program's memory, its arguments, or the journal.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::http_fetch_url::{
    http_fetch_entry_admits, validate_http_fetch_entry, validate_http_fetch_url,
};
use crate::world_caps::{CapError, MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES};

/// The capability name.
pub const HTTP_REQUEST_CAP: &str = "http.request";

/// The most request headers a program may set on one request.
pub const MAX_HTTP_REQUEST_HEADERS: usize = 16;

/// The longest request header value a program may set, in bytes.
pub const MAX_HTTP_REQUEST_HEADER_VALUE_BYTES: usize = 1024;

/// The largest request body, in bytes: half the request args cap
/// ([`MAX_ARGS_BYTES`]), so a body never crowds out the URL and
/// headers in one `wants` entry. A larger body needs a blob
/// reference, a later slice.
pub const MAX_HTTP_REQUEST_BODY_BYTES: usize = MAX_ARGS_BYTES / 2;

/// The largest response body a program is shown, in bytes. It
/// matches `http.fetch`'s cap until the executor can stream.
pub const MAX_HTTP_REQUEST_RESPONSE_BYTES: usize = MAX_HTTP_FETCH_RESPONSE_BYTES;

/// The most response headers a program is shown, subject also to the complete
/// serialized event budget enforced by [`http_request_result_value`].
pub const MAX_HTTP_RESPONSE_HEADERS: usize = 32;

/// The longest response header value a program is shown, in bytes.
/// A longer value is dropped, not cut, so a program never reads a
/// truncated `Link` or `ETag` as if it were whole.
pub const MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES: usize = 2048;

/// The most credential bindings an operator may configure.
pub const MAX_HOST_HEADER_BINDINGS: usize = 64;

/// The longest secret name a binding may use, in bytes.
pub const MAX_SECRET_NAME_BYTES: usize = 64;

/// The request headers a program may set. Every other header is
/// refused, so a new header is opened by adding it here, not by
/// closing one somewhere else.
pub const SAFE_REQUEST_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "cache-control",
    "content-language",
    "content-type",
    "idempotency-key",
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-unmodified-since",
    "prefer",
];

/// The response headers a program may see. `Set-Cookie` and every
/// other header the host does not name here are dropped.
pub const SAFE_RESPONSE_HEADERS: &[&str] = &[
    "age",
    "cache-control",
    "content-language",
    "content-length",
    "content-type",
    "date",
    "etag",
    "expires",
    "last-modified",
    "link",
    "location",
    "ratelimit",
    "ratelimit-limit",
    "ratelimit-policy",
    "ratelimit-remaining",
    "ratelimit-reset",
    "retry-after",
    "vary",
    "x-ratelimit-limit",
    "x-ratelimit-remaining",
    "x-ratelimit-reset",
];

/// Headers a binding may never set. They describe the connection or
/// the message, which the client works out itself. A credential in
/// one of them would be wrong or would leak.
const UNBINDABLE_HEADERS: &[&str] = &[
    "connection",
    "content-length",
    "expect",
    "host",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// An HTTP method a program may use.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    /// Read a resource. Takes no body.
    #[default]
    Get,
    /// Create a resource or run an action.
    Post,
    /// Replace a resource.
    Put,
    /// Change part of a resource.
    Patch,
    /// Remove a resource.
    Delete,
}

impl HttpMethod {
    /// The method's wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }

    /// Whether a request with this method may carry a body.
    #[must_use]
    pub const fn allows_body(self) -> bool {
        !matches!(self, Self::Get)
    }

    /// Whether repeating the request has the same effect as sending
    /// it once (RFC 9110 §9.2.2). An executor may retry these after a
    /// connection fails; it never retries the others on its own.
    #[must_use]
    pub const fn idempotent(self) -> bool {
        !matches!(self, Self::Post | Self::Patch)
    }

    /// Parse a method name, case-insensitively.
    ///
    /// # Errors
    ///
    /// `method_not_allowed` for any other method.
    pub fn parse(name: &str) -> Result<Self, CapError> {
        match name.to_ascii_uppercase().as_str() {
            "GET" => Ok(Self::Get),
            "POST" => Ok(Self::Post),
            "PUT" => Ok(Self::Put),
            "PATCH" => Ok(Self::Patch),
            "DELETE" => Ok(Self::Delete),
            _ => Err(CapError::bad_args_with("method_not_allowed")),
        }
    }
}

/// The arguments a program sends with an `http.request`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HttpRequestArgs {
    /// The URL to request.
    pub url: String,
    /// The method, `GET` when left out. Any case is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Request headers, by name. Only [`SAFE_REQUEST_HEADERS`] pass.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// A UTF-8 request body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// A request that passed every check, ready for the executor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    /// The URL, as the program gave it.
    pub url: String,
    /// The URL's normalized host, for the allowlist check.
    pub host: String,
    /// The method.
    pub method: HttpMethod,
    /// Request headers, with lowercase names, in name order.
    pub headers: Vec<(String, String)>,
    /// The request body; empty when the request has none.
    pub body: Vec<u8>,
}

/// Check `http.request` arguments and return the request they
/// describe. This runs before the allowlist check and before any
/// connection.
///
/// # Errors
///
/// A bad-args [`CapError`] whose reason names the rule broken:
/// `malformed_args`, `malformed_url`, `method_not_allowed`,
/// `too_many_headers`, `duplicate_header`, `header_not_allowed`,
/// `header_value_invalid`, `body_not_allowed`, or `body_too_large`.
pub fn validate_http_request(args: &serde_json::Value) -> Result<HttpRequest, CapError> {
    let args: HttpRequestArgs = serde_json::from_value(args.clone())
        .map_err(|_error| CapError::bad_args_with("malformed_args"))?;
    let host = validate_http_fetch_url(&args.url)
        .map_err(|_error| CapError::bad_args_with("malformed_url"))?;
    let method = match args.method.as_deref() {
        Some(name) => HttpMethod::parse(name)?,
        None => HttpMethod::Get,
    };
    let headers = validate_request_headers(&args.headers)?;
    let body = args.body.map(String::into_bytes).unwrap_or_default();
    if !body.is_empty() && !method.allows_body() {
        return Err(CapError::bad_args_with("body_not_allowed"));
    }
    if body.len() > MAX_HTTP_REQUEST_BODY_BYTES {
        return Err(CapError::bad_args_with("body_too_large"));
    }
    Ok(HttpRequest {
        url: args.url,
        host,
        method,
        headers,
        body,
    })
}

/// Check the headers a program set and return them with lowercase
/// names, in name order.
fn validate_request_headers(
    headers: &BTreeMap<String, String>,
) -> Result<Vec<(String, String)>, CapError> {
    if headers.len() > MAX_HTTP_REQUEST_HEADERS {
        return Err(CapError::bad_args_with("too_many_headers"));
    }
    let mut checked = BTreeMap::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        if !SAFE_REQUEST_HEADERS.contains(&name.as_str()) {
            return Err(CapError::bad_args_with("header_not_allowed"));
        }
        if value.len() > MAX_HTTP_REQUEST_HEADER_VALUE_BYTES || !header_value_is_valid(value) {
            return Err(CapError::bad_args_with("header_value_invalid"));
        }
        // Two spellings of one name (`Accept` and `accept`) would
        // send the header twice; refuse rather than pick one.
        if checked.insert(name, value.clone()).is_some() {
            return Err(CapError::bad_args_with("duplicate_header"));
        }
    }
    Ok(checked.into_iter().collect())
}

/// Whether a header value is safe to send: visible ASCII, spaces
/// and tabs, with no leading or trailing whitespace. A CR or LF
/// would split the header, and other control bytes have no place in
/// one.
fn header_value_is_valid(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte == b'\t' || (b' '..=b'~').contains(&byte))
        && value.trim() == value
}

/// Whether `name` is an RFC 9110 field-name token.
fn header_name_is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

/// An operator's binding of a host secret to a request header
/// (#21545). Requests to URLs that `entry` admits get `header`, set
/// to the secret named `secret`. A program can never read the value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostHeaderBinding {
    /// The allowlist entry the binding applies to: a host with an
    /// optional `:port`, matched exactly as the allowlist matches.
    pub entry: String,
    /// The header to set, such as `authorization` or `x-api-key`.
    pub header: String,
    /// The name of the host secret holding the header's value.
    pub secret: String,
}

/// Check an operator's bindings and return them with canonical
/// entries and lowercase header names.
///
/// # Errors
///
/// Names the rule a binding breaks: a bad entry, a header that is
/// not a token or describes the connection, a header a program may
/// set itself, a bad secret name, two bindings setting one header
/// on one entry, or more than [`MAX_HOST_HEADER_BINDINGS`] bindings.
pub fn validate_host_header_bindings(
    bindings: &[HostHeaderBinding],
) -> anyhow::Result<Vec<HostHeaderBinding>> {
    anyhow::ensure!(
        bindings.len() <= MAX_HOST_HEADER_BINDINGS,
        "at most {MAX_HOST_HEADER_BINDINGS} http.request header bindings may be configured"
    );
    let mut seen = std::collections::BTreeSet::new();
    let mut checked = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let entry = validate_http_fetch_entry(&binding.entry)?;
        let header = binding.header.to_ascii_lowercase();
        anyhow::ensure!(
            header_name_is_token(&header),
            "http.request binding header {:?} is not a header name",
            binding.header
        );
        anyhow::ensure!(
            !UNBINDABLE_HEADERS.contains(&header.as_str()),
            "http.request binding may not set the {header} header"
        );
        // A header the program may also set would let the program's
        // value and the secret collide; secrets get their own names.
        anyhow::ensure!(
            !SAFE_REQUEST_HEADERS.contains(&header.as_str()),
            "http.request binding may not set {header}, which programs set themselves"
        );
        anyhow::ensure!(
            !binding.secret.is_empty()
                && binding.secret.len() <= MAX_SECRET_NAME_BYTES
                // Secret names become file names in the host-only store;
                // reject the two path components that could escape its root.
                && binding.secret != "."
                && binding.secret != ".."
                && binding.secret.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
                }),
            "http.request binding secret name must be 1 to {MAX_SECRET_NAME_BYTES} bytes of a-z, 0-9, '.', '_' or '-', and may not be '.' or '..'"
        );
        anyhow::ensure!(
            seen.insert((entry.clone(), header.clone())),
            "http.request bindings set {header} on {entry} twice"
        );
        checked.push(HostHeaderBinding {
            entry,
            header,
            secret: binding.secret.clone(),
        });
    }
    Ok(checked)
}

/// The bindings that apply to a request to `url`, in configured order.
///
/// The executor calls this for the first request and again
/// for every redirect hop, so a credential is only ever sent to a
/// URL its own entry admits.
#[must_use]
pub fn bindings_for<'a>(
    bindings: &'a [HostHeaderBinding],
    url: &str,
) -> Vec<&'a HostHeaderBinding> {
    bindings
        .iter()
        .filter(|binding| http_fetch_entry_admits(&binding.entry, url))
        .collect()
}

/// Build an HTTP response that fits the complete serialized result event.
///
/// The request ID must have passed `parse_wants`; response headers must first
/// pass [`filter_response_headers`]. The event
/// budget charges the actual base64 body, final URL, request ID, JSON escaping
/// and envelope. When headers do not fit, whole headers are dropped from the
/// end of lexicographic name order until the result fits; values are never
/// truncated. Body and per-header limits remain enforced by the executor and
/// filter respectively. A bounded HTTP body and URL fit even without headers.
///
/// # Errors
///
/// `response_too_large` if even the headerless result cannot fit.
#[must_use = "the response must be delivered to the program"]
pub fn http_request_result_value(
    request_id: &str,
    url: &str,
    status: u16,
    headers: BTreeMap<String, String>,
    body_base64: &str,
    body_bytes: usize,
) -> Result<serde_json::Value, CapError> {
    use crate::world_caps::{MAX_EVENT_BYTES, result_event};

    // Derive framing from the delivery serializer rather than duplicating its
    // schema. Replacing the four-byte `null` with the value gives the exact
    // event size, including escaping of the real request ID.
    let envelope_bytes = result_event(request_id, Ok(serde_json::Value::Null)).len() - 4;
    let mut value = serde_json::json!({
        "url": url,
        "status": status,
        "headers": headers,
        "body": body_base64,
        "body_bytes": body_bytes,
    });
    while envelope_bytes + value.to_string().len() > MAX_EVENT_BYTES {
        let headers = value["headers"]
            .as_object_mut()
            .ok_or_else(|| CapError::failed_with("response_too_large"))?;
        let name = headers
            .keys()
            .max()
            .cloned()
            .ok_or_else(|| CapError::failed_with("response_too_large"))?;
        headers.remove(&name);
    }
    Ok(value)
}

/// Pick out the response headers a program may see.
///
/// Names are lowercased. A header outside [`SAFE_RESPONSE_HEADERS`], a value
/// that is not visible ASCII, or a value longer than
/// [`MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES`] is dropped. Repeated
/// headers are joined with `", "` as RFC 9110 §5.3 allows, and a
/// joined value that grows too long is dropped too. At most
/// [`MAX_HTTP_RESPONSE_HEADERS`] names are kept, first come first
/// kept.
#[must_use]
pub fn filter_response_headers<'a, I>(headers: I) -> BTreeMap<String, String>
where
    I: IntoIterator<Item = (&'a str, &'a [u8])>,
{
    let mut kept: BTreeMap<String, String> = BTreeMap::new();
    let mut too_long = std::collections::BTreeSet::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        if !SAFE_RESPONSE_HEADERS.contains(&name.as_str()) || too_long.contains(&name) {
            continue;
        }
        let Ok(value) = std::str::from_utf8(value) else {
            continue;
        };
        let value = value.trim();
        if !header_value_is_valid(value) {
            continue;
        }
        let joined = match kept.get(&name) {
            Some(earlier) => format!("{earlier}, {value}"),
            None if kept.len() >= MAX_HTTP_RESPONSE_HEADERS => continue,
            None => value.to_owned(),
        };
        if joined.len() > MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES {
            kept.remove(&name);
            too_long.insert(name);
            continue;
        }
        kept.insert(name, joined);
    }
    kept
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn refusal(args: &serde_json::Value) -> CapError {
        validate_http_request(args).expect_err("request must be refused")
    }

    #[test]
    fn a_bare_url_is_a_get_with_no_body() {
        let request = validate_http_request(&json!({"url": "https://Api.Example.com/v1"}))
            .expect("valid request");
        assert_eq!(request.method, HttpMethod::Get);
        assert_eq!(request.host, "api.example.com");
        assert_eq!(request.headers, Vec::new());
        assert_eq!(request.body, Vec::<u8>::new());
    }

    #[test]
    fn a_post_carries_safe_headers_and_a_body() {
        let request = validate_http_request(&json!({
            "url": "https://api.example.com/items",
            "method": "post",
            "headers": {"Content-Type": "application/json", "Idempotency-Key": "abc-123"},
            "body": "{\"name\":\"x\"}",
        }))
        .expect("valid request");
        assert_eq!(request.method, HttpMethod::Post);
        assert_eq!(
            request.headers,
            vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), "abc-123".to_owned()),
            ]
        );
        assert_eq!(request.body, b"{\"name\":\"x\"}".to_vec());
    }

    #[test]
    fn methods_outside_the_list_are_refused() {
        for method in ["HEAD", "OPTIONS", "CONNECT", "TRACE", "get "] {
            assert_eq!(
                refusal(&json!({"url": "https://example.com/", "method": method})),
                CapError::bad_args_with("method_not_allowed"),
                "{method}"
            );
        }
        assert!(HttpMethod::Delete.idempotent());
        assert!(!HttpMethod::Post.idempotent());
        assert_eq!(HttpMethod::Patch.as_str(), "PATCH");
    }

    #[test]
    fn credential_and_connection_headers_are_refused() {
        for name in [
            "Authorization",
            "Cookie",
            "Host",
            "Transfer-Encoding",
            "X-Api-Key",
        ] {
            assert_eq!(
                refusal(&json!({"url": "https://example.com/", "headers": {name: "v"}})),
                CapError::bad_args_with("header_not_allowed"),
                "{name}"
            );
        }
    }

    #[test]
    fn header_values_cannot_split_or_overflow() {
        for value in ["a\r\nX-Evil: 1", "a\nb", " padded", "\u{e9}t\u{e9}"] {
            assert_eq!(
                refusal(&json!({"url": "https://example.com/", "headers": {"accept": value}})),
                CapError::bad_args_with("header_value_invalid"),
                "{value:?}"
            );
        }
        let long = "a".repeat(MAX_HTTP_REQUEST_HEADER_VALUE_BYTES + 1);
        assert_eq!(
            refusal(&json!({"url": "https://example.com/", "headers": {"accept": long}})),
            CapError::bad_args_with("header_value_invalid")
        );
    }

    #[test]
    fn two_spellings_of_one_header_are_refused() {
        assert_eq!(
            refusal(&json!({
                "url": "https://example.com/",
                "headers": {"Accept": "a", "accept": "b"},
            })),
            CapError::bad_args_with("duplicate_header")
        );
    }

    #[test]
    fn bodies_are_bounded_and_never_on_a_get() {
        assert_eq!(
            refusal(&json!({"url": "https://example.com/", "body": "x"})),
            CapError::bad_args_with("body_not_allowed")
        );
        let big = "x".repeat(MAX_HTTP_REQUEST_BODY_BYTES + 1);
        assert_eq!(
            refusal(&json!({"url": "https://example.com/", "method": "PUT", "body": big})),
            CapError::bad_args_with("body_too_large")
        );
    }

    #[test]
    fn bad_urls_and_unknown_fields_are_refused() {
        assert_eq!(
            refusal(&json!({"url": "ftp://example.com/"})),
            CapError::bad_args_with("malformed_url")
        );
        assert_eq!(
            refusal(&json!({"url": "https://user:pw@example.com/"})),
            CapError::bad_args_with("malformed_url")
        );
        assert_eq!(
            refusal(&json!({"url": "https://example.com/", "proxy": "x"})),
            CapError::bad_args_with("malformed_args")
        );
    }

    fn binding(entry: &str, header: &str, secret: &str) -> HostHeaderBinding {
        HostHeaderBinding {
            entry: entry.to_owned(),
            header: header.to_owned(),
            secret: secret.to_owned(),
        }
    }

    #[test]
    fn bindings_apply_only_to_their_own_entry() {
        let bindings = validate_host_header_bindings(&[
            binding("API.example.com", "Authorization", "example.token"),
            binding("other.example:8443", "x-api-key", "other-key"),
        ])
        .expect("valid bindings");
        assert_eq!(bindings[0].entry, "api.example.com");
        assert_eq!(bindings[0].header, "authorization");
        let first = bindings_for(&bindings, "https://api.example.com/v1");
        assert_eq!(first, vec![&bindings[0]]);
        // A redirect to another host, or another port, loses the
        // credential: each hop is matched again.
        assert_eq!(bindings_for(&bindings, "https://evil.example/").len(), 0);
        assert_eq!(
            bindings_for(&bindings, "https://api.example.com:8443/").len(),
            0
        );
        assert_eq!(
            bindings_for(&bindings, "https://other.example:8443/x"),
            vec![&bindings[1]]
        );
    }

    #[test]
    fn bad_bindings_are_refused() {
        for bad in [
            binding("https://example.com", "authorization", "s"),
            binding("example.com", "host", "s"),
            binding("example.com", "content-length", "s"),
            binding("example.com", "accept", "s"),
            binding("example.com", "bad header", "s"),
            binding("example.com", "authorization", "Upper"),
            binding("example.com", "authorization", ""),
            binding("example.com", "authorization", "."),
            binding("example.com", "authorization", ".."),
            binding("example.com", "authorization", "../token"),
        ] {
            assert!(
                validate_host_header_bindings(std::slice::from_ref(&bad)).is_err(),
                "{bad:?}"
            );
        }
        assert!(
            validate_host_header_bindings(&[
                binding("example.com", "authorization", "a"),
                binding("EXAMPLE.com", "Authorization", "b"),
            ])
            .is_err()
        );
        let too_many: Vec<_> = (0..=MAX_HOST_HEADER_BINDINGS)
            .map(|n| binding(&format!("h{n}.example"), "authorization", "s"))
            .collect();
        assert!(validate_host_header_bindings(&too_many).is_err());
    }

    // Oracle: the complete production result_event must preserve success and
    // every retained value, not replace the HTTP result with result_too_large.
    fn assert_deliverable(
        headers: BTreeMap<String, String>,
        id: &str,
        url: &str,
        body_bytes: usize,
    ) {
        use crate::world_caps::{MAX_EVENT_BYTES, result_event};

        // Zero bytes encode to A's, with standard base64 padding.
        let mut body = "A".repeat(body_bytes.div_ceil(3) * 4);
        let padding = (3 - body_bytes % 3) % 3;
        body.truncate(body.len() - padding);
        body.push_str(&"=".repeat(padding));
        let value = http_request_result_value(id, url, 200, headers.clone(), &body, body_bytes)
            .expect("bounded HTTP response");
        let event = result_event(id, Ok(value.clone()));
        assert!(event.len() <= MAX_EVENT_BYTES);
        let event: serde_json::Value = serde_json::from_str(&event).expect("result JSON");
        assert_eq!(event["ok"], true);
        assert_eq!(event["value"], value);
        assert_eq!(value["body"], body);
        assert_eq!(value["body_bytes"], body_bytes);
        assert_eq!(value["url"], url);
        for (name, retained) in value["headers"].as_object().expect("headers") {
            assert_eq!(retained.as_str(), headers.get(name).map(String::as_str));
        }
    }

    #[test]
    fn result_budget_keeps_a_name_ordered_prefix_of_whole_headers() {
        use crate::world_caps::{MAX_EVENT_BYTES, result_event};

        let headers: BTreeMap<_, _> = SAFE_RESPONSE_HEADERS
            .iter()
            .map(|name| {
                (
                    name.to_string(),
                    "\\\"".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES / 2),
                )
            })
            .collect();
        let body = "A".repeat(MAX_HTTP_REQUEST_RESPONSE_BYTES.div_ceil(3) * 4);
        let value = http_request_result_value(
            "id",
            "https://example.com/",
            200,
            headers.clone(),
            &body,
            MAX_HTTP_REQUEST_RESPONSE_BYTES,
        )
        .expect("bounded response");
        let retained = value["headers"].as_object().expect("headers");
        assert!(!retained.is_empty());
        assert!(retained.len() < headers.len());
        assert_eq!(
            retained.keys().collect::<Vec<_>>(),
            headers.keys().take(retained.len()).collect::<Vec<_>>()
        );
        // The first discarded whole header would cross the complete-event
        // boundary: the policy does not discard headers unnecessarily.
        let (name, header) = headers
            .iter()
            .nth(retained.len())
            .expect("discarded header");
        let mut larger = value.clone();
        larger["headers"][name] = json!(header);
        assert!(
            serde_json::json!({"cap":"result","id":"id","ok":true,"value":larger})
                .to_string()
                .len()
                > MAX_EVENT_BYTES
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&result_event("id", Ok(value)))
                .expect("event")["ok"],
            true
        );

        let small = BTreeMap::from([("etag".to_owned(), "\\\"v1\\\"".to_owned())]);
        let value =
            http_request_result_value("id", "https://example.com/", 200, small.clone(), "", 0)
                .expect("small response");
        assert_eq!(value["headers"], json!(small));
        assert_eq!(
            http_request_result_value(
                "id",
                "https://example.com/",
                200,
                BTreeMap::new(),
                &"A".repeat(MAX_EVENT_BYTES),
                MAX_EVENT_BYTES
            ),
            Err(CapError::failed_with("response_too_large"))
        );
    }

    #[test]
    fn maximum_body_and_headers_remain_deliverable() {
        use crate::world_caps::{MAX_HTTP_FETCH_URL_BYTES, MAX_NAME_BYTES};

        for character in ['x', '"', '\\', '\t'] {
            let header = format!(
                "x{}x",
                character
                    .to_string()
                    .repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES - 2)
            );
            let headers = filter_response_headers(
                SAFE_RESPONSE_HEADERS
                    .iter()
                    .map(|name| (*name, header.as_bytes())),
            );
            // Keep tabs internal so filtering exercises their JSON escaping.
            let id = "\"".repeat(MAX_NAME_BYTES);
            let url = format!(
                "https://example.com/{}",
                "x".repeat(MAX_HTTP_FETCH_URL_BYTES - 20)
            );
            assert_deliverable(headers, &id, &url, MAX_HTTP_REQUEST_RESPONSE_BYTES);
        }
    }

    proptest::proptest! {
        #[test]
        fn admitted_http_results_fit_the_complete_event(
            values in proptest::collection::vec("[ -~]{0,2048}", 0..=SAFE_RESPONSE_HEADERS.len()),
            body_bytes in 0..=MAX_HTTP_REQUEST_RESPONSE_BYTES,
            id in proptest::prop_oneof![
                proptest::strategy::Just("\"".repeat(64)),
                proptest::strategy::Just("\\".repeat(64)),
                "[ -~]{64}",
            ],
            path in "[ -~]{2028}",
        ) {
            let headers = filter_response_headers(values.iter().enumerate().map(|(index, value)| {
                (SAFE_RESPONSE_HEADERS[index], value.as_bytes())
            }));
            let url = format!("https://example.com/{path}");
            validate_http_fetch_url(&url).expect("admitted maximum-length URL");
            let final_url = url::Url::parse(&url).expect("normalized URL").to_string();
            assert_deliverable(headers, &id, &final_url, body_bytes);
        }
    }

    #[test]
    fn response_headers_are_filtered_and_joined() {
        let long = "x".repeat(MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES + 1);
        let raw: Vec<(&str, &[u8])> = vec![
            ("Content-Type", b"application/json"),
            ("Set-Cookie", b"session=secret"),
            ("ETag", b"\"v1\""),
            ("Link", b"<https://example.com/?page=2>; rel=\"next\""),
            ("Link", b"<https://example.com/?page=9>; rel=\"last\""),
            ("Retry-After", b"\x00bad"),
            ("Vary", long.as_bytes()),
            ("Vary", b"accept"),
        ];
        let kept = filter_response_headers(raw);
        assert_eq!(
            kept.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(kept.get("etag").map(String::as_str), Some("\"v1\""));
        assert_eq!(
            kept.get("link").map(String::as_str),
            Some(
                "<https://example.com/?page=2>; rel=\"next\", <https://example.com/?page=9>; rel=\"last\""
            )
        );
        assert!(!kept.contains_key("set-cookie"));
        assert!(!kept.contains_key("retry-after"));
        // A value too long to show is dropped, and a later value for
        // the same name does not bring it back half-written.
        assert!(!kept.contains_key("vary"));
    }
}
