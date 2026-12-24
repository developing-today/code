#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::intranet::ip_in_cidr;

#[test]
fn ipv4_cidr_boundaries_and_invalid_prefixes() {
    assert!(ip_in_cidr("192.0.2.1".parse().unwrap(), "0.0.0.0/0"));
    assert!(ip_in_cidr("10.255.255.255".parse().unwrap(), "10.0.0.0/8"));
    assert!(!ip_in_cidr("11.0.0.0".parse().unwrap(), "10.0.0.0/8"));
    assert!(ip_in_cidr("203.0.113.7".parse().unwrap(), "203.0.113.7/32"));
    assert!(!ip_in_cidr(
        "203.0.113.8".parse().unwrap(),
        "203.0.113.7/32"
    ));
    assert!(!ip_in_cidr("10.0.0.1".parse().unwrap(), "10.0.0.0/33"));
    assert!(!ip_in_cidr("10.0.0.1".parse().unwrap(), "10.0.0.0"));
    assert!(!ip_in_cidr("10.0.0.1".parse().unwrap(), "bad/8"));
}

#[test]
fn ipv6_cidr_boundaries_and_cross_family_mismatch() {
    assert!(ip_in_cidr("2001:db8::1".parse().unwrap(), "::/0"));
    assert!(ip_in_cidr(
        "2001:db8:abcd::1234".parse().unwrap(),
        "2001:db8:abcd::/48"
    ));
    assert!(!ip_in_cidr(
        "2001:db8:abce::1".parse().unwrap(),
        "2001:db8:abcd::/48"
    ));
    assert!(ip_in_cidr(
        "2001:db8::7".parse().unwrap(),
        "2001:db8::7/128"
    ));
    assert!(!ip_in_cidr(
        "2001:db8::8".parse().unwrap(),
        "2001:db8::7/128"
    ));
    assert!(!ip_in_cidr(
        "2001:db8::1".parse().unwrap(),
        "2001:db8::/129"
    ));
    // Cross-family never matches.
    assert!(!ip_in_cidr("10.0.0.1".parse().unwrap(), "::/0"));
    assert!(!ip_in_cidr("2001:db8::1".parse().unwrap(), "0.0.0.0/0"));
}
