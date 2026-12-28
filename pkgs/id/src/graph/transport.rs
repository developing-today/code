//! One graph transfer on a mutually authenticated Iroh connection.
//! Tickets carry addresses and an expected reference pin. Possession does
//! not authorize a read. The host authorizes the authenticated peer key.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use anyhow::{Context, Result, ensure};
use id_core::connectivity::{self, RelayPolicy};
use id_core::portable_graph::digest;
use iroh::{
    Endpoint, EndpointAddr, TransportAddr,
    endpoint::{Connection, RecvStream, RelayMode, SendStream, presets},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const ALPN: &[u8] = b"/id-graph/1";
const FORMAT: &str = "id.graph-ticket.v1";
const PREFACE: &[u8] = b"GET/1\n";
const MAX_ADDRS: usize = 64;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    format: String,
    addr: EndpointAddr,
    pin: String,
}

pub(super) async fn bind(protocol: Option<&[u8]>, relay: bool) -> Result<Endpoint> {
    // Match `id id` on both ends. The default must not publish to pkarr
    // or use public DNS discovery, even when a ticket contains a relay.
    let key = id_store::store::load_or_create_keypair(id_core::KEY_FILE).await?;
    let mut builder = if relay {
        connectivity::public_builder(RelayPolicy::N0)
    } else {
        Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled)
    };
    if let Some(alpn) = protocol {
        builder = builder.alpns(vec![alpn.to_vec()]);
    }
    let endpoint = builder.secret_key(key).bind().await?;
    if relay && protocol.is_some() {
        connectivity::await_home_relay(&endpoint, connectivity::HOME_RELAY_DEADLINE).await?;
    }
    Ok(endpoint)
}

/// Advertise direct interface addresses by default. Include loopback
/// for two local processes on a machine with no external interface.
pub(super) async fn listen(pin: &str, relay: bool) -> Result<(Endpoint, Value)> {
    digest(pin)?;
    let endpoint = bind(Some(ALPN), relay).await?;
    let addr = address(&endpoint, relay)?;
    let ticket = serde_json::to_value(Ticket {
        format: FORMAT.to_owned(),
        addr,
        pin: pin.to_owned(),
    })?;
    Ok((endpoint, ticket))
}

/// Accept one dial and authorize its verified Iroh key before exposing data.
pub(super) async fn accept(
    endpoint: &Endpoint,
    allow: impl Fn(&str) -> Result<()>,
) -> Result<(Connection, SendStream, RecvStream)> {
    let incoming = endpoint.accept().await.context("graph listener closed")?;
    let conn = incoming.await?;
    let (send, mut recv) = conn.accept_bi().await?;
    let mut preface = [0u8; PREFACE.len()];
    recv.read_exact(&mut preface).await?;
    ensure!(preface == PREFACE, "bad graph transfer preface");
    allow(&conn.remote_id().to_string())?;
    Ok((conn, send, recv))
}

fn check_selection(pin: &str, selected: Option<&str>) -> Result<()> {
    digest(pin)?;
    if let Some(expected) = selected {
        ensure!(
            pin == expected,
            "graph ticket differs from selected inventory"
        );
    }
    Ok(())
}

/// Connect to the ticket's exact key. The caller must check the returned
/// reference pin before importing any data. The ticket itself must arrive
/// through a trusted channel.
pub(super) async fn connect(
    ticket: &Value,
    relay: bool,
    expected: &str,
    selected: Option<&str>,
) -> Result<(Endpoint, Connection, SendStream, RecvStream, String)> {
    let Ticket {
        format,
        mut addr,
        pin,
    } = Ticket::deserialize(ticket)?;
    ensure!(format == FORMAT, "unsupported graph ticket");
    check_selection(&pin, selected)?;
    ensure!(
        addr.addrs.len() <= MAX_ADDRS,
        "too many graph ticket addresses"
    );
    addr.addrs.retain(|a| {
        matches!(a, TransportAddr::Ip(_)) || (relay && matches!(a, TransportAddr::Relay(_)))
    });
    ensure!(!addr.addrs.is_empty(), "no usable graph ticket address");
    let target = addr.id;
    ensure!(target.to_string() == expected, "unexpected ticket issuer");
    let endpoint = bind(None, relay).await?;
    ensure!(
        endpoint.id() != target,
        "cannot replicate from this same Iroh identity"
    );
    let conn = connectivity::connect(&endpoint, addr, ALPN).await?;
    ensure!(conn.remote_id() == target, "graph sender identity mismatch");
    let (mut send, recv) = conn.open_bi().await?;
    // A QUIC bi-stream is only visible to the other side after the first write.
    send.write_all(PREFACE).await?;
    Ok((endpoint, conn, send, recv, pin))
}

pub(super) fn address(endpoint: &Endpoint, relay: bool) -> Result<EndpointAddr> {
    let mut addr = endpoint.addr();
    if !relay {
        for socket in endpoint.bound_sockets().iter() {
            let ip = match socket.ip() {
                IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
                IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
                ip => ip,
            };
            addr.addrs
                .insert(TransportAddr::Ip(SocketAddr::new(ip, socket.port())));
        }
    }
    ensure!(
        (1..=MAX_ADDRS).contains(&addr.addrs.len()),
        "invalid graph listener address count"
    );

    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::check_selection;
    use id_core::portable_graph::cid;

    #[test]
    fn test_inventory_pin_is_independent_of_ticket() {
        let pin = cid(b"selected");
        assert!(check_selection(&pin, None).is_ok());
        assert!(check_selection(&pin, Some(&pin)).is_ok());
        assert!(check_selection(&pin, Some(&cid(b"other"))).is_err());
        assert!(check_selection("bad", Some("bad")).is_err());
    }
}
