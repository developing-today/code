#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::cid::Cid;
use id_import_atproto::pds::{PdsClient, url_encode};
use id_import_atproto::resolve::Fetcher;

struct MockFetcher {
    urls: Vec<String>,
    body: Vec<u8>,
}

impl Fetcher for MockFetcher {
    fn get(&mut self, url: &str) -> Result<Vec<u8>, String> {
        self.urls.push(url.to_owned());
        Ok(self.body.clone())
    }
}

#[test]
fn url_encode_escapes_reserved_characters() {
    assert_eq!(url_encode("did:plc:abc"), "did%3Aplc%3Aabc");
    assert_eq!(url_encode("a-b_c.d~e"), "a-b_c.d~e");
}

#[test]
fn pds_client_builds_expected_xrpc_endpoints() {
    let mut fetcher = MockFetcher {
        urls: Vec::new(),
        body: br#"{"did":"did:plc:alice"}"#.to_vec(),
    };
    let mut client = PdsClient::new(&mut fetcher, "https://pds.example/");

    let desc = client.describe_repo("did:plc:alice").unwrap();
    assert_eq!(desc["did"], "did:plc:alice");

    let _ = client
        .list_records(
            "did:plc:alice",
            "app.bsky.feed.post",
            Some(25),
            Some("cur1"),
        )
        .unwrap();
    let _ = client
        .get_record("did:plc:alice", "app.bsky.feed.post", "rkey1")
        .unwrap();
    let _ = client.get_repo_car("did:plc:alice").unwrap();
    let blob_cid = Cid::for_bytes(b"blob");
    let _ = client.get_blob("did:plc:alice", &blob_cid).unwrap();

    assert_eq!(fetcher.urls.len(), 5);
    assert!(fetcher.urls[0].contains("com.atproto.repo.describeRepo?did=did%3Aplc%3Aalice"));
    assert!(fetcher.urls[1].contains("limit=25&cursor=cur1"));
    assert!(fetcher.urls[2].contains("com.atproto.repo.getRecord"));
    assert!(fetcher.urls[3].contains("com.atproto.sync.getRepo"));
    assert!(fetcher.urls[4].contains("com.atproto.sync.getBlob"));
}
