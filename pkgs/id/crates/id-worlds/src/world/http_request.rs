//! Async network executor for the `http.request` capability (#21545).
//!
//! Unlike `http.fetch`, this client runs on the actor's Tokio runtime.
//! Redirects are followed here rather than by reqwest so every hop is
//! revalidated against the operator's exact host and port allowlist.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use id_caps::http_fetch_url::{
    http_fetch_entry_admits, validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, HttpRequest, MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
    MAX_HTTP_REQUEST_RESPONSE_BYTES, bindings_for, filter_response_headers,
    validate_host_header_bindings, validate_http_request,
};
use reqwest::header::{HeaderName, HeaderValue, LOCATION};
use zeroize::Zeroizing;

use crate::world_caps::{CapError, MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_TIMEOUT_MS};

/// One completed request, safe to return to the program.
#[derive(Debug)]
pub(crate) struct HttpRequestOutcome {
    /// Final URL after validated redirects.
    pub(crate) url: String,
    /// Final HTTP status.
    pub(crate) status: u16,
    /// Filtered response headers.
    pub(crate) headers: BTreeMap<String, String>,
    /// Bounded response body.
    pub(crate) body: Vec<u8>,
}

fn client() -> Result<&'static reqwest::Client, CapError> {
    static CLIENT: OnceLock<Result<reqwest::Client, ()>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()
                .map_err(|error| {
                    tracing::error!("http.request client build failed: {error:#}");
                    ()
                })
        })
        .as_ref()
        .map_err(|()| CapError::failed_with("fetch_failed"))
}

/// Validate and perform a request using only the supplied host allowlist.
///
/// # Errors
///
/// Returns a stable capability error for malformed requests, denied hosts,
/// timeouts, transport failures, oversized bodies, and unsafe redirects.
pub(crate) async fn request(
    args: &serde_json::Value,
    allowed_hosts: &BTreeSet<String>,
) -> Result<HttpRequestOutcome, CapError> {
    request_with_host_config(args, allowed_hosts, &[], None).await
}

/// Validate and perform a request with operator-owned host credential bindings.
/// Bindings are re-matched against each URL before a secret is resolved.
pub(crate) async fn request_with_host_config(
    args: &serde_json::Value,
    allowed_hosts: &BTreeSet<String>,
    bindings: &[HostHeaderBinding],
    secret_dir: Option<&Path>,
) -> Result<HttpRequestOutcome, CapError> {
    let request = validate_http_request(args)?;
    if !is_allowed(allowed_hosts, &request.url) {
        return Err(CapError::bad_args_with("host_not_allowed"));
    }
    let bindings = validate_host_header_bindings(bindings)
        .map_err(|_| CapError::failed_with("secret_unavailable"))?;
    if !bindings.is_empty() && secret_dir.is_none() {
        return Err(CapError::failed_with("secret_unavailable"));
    }
    if bindings.iter().any(|binding| {
        !allowed_hosts
            .iter()
            .any(|entry| validate_http_fetch_entry(entry).is_ok_and(|entry| entry == binding.entry))
    }) {
        return Err(CapError::failed_with("secret_unavailable"));
    }
    perform(request, allowed_hosts, &bindings, secret_dir).await
}

fn is_allowed(allowed_hosts: &BTreeSet<String>, url: &str) -> bool {
    validate_http_fetch_url(url).is_ok()
        && allowed_hosts
            .iter()
            .any(|entry| http_fetch_entry_admits(entry, url))
}

/// The URL a redirect leads to, admitted like a new request: on the
/// allowlist, and never down from https to http. A bare allowlist entry
/// admits both schemes, so a downgrade would resend the request, and any
/// host credential binding re-matched for the new URL, in plaintext
/// (IDEA-0619).
fn next_hop(
    current: &reqwest::Url,
    location: &str,
    allowed_hosts: &BTreeSet<String>,
) -> Result<reqwest::Url, CapError> {
    let next = current
        .join(location)
        .map_err(|_| CapError::bad_args_with("host_not_allowed"))?;
    if current.scheme() == "https" && next.scheme() == "http" {
        return Err(CapError::bad_args_with("redirect_downgrade"));
    }
    if !is_allowed(allowed_hosts, next.as_str()) {
        return Err(CapError::bad_args_with("host_not_allowed"));
    }
    Ok(next)
}

async fn perform(
    request: HttpRequest,
    allowed_hosts: &BTreeSet<String>,
    bindings: &[HostHeaderBinding],
    secret_dir: Option<&Path>,
) -> Result<HttpRequestOutcome, CapError> {
    let client = client()?;
    let mut current =
        reqwest::Url::parse(&request.url).map_err(|_| CapError::bad_args_with("malformed_url"))?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(MAX_HTTP_FETCH_TIMEOUT_MS);
    let mut method = request.method;
    let mut body = request.body;
    let mut hops = 0usize;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(CapError::failed_with("fetch_timeout"));
        }
        let mut builder = client
            .request(
                reqwest::Method::from_bytes(method.as_str().as_bytes())
                    .map_err(|_| CapError::failed_with("fetch_failed"))?,
                current.clone(),
            )
            .timeout(remaining);
        for (name, value) in &request.headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| CapError::bad_args_with("header_value_invalid"))?;
            let value = HeaderValue::from_str(value)
                .map_err(|_| CapError::bad_args_with("header_value_invalid"))?;
            builder = builder.header(name, value);
        }
        for binding in bindings_for(bindings, current.as_str()) {
            let secret_dir =
                secret_dir.ok_or_else(|| CapError::failed_with("secret_unavailable"))?;
            let secret = read_host_secret(secret_dir, &binding.secret).await?;
            let name = HeaderName::from_bytes(binding.header.as_bytes())
                .map_err(|_| CapError::failed_with("secret_unavailable"))?;
            let value = HeaderValue::from_bytes(secret.as_slice())
                .map_err(|_| CapError::failed_with("secret_unavailable"))?;
            builder = builder.header(name, value);
        }
        if !body.is_empty() {
            builder = builder.body(body.clone());
        }
        let mut response = builder.send().await.map_err(|error| {
            if error.is_timeout() {
                CapError::failed_with("fetch_timeout")
            } else {
                CapError::failed_with("fetch_failed")
            }
        })?;
        let status = response.status();
        if status.is_redirection() {
            if let Some(location) = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
            {
                hops = hops.saturating_add(1);
                if hops > MAX_HTTP_FETCH_REDIRECTS {
                    return Err(CapError::failed_with("too_many_redirects"));
                }
                let next = next_hop(&current, location, allowed_hosts)?;
                if status == reqwest::StatusCode::SEE_OTHER
                    || (matches!(
                        status,
                        reqwest::StatusCode::MOVED_PERMANENTLY | reqwest::StatusCode::FOUND
                    ) && method == HttpMethod::Post)
                {
                    method = HttpMethod::Get;
                    body.clear();
                }
                current = next;
                continue;
            }
        }

        let headers = filter_response_headers(
            response
                .headers()
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_bytes())),
        );
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| CapError::failed_with("fetch_failed"))?
        {
            if body.len().saturating_add(chunk.len()) > MAX_HTTP_REQUEST_RESPONSE_BYTES {
                return Err(CapError::failed_with("response_too_large"));
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(HttpRequestOutcome {
            url: current.to_string(),
            status: status.as_u16(),
            headers,
            body,
        });
    }
}

/// Read one host-only secret from a private directory. Secret names have
/// already passed `validate_host_header_bindings`; the file itself must be a
/// regular, private file and contain a valid single-line header value.
#[cfg(unix)]
async fn read_host_secret(secret_dir: &Path, name: &str) -> Result<Zeroizing<Vec<u8>>, CapError> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::AsyncReadExt;

    let unavailable = || CapError::failed_with("secret_unavailable");
    let directory = tokio::fs::symlink_metadata(secret_dir)
        .await
        .map_err(|_| unavailable())?;
    if !directory.file_type().is_dir() || directory.permissions().mode() & 0o077 != 0 {
        return Err(unavailable());
    }

    let mut options = tokio::fs::OpenOptions::new();
    options.read(true).custom_flags(libc::O_NOFOLLOW);
    let file = options
        .open(secret_dir.join(name))
        .await
        .map_err(|_| unavailable())?;
    let metadata = file.metadata().await.map_err(|_| unavailable())?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(unavailable());
    }

    let cap_bytes = MAX_HTTP_REQUEST_HEADER_VALUE_BYTES.saturating_add(1);
    let max_bytes = u64::try_from(cap_bytes).unwrap_or(u64::MAX);
    let mut secret = Zeroizing::new(Vec::with_capacity(cap_bytes));
    file.take(max_bytes)
        .read_to_end(&mut secret)
        .await
        .map_err(|_| unavailable())?;
    if !valid_secret_header_value(&secret) {
        return Err(unavailable());
    }
    Ok(secret)
}

/// Non-Unix hosts cannot prove the private-file permission contract yet.
#[cfg(not(unix))]
async fn read_host_secret(_secret_dir: &Path, _name: &str) -> Result<Zeroizing<Vec<u8>>, CapError> {
    Err(CapError::failed_with("secret_unavailable"))
}

fn valid_secret_header_value(value: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= MAX_HTTP_REQUEST_HEADER_VALUE_BYTES
        && value
            .iter()
            .all(|byte| *byte == b'\t' || (b' '..=b'~').contains(byte))
        && !value
            .first()
            .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
        && !value
            .last()
            .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    #[tokio::test]
    async fn sends_the_validated_request_and_filters_response_headers() {
        // Oracle: the local HTTP server is the wire reference. It captures the
        // emitted method, safe headers, and body; the result must preserve its
        // status/body and expose only the contract's response-header allowlist.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut received = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = stream.read(&mut chunk).await.unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                received.extend_from_slice(&chunk[..count]);
                let Some(header_end) = received.windows(4).position(|part| part == b"\r\n\r\n")
                else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&received[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|value| value.parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if received.len() >= header_end + 4 + content_length {
                    break;
                }
            }
            stream
                .write_all(
                    b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nETag: \"v1\"\r\nSet-Cookie: session=secret\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                )
                .await
                .unwrap();
            received
        });
        let allowed_hosts = BTreeSet::from([format!("127.0.0.1:{}", address.port())]);
        let outcome = request(
            &serde_json::json!({
                "url": format!("http://{address}/items"),
                "method": "POST",
                "headers": {"content-type": "application/json", "accept": "application/json"},
                "body": "{\"name\":\"hello\"}"
            }),
            &allowed_hosts,
        )
        .await
        .unwrap();
        let received = String::from_utf8(server.await.unwrap()).unwrap();
        assert!(received.starts_with("POST /items HTTP/1.1\r\n"));
        assert!(
            received
                .to_ascii_lowercase()
                .contains("content-type: application/json\r\n")
        );
        assert!(received.ends_with("{\"name\":\"hello\"}"));
        assert_eq!(outcome.status, 201);
        assert_eq!(
            outcome.headers.get("content-type").map(String::as_str),
            Some("application/json")
        );
        assert_eq!(
            outcome.headers.get("etag").map(String::as_str),
            Some("\"v1\"")
        );
        assert!(!outcome.headers.contains_key("set-cookie"));
        assert_eq!(outcome.body, b"{}");
    }

    #[test]
    fn a_redirect_never_downgrades_from_https_to_http() {
        let allowed = BTreeSet::from(["example.com".to_owned()]);
        let secure = reqwest::Url::parse("https://example.com/start").unwrap();
        assert_eq!(
            next_hop(&secure, "http://example.com/next", &allowed).unwrap_err(),
            CapError::bad_args_with("redirect_downgrade")
        );
        assert_eq!(
            next_hop(&secure, "/next", &allowed).unwrap().as_str(),
            "https://example.com/next"
        );
        let plain = reqwest::Url::parse("http://example.com/start").unwrap();
        assert!(next_hop(&plain, "https://example.com/up", &allowed).is_ok());
        assert_eq!(
            next_hop(&plain, "https://other.example/up", &allowed).unwrap_err(),
            CapError::bad_args_with("host_not_allowed")
        );
    }

    #[tokio::test]
    async fn refuses_a_redirect_to_a_host_outside_the_allowlist() {
        // Oracle: only the first allowlisted local server may receive a
        // connection. A redirect target outside the exact host:port set is
        // refused before the executor opens that second connection.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).await.unwrap();
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{}/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                address.port().saturating_add(1)
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        let allowed_hosts = BTreeSet::from([format!("127.0.0.1:{}", address.port())]);
        let error = request(
            &serde_json::json!({"url": format!("http://{address}/start")}),
            &allowed_hosts,
        )
        .await
        .unwrap_err();
        server.await.unwrap();
        assert_eq!(error.reason().map(String::as_str), Some("host_not_allowed"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn host_secret_is_injected_only_for_its_exact_redirect_hop() {
        use id_caps::http_request::{HostHeaderBinding, validate_host_header_bindings};
        use std::io::Write as _;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

        async fn read_request_headers(stream: &mut tokio::net::TcpStream) -> String {
            let mut received = Vec::new();
            let mut chunk = [0; 1024];
            loop {
                let count = stream.read(&mut chunk).await.unwrap();
                assert_ne!(count, 0, "client closed before sending headers");
                received.extend_from_slice(&chunk[..count]);
                if received.windows(4).any(|part| part == b"\r\n\r\n") {
                    return String::from_utf8(received).unwrap();
                }
                assert!(
                    received.len() <= 16 * 1024,
                    "request headers exceeded the cap"
                );
            }
        }

        // Oracle: two local servers capture the exact wire headers. The
        // first is the binding's host and must receive the token; the second
        // is separately allowlisted but must not receive that credential.
        let first_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let first_address = first_listener.local_addr().unwrap();
        let second_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let second_address = second_listener.local_addr().unwrap();
        let first_entry = format!("127.0.0.1:{}", first_address.port());
        let second_entry = format!("127.0.0.1:{}", second_address.port());
        let second_url = format!("http://{second_address}/redirected");
        let first_server = tokio::spawn(async move {
            let (mut stream, _) = first_listener.accept().await.unwrap();
            let request = read_request_headers(&mut stream).await;
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: {second_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            request
        });
        let second_server = tokio::spawn(async move {
            let (mut stream, _) = second_listener.accept().await.unwrap();
            let request = read_request_headers(&mut stream).await;
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await
                .unwrap();
            request
        });

        let secret_dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(secret_dir.path(), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        let secret_path = secret_dir.path().join("api-token");
        let mut secret_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&secret_path)
            .unwrap();
        secret_file.write_all(b"Bearer local-test-token").unwrap();
        drop(secret_file);
        std::fs::set_permissions(&secret_path, std::fs::Permissions::from_mode(0o600)).unwrap();

        let bindings = validate_host_header_bindings(&[HostHeaderBinding {
            entry: first_entry.clone(),
            header: "Authorization".to_owned(),
            secret: "api-token".to_owned(),
        }])
        .unwrap();
        let allowed_hosts = BTreeSet::from([first_entry, second_entry]);
        let start_url = format!("http://{first_address}/start");
        assert!(is_allowed(&allowed_hosts, &start_url));
        assert_eq!(bindings_for(&bindings, &start_url).len(), 1);
        let secret_readback = read_host_secret(secret_dir.path(), "api-token").await;
        assert!(
            secret_readback.is_ok(),
            "the private host-secret file must pass the resolver checks"
        );
        drop(secret_readback);
        let outcome = request_with_host_config(
            &serde_json::json!({"url": start_url}),
            &allowed_hosts,
            &bindings,
            Some(secret_dir.path()),
        )
        .await
        .unwrap();

        let first_request = first_server.await.unwrap().to_ascii_lowercase();
        let second_request = second_server.await.unwrap().to_ascii_lowercase();
        assert!(first_request.contains("authorization: bearer local-test-token\r\n"));
        assert!(!second_request.contains("authorization:"));
        assert_eq!(outcome.status, 200);
        assert_eq!(outcome.body, b"ok");
        assert!(!String::from_utf8_lossy(&outcome.body).contains("local-test-token"));
    }

    mod proptests {
        use proptest::prelude::*;

        use super::*;

        proptest! {
            #[test]
            fn valid_secret_header_value_accepts_trimmed_printable_ascii_within_limit(
                first in b'!'..=b'~',
                middle in proptest::collection::vec(
                    prop_oneof![Just(b'\t'), Just(b' '), b'!'..=b'~'],
                    0..128,
                ),
                last in b'!'..=b'~',
            ) {
                let mut value = Vec::with_capacity(middle.len().saturating_add(2));
                value.push(first);
                value.extend_from_slice(&middle);
                value.push(last);
                prop_assume!(value.len() <= MAX_HTTP_REQUEST_HEADER_VALUE_BYTES);
                prop_assert!(valid_secret_header_value(&value));
            }

            #[test]
            fn valid_secret_header_value_rejects_leading_or_trailing_whitespace(
                ws in prop_oneof![Just(b' '), Just(b'\t')],
                body in "[!-~]{1,32}",
                leading in any::<bool>(),
            ) {
                let mut value = body.into_bytes();
                if leading {
                    value.insert(0, ws);
                } else {
                    value.push(ws);
                }
                prop_assert!(!valid_secret_header_value(&value));
            }

            #[test]
            fn valid_secret_header_value_rejects_control_or_non_ascii_bytes(
                prefix in "[!-~]{0,16}",
                bad in prop_oneof![
                    (0_u8..0x20).prop_filter("non-tab control", |&b| b != b'\t'),
                    0x7f_u8..=u8::MAX,
                ],
                suffix in "[!-~]{0,16}",
            ) {
                let mut value = prefix.into_bytes();
                value.push(bad);
                value.extend_from_slice(suffix.as_bytes());
                prop_assert!(!valid_secret_header_value(&value));
            }

            #[test]
            fn valid_secret_header_value_enforces_exact_length_ceiling(extra in 1_usize..16) {
                let at_limit = vec![b'x'; MAX_HTTP_REQUEST_HEADER_VALUE_BYTES];
                let over_limit = vec![b'x'; MAX_HTTP_REQUEST_HEADER_VALUE_BYTES.saturating_add(extra)];
                prop_assert!(!valid_secret_header_value(&[]));
                prop_assert!(valid_secret_header_value(&at_limit));
                prop_assert!(!valid_secret_header_value(&over_limit));
            }

            #[test]
            fn is_allowed_never_admits_when_allowlist_is_empty(url in "https?://[a-z0-9.-]{1,24}/[a-z0-9/_-]{0,16}") {
                let empty = BTreeSet::new();
                prop_assert!(!is_allowed(&empty, &url));
            }
        }
    }
}
