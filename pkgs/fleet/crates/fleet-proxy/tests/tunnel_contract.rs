#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_proxy::tunnel::{
    TRANSPORT_DEADLINE, TUNNEL_READ_TIMEOUT, TUNNEL_WRITE_TIMEOUT, egress_from_url,
    egress_from_url_url_port, tunnel_open_error,
};
use std::time::Duration;

#[test]
fn tunnel_constants_egress_parsing_and_error_formatting() {
    assert_eq!(TRANSPORT_DEADLINE, Duration::from_secs(2));
    assert_eq!(TUNNEL_READ_TIMEOUT, Duration::from_secs(660));
    assert_eq!(TUNNEL_WRITE_TIMEOUT, Duration::from_secs(60));

    let eg = egress_from_url("http://user:pass@proxy.local:8080", 9090).unwrap();
    assert_eq!(eg.host, "proxy.local");
    assert_eq!(eg.port, 9090);

    let eg_url = egress_from_url_url_port("http://user:pass@proxy.local:8080").unwrap();
    assert_eq!(eg_url.host, "proxy.local");
    assert_eq!(eg_url.port, 8080);

    let io_err = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
    let msg = tunnel_open_error("laptop.internal", 4799, &io_err);
    assert!(msg.contains("laptop.internal"));
    assert!(msg.contains("4799"));
}
