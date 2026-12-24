#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_core::ip_evidence::ForwardTrust;

#[test]
fn default_forward_trust_trusts_no_peer() {
    let trust = ForwardTrust::default();
    assert!(trust.trusted_proxies.is_empty());
    assert!(!trust.trusts(&IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(!trust.trusts(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
}

#[test]
fn forward_trust_matches_ipv4_and_non_canonical_ipv6() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert("192.0.2.10".to_owned());
    trust
        .trusted_proxies
        .insert("2001:0db8:0000:0000:0000:0000:0000:0001".to_owned());

    assert!(trust.trusts(&IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10))));
    assert!(!trust.trusts(&IpAddr::V4(Ipv4Addr::new(192, 0, 2, 11))));

    let canonical_v6: IpAddr = "2001:db8::1".parse().unwrap();
    assert!(trust.trusts(&canonical_v6));
    let other_v6: IpAddr = "2001:db8::2".parse().unwrap();
    assert!(!trust.trusts(&other_v6));
}

#[test]
fn malformed_proxy_entries_never_match_real_peers() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert("not-an-ip".to_owned());
    trust.trusted_proxies.insert("192.0.2.10/24".to_owned());

    assert!(!trust.trusts(&IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10))));
    assert!(!trust.trusts(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
}
