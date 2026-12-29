#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn allowed_query_pairs_empty_ampersands_and_fragments_parse_cleanly() {
    let uri =
        IdUriV2::parse("id://node.example/obj?via=raw&&via&via=a=b#frag?cap=ignored").unwrap();
    assert_eq!(
        uri.query,
        vec![
            ("via".to_owned(), "raw".to_owned()),
            ("via".to_owned(), String::new()),
            ("via".to_owned(), "a=b".to_owned()),
        ]
    );
    assert_eq!(uri.fragment.as_deref(), Some("frag?cap=ignored"));
    assert_eq!(
        uri.to_string(),
        "id://node.example/obj?via=raw&via&via=a=b#frag?cap=ignored"
    );
    assert_eq!(
        IdUriV2::parse("id://node.example/obj?view=raw"),
        Err(IdUriV2Error::UndeclaredQueryParameter("view".to_owned()))
    );
}

#[test]
fn empty_query_and_empty_fragment_parse_without_error() {
    let uri = IdUriV2::parse("id://node.example/obj?#").unwrap();
    assert_eq!(
        uri.query,
        [] as [(std::string::String, std::string::String); 0]
    );
    assert_eq!(uri.fragment.as_deref(), Some(""));
    assert_eq!(uri.to_string(), "id://node.example/obj#");
}
