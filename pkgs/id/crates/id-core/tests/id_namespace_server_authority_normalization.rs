#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::ServerAuthority;
use id_core::id_uri::IdUri;

#[test]
fn server_authority_normalizes_case_and_formats_port() {
    let a = ServerAuthority::parse("Example.COM").unwrap();
    let b = ServerAuthority::parse("example.com").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.to_string(), "example.com");

    let with_port = ServerAuthority::parse("Example.COM:8443").unwrap();
    assert_ne!(a, with_port);
    assert_eq!(with_port.to_string(), "example.com:8443");

    let uri = IdUri::parse("id://EXAMPLE.COM:8443/docs/a").unwrap();
    assert_eq!(ServerAuthority::of(&uri), with_port);
}
