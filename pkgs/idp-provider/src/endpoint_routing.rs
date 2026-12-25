//! EndpointSlice endpoint routing (code#24954).
//!
//! Models the endpoint-selection rules a consumer of Kubernetes
//! EndpointSlice objects applies when routing to a Service:
//!
//! * **Conditions.** Every endpoint carries the three conditions
//!   the EndpointSlice API publishes — `ready`, `serving`, and
//!   `terminating`. For a non-terminating endpoint all three agree;
//!   during graceful shutdown an endpoint flips to
//!   `terminating = true` and `ready = false` while it keeps
//!   `serving = true` until the process actually exits.
//! * **Ready-first selection.** Routers use ready endpoints. Only
//!   when a service has ZERO ready endpoints does the graceful-
//!   shutdown fallback apply: endpoints that are still
//!   `serving && terminating` are used, so in-flight traffic to a
//!   draining pod is not black-holed while its replacement is not
//!   yet ready. Endpoints that are neither ready nor
//!   serving-and-terminating are never selected.
//! * **Dual-stack aggregation.** A dual-stack Service publishes one
//!   slice set per address family. Routing aggregates the endpoints
//!   of both families into one candidate set, deduplicated by
//!   (address, port): the same endpoint published by two slices
//!   (e.g. after a resync) must not be double-weighted, and both
//!   families stay represented in the aggregate.

use std::collections::BTreeSet;

/// The address family of an EndpointSlice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AddressType {
    Ipv4,
    Ipv6,
}

/// One endpoint of an EndpointSlice, with its published conditions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub address: String,
    pub port: u16,
    pub ready: bool,
    pub serving: bool,
    pub terminating: bool,
}

impl Endpoint {
    /// A healthy endpoint: ready, serving, not terminating.
    pub fn ready(address: &str, port: u16) -> Endpoint {
        Endpoint {
            address: address.to_string(),
            port,
            ready: true,
            serving: true,
            terminating: false,
        }
    }

    /// A gracefully-draining endpoint: no longer ready, still
    /// serving while it terminates.
    pub fn draining(address: &str, port: u16) -> Endpoint {
        Endpoint {
            address: address.to_string(),
            port,
            ready: false,
            serving: true,
            terminating: true,
        }
    }

    /// Eligible for the graceful-shutdown fallback: still serving
    /// while terminating, but not ready.
    pub fn is_fallback_eligible(&self) -> bool {
        !self.ready && self.serving && self.terminating
    }
}

/// One EndpointSlice: the endpoints of one address family for one
/// port of a Service.
#[derive(Clone, Debug)]
pub struct EndpointSlice {
    pub address_type: AddressType,
    pub endpoints: Vec<Endpoint>,
}

/// Aggregate the endpoints of every slice of a Service into one
/// deduplicated candidate set, sorted by (address, port) so the
/// result is deterministic. Both address families are represented
/// whenever their slices publish endpoints.
pub fn aggregate(slices: &[EndpointSlice]) -> Vec<Endpoint> {
    let mut seen: BTreeSet<(String, u16)> = BTreeSet::new();
    let mut out: Vec<Endpoint> = Vec::new();
    for slice in slices {
        for ep in &slice.endpoints {
            if seen.insert((ep.address.clone(), ep.port)) {
                out.push(ep.clone());
            }
        }
    }
    out.sort_by(|a, b| (&a.address, a.port).cmp(&(&b.address, b.port)));
    out
}

/// Select the endpoints to route to from an aggregated candidate
/// set: ready endpoints when at least one exists; otherwise the
/// graceful-shutdown fallback — endpoints that are still serving
/// while terminating. Never returns an endpoint that is neither.
pub fn select(endpoints: &[Endpoint]) -> Vec<Endpoint> {
    let ready: Vec<Endpoint> = endpoints.iter().filter(|e| e.ready).cloned().collect();
    if !ready.is_empty() {
        return ready;
    }
    endpoints
        .iter()
        .filter(|e| e.is_fallback_eligible())
        .cloned()
        .collect()
}

/// Aggregate then select — the full routing decision for a Service.
pub fn route(slices: &[EndpointSlice]) -> Vec<Endpoint> {
    select(&aggregate(slices))
}
