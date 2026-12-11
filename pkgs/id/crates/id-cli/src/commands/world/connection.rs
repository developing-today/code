//! World connection and client endpoint setup.

use super::*;

/// Dial a world host and open one session.
pub(super) async fn connect(
    node: &str,
    addrs: &[SocketAddr],
    no_relay: bool,
    world: Option<&str>,
) -> Result<(Endpoint, WorldClient)> {
    if !is_node_id(node) {
        bail!("`{node}` is not a node ID (expected 64 hex characters)");
    }
    let id: EndpointId = node.parse().context("parse node ID")?;
    let endpoint = client_endpoint(addrs, no_relay).await?;
    let addr = EndpointAddr::from_parts(id, addrs.iter().copied().map(TransportAddr::Ip));
    let client = WorldClient::connect(&endpoint, addr)
        .await?
        .with_world(world);
    Ok((endpoint, client))
}

/// A client endpoint for reaching a host: direct addresses need neither
/// relay nor discovery, so keep it off the public network in that case.
pub(super) async fn client_endpoint(addrs: &[SocketAddr], no_relay: bool) -> Result<Endpoint> {
    let key = load_or_create_keypair(CLIENT_KEY_FILE).await?;
    let endpoint = if addrs.is_empty() {
        id_core::connectivity::public_builder(id_core::connectivity::RelayPolicy::from_no_relay(
            no_relay,
        ))
        .secret_key(key)
        .bind()
        .await?
    } else {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .secret_key(key)
            .bind()
            .await?
    };
    Ok(endpoint)
}
