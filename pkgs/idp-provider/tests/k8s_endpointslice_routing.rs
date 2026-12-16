//! EndpointSlice routing vectors (code#24954): graceful-shutdown
//! fallback to serving && terminating endpoints when zero ready
//! endpoints exist, and dual-stack IPv4/IPv6 slice aggregation.

use idp_provider::endpoint_routing::{
    AddressType, Endpoint, EndpointSlice, aggregate, route, select,
};

fn slice(family: AddressType, endpoints: Vec<Endpoint>) -> EndpointSlice {
    EndpointSlice {
        address_type: family,
        endpoints,
    }
}

fn dead(address: &str, port: u16) -> Endpoint {
    // Neither ready nor serving: never selectable.
    Endpoint {
        address: address.to_string(),
        port,
        ready: false,
        serving: false,
        terminating: true,
    }
}

#[test]
fn ready_endpoints_are_selected_and_draining_ones_are_not() {
    let eps = vec![
        Endpoint::ready("10.0.0.1", 80),
        Endpoint::draining("10.0.0.2", 80),
        dead("10.0.0.3", 80),
    ];
    let got = select(&eps);
    assert_eq!(got, vec![Endpoint::ready("10.0.0.1", 80)]);
}

#[test]
fn zero_ready_falls_back_to_serving_terminating() {
    // The graceful-shutdown case: the only pod is draining and its
    // replacement is not up yet. Routing must use the draining
    // endpoint rather than black-holing the Service.
    let eps = vec![Endpoint::draining("10.0.0.2", 80), dead("10.0.0.3", 80)];
    let got = select(&eps);
    assert_eq!(got, vec![Endpoint::draining("10.0.0.2", 80)]);
}

#[test]
fn zero_ready_and_nothing_serving_selects_nothing() {
    let eps = vec![dead("10.0.0.3", 80)];
    assert!(select(&eps).is_empty());
    assert!(select(&[]).is_empty());
}

#[test]
fn terminating_but_not_serving_is_not_fallback_eligible() {
    // terminating && !serving means the process is gone: the
    // fallback must not resurrect it.
    let gone = Endpoint {
        address: "10.0.0.9".to_string(),
        port: 80,
        ready: false,
        serving: false,
        terminating: true,
    };
    assert!(!gone.is_fallback_eligible());
    assert!(select(&[gone]).is_empty());
}

#[test]
fn dual_stack_aggregation_merges_families_and_dedups() {
    let v4 = slice(
        AddressType::Ipv4,
        vec![
            Endpoint::ready("10.0.0.1", 80),
            Endpoint::ready("10.0.0.2", 80),
        ],
    );
    // The v6 slice republishes 10.0.0.1's twin record shape plus a
    // genuine v6 endpoint; a resync duplicate of the v4 endpoint
    // (same address+port in a second slice) must collapse.
    let v4_resync = slice(AddressType::Ipv4, vec![Endpoint::ready("10.0.0.1", 80)]);
    let v6 = slice(AddressType::Ipv6, vec![Endpoint::ready("fd00::1", 80)]);
    let got = aggregate(&[v4, v4_resync, v6]);
    assert_eq!(got.len(), 3);
    assert!(got.contains(&Endpoint::ready("10.0.0.1", 80)));
    assert!(got.contains(&Endpoint::ready("10.0.0.2", 80)));
    assert!(got.contains(&Endpoint::ready("fd00::1", 80)));
    // Same address on a DIFFERENT port is a different endpoint.
    let two_ports = aggregate(&[slice(
        AddressType::Ipv4,
        vec![
            Endpoint::ready("10.0.0.1", 80),
            Endpoint::ready("10.0.0.1", 443),
        ],
    )]);
    assert_eq!(two_ports.len(), 2);
}

#[test]
fn dual_stack_route_uses_ready_from_either_family() {
    // v4 has only a draining endpoint; v6 has a ready one. The
    // aggregate has a ready endpoint, so NO fallback happens and
    // the draining v4 endpoint stays out.
    let slices = vec![
        slice(AddressType::Ipv4, vec![Endpoint::draining("10.0.0.1", 80)]),
        slice(AddressType::Ipv6, vec![Endpoint::ready("fd00::1", 80)]),
    ];
    assert_eq!(route(&slices), vec![Endpoint::ready("fd00::1", 80)]);
}

#[test]
fn dual_stack_route_falls_back_across_families() {
    // Zero ready in BOTH families: fallback draws the draining
    // endpoints of both families.
    let slices = vec![
        slice(AddressType::Ipv4, vec![Endpoint::draining("10.0.0.1", 80)]),
        slice(AddressType::Ipv6, vec![Endpoint::draining("fd00::1", 80)]),
    ];
    let got = route(&slices);
    assert_eq!(got.len(), 2);
    assert!(got.contains(&Endpoint::draining("10.0.0.1", 80)));
    assert!(got.contains(&Endpoint::draining("fd00::1", 80)));
}
