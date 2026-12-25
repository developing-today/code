#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::connectivity::{RelayPolicy, await_home_relay, public_builder};
use iroh::TransportAddr;

#[tokio::test]
async fn disabled_relay_endpoint_has_no_relay_addr_and_await_home_relay_times_out() {
    let endpoint = public_builder(RelayPolicy::Disabled)
        .clear_address_lookup()
        .bind()
        .await
        .unwrap();

    let addrs = endpoint.addr().addrs;
    assert!(
        !addrs
            .iter()
            .any(|addr| matches!(addr, TransportAddr::Relay(_))),
        "disabled relay policy must not advertise relay addresses: {addrs:?}"
    );

    let err = await_home_relay(&endpoint, Duration::from_millis(25))
        .await
        .unwrap_err();
    endpoint.close().await;

    let msg = err.to_string();
    assert!(msg.contains("timed out"), "{msg}");
    assert!(msg.contains("waiting for the home relay"), "{msg}");
}
