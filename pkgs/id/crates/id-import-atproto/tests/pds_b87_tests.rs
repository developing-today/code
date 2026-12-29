#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::cid::Cid;
use id_import_atproto::pds::{PdsClient, url_encode};
use id_import_atproto::resolve::Fetcher;

struct MockFetcher {
    urls: Vec<String>,
    body: Vec<u8>,
}

impl Fetcher for MockFetcher {
    fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String> {
        self.urls.push(url.to_string());
        Ok(self.body.clone())
    }
}

#[test]
fn url_encode_escapes_colons_and_spaces() {
    assert_eq!(url_encode("did:plc:abc123"), "did%3Aplc%3Aabc123");
    assert_eq!(url_encode("a b"), "a%20b");
    assert_eq!(url_encode("safe_name-1.2~"), "safe_name-1.2~");
}

#[test]
fn pds_client_describe_repo_and_get_record_construct_xrpc_urls() {
    let mut fetcher = MockFetcher {
        urls: Vec::new(),
        body: br#"{"did":"did:plc:pdsb87"}"#.to_vec(),
    };
    let mut client = PdsClient::new(&mut fetcher, "https://pds.example.com/");
    let described = client.describe_repo("did:plc:pdsb87").unwrap();
    assert_eq!(described["did"], "did:plc:pdsb87");

    let _rec = client
        .get_record("did:plc:pdsb87", "app.bsky.feed.post", "r1")
        .unwrap();

    assert_eq!(fetcher.urls.len(), 2);
    assert!(fetcher.urls[0].contains("/xrpc/com.atproto.repo.describeRepo?did=did%3Aplc%3Apdsb87"));
    assert!(fetcher.urls[1].contains("/xrpc/com.atproto.repo.getRecord?"));
    assert!(fetcher.urls[1].contains("rkey=r1"));
}

#[test]
fn pds_client_get_repo_car_and_get_blob_return_raw_bytes() {
    let cid = Cid::for_bytes(b"blob-body");
    let mut fetcher = MockFetcher {
        urls: Vec::new(),
        body: b"raw-bytes".to_vec(),
    };
    let mut client = PdsClient::new(&mut fetcher, "https://pds.example.com");
    assert_eq!(client.get_repo_car("did:plc:pdsb87").unwrap(), b"raw-bytes");
    assert_eq!(
        client.get_blob("did:plc:pdsb87", &cid).unwrap(),
        b"raw-bytes"
    );

    assert!(fetcher.urls[0].contains("com.atproto.sync.getRepo"));
    assert!(fetcher.urls[1].contains("com.atproto.sync.getBlob"));
    assert!(fetcher.urls[1].contains(&cid.to_string()));
}
