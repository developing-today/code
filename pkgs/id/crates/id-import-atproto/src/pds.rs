//! Light record reads against an account's PDS (issue decomposition
//! item 3): `describeRepo`, `listRecords`, `getRecord` over the injected
//! transport, unauthenticated.
//!
//! These reads trust the PDS for completeness — they are for display and
//! discovery. Anything that needs a verification claim goes through
//! [`crate::repo::ingest_car`] instead; the two paths are deliberately
//! separate types so a caller cannot mistake a light read for a verified
//! one.

use std::fmt::Write as _;

use serde_json::Value as Json;

use crate::error::{Error, Result};
use crate::resolve::Fetcher;

/// A client for one PDS endpoint, borrowing the caller's transport.
pub struct PdsClient<'a> {
    fetcher: &'a mut dyn Fetcher,
    endpoint: String,
}

impl std::fmt::Debug for PdsClient<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdsClient")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl<'a> PdsClient<'a> {
    /// Create a client for `endpoint` (the `#atproto_pds` service
    /// endpoint from the account's DID document).
    #[must_use]
    pub fn new(fetcher: &'a mut dyn Fetcher, endpoint: &str) -> Self {
        Self {
            fetcher,
            endpoint: endpoint.trim_end_matches('/').to_string(),
        }
    }

    /// The normalized PDS base URL (trailing slashes trimmed).
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn get_json(&mut self, path_and_query: &str) -> Result<Json> {
        let url = format!("{}{path_and_query}", self.endpoint);
        let body = self.fetcher.get(&url).map_err(|message| Error::Fetch {
            url: url.clone(),
            message,
        })?;
        Ok(serde_json::from_slice(&body)?)
    }

    /// `com.atproto.repo.describeRepo` — the repo's handle, DID,
    /// collections, and related metadata as the PDS reports them.
    ///
    /// # Errors
    /// Returns an error on transport or JSON failure.
    pub fn describe_repo(&mut self, did: &str) -> Result<Json> {
        self.get_json(&format!(
            "/xrpc/com.atproto.repo.describeRepo?did={}",
            url_encode(did)
        ))
    }

    /// `com.atproto.repo.listRecords` — one page of records of
    /// `collection` for the account.
    ///
    /// # Errors
    /// Returns an error on transport or JSON failure.
    pub fn list_records(
        &mut self,
        did: &str,
        collection: &str,
        limit: Option<u32>,
        cursor: Option<&str>,
    ) -> Result<Json> {
        let mut query = format!(
            "/xrpc/com.atproto.repo.listRecords?repo={}&collection={}",
            url_encode(did),
            url_encode(collection)
        );
        if let Some(limit) = limit {
            let _ = write!(query, "&limit={limit}");
        }
        if let Some(cursor) = cursor {
            query.push_str("&cursor=");
            query.push_str(&url_encode(cursor));
        }
        self.get_json(&query)
    }

    /// `com.atproto.repo.getRecord` — one record by collection and rkey.
    ///
    /// # Errors
    /// Returns an error on transport or JSON failure.
    pub fn get_record(&mut self, did: &str, collection: &str, rkey: &str) -> Result<Json> {
        self.get_json(&format!(
            "/xrpc/com.atproto.repo.getRecord?repo={}&collection={}&rkey={}",
            url_encode(did),
            url_encode(collection),
            url_encode(rkey)
        ))
    }

    /// `com.atproto.sync.getRepo` — the repo CAR for the account, ready
    /// for [`crate::repo::ingest_car`]. This is the one PDS read whose
    /// result is *not* trusted: it is the input to verification.
    ///
    /// # Errors
    /// Returns an error on transport failure.
    pub fn get_repo_car(&mut self, did: &str) -> Result<Vec<u8>> {
        let url = format!(
            "{}/xrpc/com.atproto.sync.getRepo?did={}",
            self.endpoint,
            url_encode(did)
        );
        self.fetcher
            .get(&url)
            .map_err(|message| Error::Fetch { url, message })
    }

    /// Fetch one blob's bytes (`com.atproto.sync.getBlob`). The bytes
    /// are **not** verified by this call — a PDS can serve anything —
    /// verification is the caller's step: the bytes must hash to `cid`
    /// (see [`crate::blobs::fetch_missing_blobs`], which checks before
    /// storing).
    pub fn get_blob(&mut self, did: &str, cid: &crate::cid::Cid) -> Result<Vec<u8>> {
        let url = format!(
            "{}/xrpc/com.atproto.sync.getBlob?did={}&cid={}",
            self.endpoint,
            url_encode(did),
            url_encode(&cid.to_string())
        );
        self.fetcher
            .get(&url)
            .map_err(|message| Error::Fetch { url, message })
    }
}

/// Percent-encode a query parameter value (unreserved characters pass
/// through; everything else becomes `%XX`).
#[must_use]
pub fn url_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push(HEX[usize::from(byte >> 4)] as char);
                out.push(HEX[usize::from(byte & 0x0f)] as char);
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::resolve::Fetcher;

    #[derive(Default)]
    struct RecordingFetcher {
        routes: BTreeMap<String, Vec<u8>>,
        requested: Vec<String>,
    }
    impl Fetcher for RecordingFetcher {
        fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String> {
            self.requested.push(url.to_string());
            self.routes
                .get(url)
                .cloned()
                .ok_or_else(|| format!("no route for {url}"))
        }
    }

    /// Oracle: the client builds the XRPC URLs the PDS expects — DID
    /// percent-encoded, parameters in place — and returns parsed JSON.
    #[test]
    fn client_builds_xrpc_urls_and_parses_json() {
        let mut fetcher = RecordingFetcher::default();
        fetcher.routes.insert(
            "https://pds.example.com/xrpc/com.atproto.repo.getRecord?repo=did%3Aplc%3Aabc&collection=app.bsky.feed.post&rkey=3jzfcijpj2z2a".to_string(),
            br#"{"uri":"at://did:plc:abc/app.bsky.feed.post/3jzfcijpj2z2a","value":{"text":"hi"}}"#.to_vec(),
        );
        let record = {
            let mut client = PdsClient::new(&mut fetcher, "https://pds.example.com/");
            client
                .get_record("did:plc:abc", "app.bsky.feed.post", "3jzfcijpj2z2a")
                .unwrap()
        };
        assert_eq!(record["value"]["text"], "hi");
        assert_eq!(fetcher.requested.len(), 1);
    }

    /// Oracle: url_encode leaves unreserved characters alone and encodes
    /// the DID colon.
    #[test]
    fn url_encode_follows_query_rules() {
        assert_eq!(url_encode("did:plc:abc"), "did%3Aplc%3Aabc");
        assert_eq!(url_encode("app.bsky.feed.post"), "app.bsky.feed.post");
        assert_eq!(url_encode("a b&c"), "a%20b%26c");
    }

    /// Oracle: `url_encode` percent-encodes multi-byte UTF-8 sequences as
    /// uppercase hex bytes and passes RFC 3986 unreserved characters through.
    #[test]
    fn url_encode_handles_utf8_and_reserved_bytes() {
        assert_eq!(url_encode(""), "");
        assert_eq!(url_encode("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(url_encode("café"), "caf%C3%A9");
        assert_eq!(url_encode("a+b/c?d=e"), "a%2Bb%2Fc%3Fd%3De");
    }

    /// Oracle: `PdsClient` normalizes its endpoint and builds the expected
    /// XRPC URLs for `describeRepo`, `listRecords`, `getRepo`, and `getBlob`.
    #[test]
    fn client_endpoint_describe_list_car_and_blob() {
        let blob_cid = crate::cid::Cid::for_blob_bytes(b"blob-data");
        let mut fetcher = RecordingFetcher::default();
        fetcher.routes.insert(
            "https://pds.example.com/xrpc/com.atproto.repo.describeRepo?did=did%3Aplc%3Aabc"
                .to_owned(),
            br#"{"did":"did:plc:abc","handle":"alice.example.com"}"#.to_vec(),
        );
        fetcher.routes.insert(
            "https://pds.example.com/xrpc/com.atproto.repo.listRecords?repo=did%3Aplc%3Aabc&collection=app.bsky.feed.post&limit=25&cursor=abc%2B1%2F2"
                .to_owned(),
            br#"{"records":[]}"#.to_vec(),
        );
        fetcher.routes.insert(
            "https://pds.example.com/xrpc/com.atproto.sync.getRepo?did=did%3Aplc%3Aabc".to_owned(),
            b"car-bytes".to_vec(),
        );
        fetcher.routes.insert(
            format!(
                "https://pds.example.com/xrpc/com.atproto.sync.getBlob?did=did%3Aplc%3Aabc&cid={blob_cid}"
            ),
            b"blob-data".to_vec(),
        );

        let mut client = PdsClient::new(&mut fetcher, "https://pds.example.com///");
        assert_eq!(client.endpoint(), "https://pds.example.com");
        assert_eq!(
            client.describe_repo("did:plc:abc").unwrap()["handle"],
            "alice.example.com"
        );
        assert_eq!(
            client
                .list_records(
                    "did:plc:abc",
                    "app.bsky.feed.post",
                    Some(25),
                    Some("abc+1/2")
                )
                .unwrap()["records"],
            serde_json::json!([])
        );
        assert_eq!(client.get_repo_car("did:plc:abc").unwrap(), b"car-bytes");
        assert_eq!(
            client.get_blob("did:plc:abc", &blob_cid).unwrap(),
            b"blob-data"
        );
    }
}
