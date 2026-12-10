//! Async network executor for the `http.request` capability (#21545).
//!
//! Unlike `http.fetch`, this client runs on the actor's Tokio runtime.
//! Redirects are followed here rather than by reqwest so every hop is
//! revalidated against the operator's exact host and port allowlist.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::Duration;

use id_caps::http_fetch_url::{http_fetch_entry_admits, validate_http_fetch_url};
use id_caps::http_request::{
    HttpMethod, HttpRequest, MAX_HTTP_REQUEST_RESPONSE_BYTES, filter_response_headers,
    validate_http_request,
};
use reqwest::header::{HeaderName, HeaderValue, LOCATION};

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
    let request = validate_http_request(args)?;
    if !is_allowed(allowed_hosts, &request.url) {
        return Err(CapError::bad_args_with("host_not_allowed"));
    }
    perform(request, allowed_hosts).await
}

fn is_allowed(allowed_hosts: &BTreeSet<String>, url: &str) -> bool {
    validate_http_fetch_url(url).is_ok()
        && allowed_hosts
            .iter()
            .any(|entry| http_fetch_entry_admits(entry, url))
}

async fn perform(
    request: HttpRequest,
    allowed_hosts: &BTreeSet<String>,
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
                hops += 1;
                if hops > MAX_HTTP_FETCH_REDIRECTS {
                    return Err(CapError::failed_with("too_many_redirects"));
                }
                let next = current
                    .join(location)
                    .map_err(|_| CapError::bad_args_with("host_not_allowed"))?;
                if !is_allowed(allowed_hosts, next.as_str()) {
                    return Err(CapError::bad_args_with("host_not_allowed"));
                }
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

#[cfg(test)]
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
}
