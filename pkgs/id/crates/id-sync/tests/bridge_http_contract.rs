#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::bridge::Head;
use id_sync::bridge_http::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_REQUEST_TIMEOUT, HttpResponse,
    PullPosition,
};

#[test]
fn http_bridge_constants_header_lookup_and_pull_position() {
    assert!(DEFAULT_CONNECT_TIMEOUT.as_secs() > 0);
    assert!(DEFAULT_REQUEST_TIMEOUT >= DEFAULT_CONNECT_TIMEOUT);
    assert!(DEFAULT_MAX_RESPONSE_BYTES > 0);

    let resp = HttpResponse {
        status: 200,
        headers: vec![
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("X-Trace-Id".to_owned(), "abc-123".to_owned()),
        ],
        body: Vec::new(),
    };
    assert_eq!(resp.header("content-type"), Some("application/json"));
    assert_eq!(resp.header("X-TRACE-ID"), Some("abc-123"));
    assert!(resp.header("X-Missing").is_none());

    let head = Head {
        author: "author-1".to_owned(),
        next_seq: 42,
        head: None,
    };
    let pos = PullPosition::from(&head);
    assert_eq!(pos.next_seq, 42);
    assert_eq!(pos.author, "author-1");
}
