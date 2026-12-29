#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_core::ip_evidence::ForwardTrust;

#[test]
fn forward_trust_matches_canonical_v4_and_v6_and_ignores_invalid() {
    let empty = ForwardTrust::default();
    let v4 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    let v6 = IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().unwrap());
    assert!(!empty.trusts(&v4));
    assert!(!empty.trusts(&v6));

    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert(String::from("192.0.2.10"));
    trust
        .trusted_proxies
        .insert(String::from("2001:0db8:0:0:0:0:0:1"));
    trust.trusted_proxies.insert(String::from("not-an-ip"));

    assert!(trust.trusts(&v4));
    assert!(trust.trusts(&v6));
    assert!(!trust.trusts(&IpAddr::V4(Ipv4Addr::new(192, 0, 2, 11))));
}
