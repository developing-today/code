//! How the planes of the config document compose: slice 9111-03, the
//! composition part (#9111 record §3.2 to §3.5 and §7.4; issue #10194).
//!
//! The peer (`peers[]`), link (`links`), storage (`storage`), tier
//! (`tiers`) and namespace (`namespaces`) planes are modelled in their
//! own modules. This module states how they combine when an operation
//! with a peer is decided, and it is built so that one plane cannot
//! stand in for another:
//!
//! - **Authorization comes from the peer plane alone** (#9141 §3: the
//!   class is a ceiling, `operations` is the grant, relay needs its own
//!   grant). [`authorize`] takes only the peer entries, so no link
//!   kind, storage binding, tier label, namespace registry or mode can
//!   widen or narrow it. Record §3.5: "a tier label never authorizes
//!   access"; record §2: a link kind "cannot add an unauthenticated
//!   path".
//! - **Transport comes from the link plane alone.** [`carrier`] takes
//!   only the resolved links and says which enabled link kind can carry
//!   the operation. A link that is on grants nothing; a link that is off
//!   denies transport, never trust.
//! - **The decision is the conjunction.** [`ResolvedConfig::decide`]
//!   reports both parts separately, so a caller (and `explain`) can tell
//!   "not authorized" from "authorized, but no link carries it".
//!
//! The control link (emergency peer disable, key revocation) is always
//! available and carries no peer operation (record §3.3, §5.3).
//!
//! A policy outside its validity window evaluates as `unknown` (#9141
//! §5: "past expiry evaluates as unknown"), so the decision takes the
//! evaluation instant explicitly rather than reading a clock.

use crate::peers::{PeerInstant, parse_rfc3339};
use crate::{PeerClass, PeerEntry, PeerOperation, ResolvedConfig, ResolvedLinks};

/// A plane of the config document (record §7.4). The planes stay
/// separate sections with separate owners of meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Plane {
    /// `mode`: the behaviour bundle. Never confers identity or privilege.
    Mode,
    /// `peers[]`: peer class, operations and relay grant (#9141).
    Peer,
    /// `links`: per-kind transport defaults.
    Link,
    /// `storage`: store bindings, durability, sync participation.
    Storage,
    /// `tiers`: tier identifiers mapped to placement and retention.
    Tier,
    /// `fanout`: fan-out keys (#9144).
    Fanout,
    /// `namespaces`: the namespace registry reference (#9116).
    Namespace,
}

impl Plane {
    /// Every plane, in the record §7.4 table order.
    pub const ALL: [Self; 7] = [
        Self::Mode,
        Self::Peer,
        Self::Link,
        Self::Storage,
        Self::Tier,
        Self::Fanout,
        Self::Namespace,
    ];

    /// The top-level document section the plane lives in.
    #[must_use]
    pub const fn section(self) -> &'static str {
        match self {
            Self::Mode => "mode",
            Self::Peer => "peers",
            Self::Link => "links",
            Self::Storage => "storage",
            Self::Tier => "tiers",
            Self::Fanout => "fanout",
            Self::Namespace => "namespaces",
        }
    }

    /// The plane a top-level document section belongs to, or `None` for
    /// a document-wide section (identity, version, ceilings, gates,
    /// behaviour, extensions) that is not one of the planes.
    #[must_use]
    pub fn of_section(section: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|plane| plane.section() == section)
    }
}

/// A link kind (record §3.3). Its wire contract is fixed by its
/// protocol; config only chooses whether it is on and its defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LinkKind {
    /// Signed events and objects.
    Sync,
    /// Read-only queries and signed answers, fan-out included.
    Query,
    /// Outbound-only delivery.
    SendOnly,
    /// Emergency peer disable and key revocation. Always on.
    Control,
}

impl LinkKind {
    /// Every link kind.
    pub const ALL: [Self; 4] = [Self::Sync, Self::Query, Self::SendOnly, Self::Control];

    /// The wire name, as the `links` section spells it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Query => "query",
            Self::SendOnly => "send_only",
            Self::Control => "control",
        }
    }

    /// The link kinds that can carry a peer operation, in preference
    /// order (record §3.3). Inbound acceptance and outbound sends ride
    /// sync; outbound sends may also ride send-only delivery; queries,
    /// answers and relayed queries ride query. The control link carries
    /// no peer operation.
    #[must_use]
    pub const fn carriers(operation: PeerOperation) -> &'static [Self] {
        match operation {
            PeerOperation::SyncAccept => &[Self::Sync],
            PeerOperation::SyncSend => &[Self::Sync, Self::SendOnly],
            PeerOperation::QueryOut | PeerOperation::QueryAnswer | PeerOperation::Relay => {
                &[Self::Query]
            }
        }
    }

    /// Whether this kind is on in the resolved link plane. The control
    /// link is always on.
    #[must_use]
    pub const fn enabled_in(self, links: &ResolvedLinks) -> bool {
        match self {
            Self::Sync => links.sync.enabled,
            Self::Query => links.query.enabled,
            Self::SendOnly => links.send_only.enabled,
            Self::Control => true,
        }
    }
}

/// Why the peer plane denies an operation (#9141 §3 denial names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Denial {
    /// No entry for this peer: no configured trust, deny everything.
    UnknownPeer,
    /// The entry's class is `unknown`.
    UnknownClass,
    /// The entry's `valid_from` is after the evaluation instant; it
    /// evaluates as `unknown` until then.
    NotYetValid,
    /// The entry's `expires_at` is at or before the evaluation instant;
    /// it evaluates as `unknown` from then on.
    Expired,
    /// The class can never grant this operation (the class is a
    /// ceiling).
    ClassForbids,
    /// Relay needs the separate `relay_granted` grant; no class implies
    /// it.
    RelayNotGranted,
    /// The class allows the operation but the entry does not list it.
    NotConfigured,
}

impl Denial {
    /// A stable `snake_case` name for logs and explain output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownPeer => "unknown_peer",
            Self::UnknownClass => "unknown_class",
            Self::NotYetValid => "not_yet_valid",
            Self::Expired => "expired",
            Self::ClassForbids => "class_forbids",
            Self::RelayNotGranted => "relay_not_granted",
            Self::NotConfigured => "not_configured",
        }
    }

    /// Whether the denial is caused by the policy's validity window (`NotYetValid` or `Expired`).
    #[must_use]
    pub const fn is_temporal(self) -> bool {
        matches!(self, Self::NotYetValid | Self::Expired)
    }

    /// Whether the peer or its class is unrecognized (`UnknownPeer` or `UnknownClass`).
    #[must_use]
    pub const fn is_unknown(self) -> bool {
        matches!(self, Self::UnknownPeer | Self::UnknownClass)
    }
}

/// Whether a class can ever grant an operation.
///
/// This is the ceiling the load validator enforces on `operations`
/// (record §3.2 and #9141 §3). `send_only` never accepts inbound data, `accept_signed_from` never
/// sends, `unknown` grants nothing, and relay is never granted by a
/// class alone ([`authorize`] also requires `relay_granted`).
#[must_use]
pub const fn class_allows(class: PeerClass, operation: PeerOperation) -> bool {
    match class {
        PeerClass::Unknown => false,
        PeerClass::FullyTrusted => true,
        PeerClass::SendOnly => {
            !matches!(operation, PeerOperation::SyncAccept | PeerOperation::Relay)
        }
        PeerClass::AcceptSignedFrom => {
            !matches!(operation, PeerOperation::SyncSend | PeerOperation::Relay)
        }
    }
}

/// Decide an operation with a peer from the peer plane alone.
///
/// `now_unix` is the evaluation instant in seconds since the Unix epoch.
/// A policy is in force from `valid_from` (inclusive) until `expires_at`
/// (exclusive); outside that window it evaluates as `unknown`.
///
/// # Errors
/// Returns the [`Denial`] naming the first rule that refuses the
/// operation.
pub fn authorize(
    peers: &[PeerEntry],
    peer_id: &str,
    operation: PeerOperation,
    now_unix: i64,
) -> Result<(), Denial> {
    authorize_nanos(
        peers,
        peer_id,
        operation,
        i128::from(now_unix) * 1_000_000_000,
    )
}

/// Decide a peer operation at signed nanoseconds since the Unix epoch.
/// Policy bounds retain all their decimal digits, including sub-nanosecond
/// precision. The start is inclusive and expiry is exclusive.
///
/// # Errors
/// Returns the [`Denial`] naming the first rule that refuses the operation.
pub fn authorize_nanos(
    peers: &[PeerEntry],
    peer_id: &str,
    operation: PeerOperation,
    now_unix_nanos: i128,
) -> Result<(), Denial> {
    let now = PeerInstant::from_unix_nanos(now_unix_nanos);
    let Some(entry) = peers.iter().find(|entry| entry.peer_id == peer_id) else {
        return Err(Denial::UnknownPeer);
    };
    if let Some(text) = entry.valid_from.as_deref() {
        match parse_rfc3339(text) {
            Some(from) if now >= from => {}
            _ => return Err(Denial::NotYetValid),
        }
    }
    if let Some(text) = entry.expires_at.as_deref() {
        match parse_rfc3339(text) {
            Some(until) if now < until => {}
            _ => return Err(Denial::Expired),
        }
    }
    if entry.class == PeerClass::Unknown {
        return Err(Denial::UnknownClass);
    }
    if operation == PeerOperation::Relay {
        if entry.class != PeerClass::FullyTrusted {
            return Err(Denial::ClassForbids);
        }
        if !entry.relay_granted {
            return Err(Denial::RelayNotGranted);
        }
    } else if !class_allows(entry.class, operation) {
        return Err(Denial::ClassForbids);
    }
    if !entry.operations.contains(&operation) {
        return Err(Denial::NotConfigured);
    }
    Ok(())
}

/// The first enabled link kind that can carry an operation, from the
/// link plane alone, or `None` when every carrier is off.
#[must_use]
pub fn carrier(links: &ResolvedLinks, operation: PeerOperation) -> Option<LinkKind> {
    LinkKind::carriers(operation)
        .iter()
        .copied()
        .find(|kind| kind.enabled_in(links))
}

/// The composed decision for one operation with one peer. The two parts
/// come from different planes and are reported separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneDecision {
    /// The peer plane's verdict.
    pub authorization: Result<(), Denial>,
    /// The link kind that would carry the operation, or `None` when every
    /// carrier is off.
    pub carrier: Option<LinkKind>,
}

impl PlaneDecision {
    /// Whether the operation may proceed: authorized and carried.
    #[must_use]
    pub const fn allowed(&self) -> bool {
        self.authorization.is_ok() && self.carrier.is_some()
    }

    /// Whether the peer plane authorized the operation (independent of link availability).
    #[must_use]
    pub const fn is_authorized(&self) -> bool {
        self.authorization.is_ok()
    }

    /// Whether at least one enabled link kind can carry the operation.
    #[must_use]
    pub const fn has_carrier(&self) -> bool {
        self.carrier.is_some()
    }

    /// The peer-plane denial reason, if authorization failed.
    #[must_use]
    pub const fn denial(&self) -> Option<Denial> {
        match self.authorization {
            Ok(()) => None,
            Err(denial) => Some(denial),
        }
    }

    /// Whether the peer is authorized but blocked solely because every carrying link is off.
    #[must_use]
    pub const fn is_transport_blocked(&self) -> bool {
        self.authorization.is_ok() && self.carrier.is_none()
    }
}

impl ResolvedConfig {
    /// Decide an operation with a peer at `now_unix` (seconds since the
    /// Unix epoch): the peer plane authorizes, the link plane carries.
    /// Storage, tiers, namespaces and the mode are not consulted.
    #[must_use]
    pub fn decide(&self, peer_id: &str, operation: PeerOperation, now_unix: i64) -> PlaneDecision {
        self.decide_nanos(peer_id, operation, i128::from(now_unix) * 1_000_000_000)
    }

    /// Decide an operation at signed nanoseconds since the Unix epoch.
    /// Like [`Self::decide`], this keeps peer authorization separate from
    /// the carrying link, but permits sub-second evaluation instants.
    #[must_use]
    pub fn decide_nanos(
        &self,
        peer_id: &str,
        operation: PeerOperation,
        now_unix_nanos: i128,
    ) -> PlaneDecision {
        PlaneDecision {
            authorization: authorize_nanos(&self.peers, peer_id, operation, now_unix_nanos),
            carrier: carrier(&self.links, operation),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn trusted_peer(valid_from: Option<&str>, expires_at: Option<&str>) -> PeerEntry {
        PeerEntry {
            peer_id: "peer-a".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: vec![PeerOperation::SyncSend],
            relay_granted: false,
            scope: None,
            policy_version: 1,
            valid_from: valid_from.map(str::to_owned),
            expires_at: expires_at.map(str::to_owned),
            timeout_ms: None,
            priority: None,
            overrides: std::collections::BTreeMap::new(),
        }
    }

    #[test]
    fn authorize_nanos_fails_closed_on_malformed_valid_from() {
        let peers = [trusted_peer(Some("not-an-rfc3339-timestamp"), None)];
        let res = authorize(&peers, "peer-a", PeerOperation::SyncSend, 1_700_000_000);
        assert_eq!(res, Err(Denial::NotYetValid));
    }

    #[test]
    fn authorize_nanos_fails_closed_on_malformed_expires_at() {
        let peers = [trusted_peer(None, Some("2099-99-99T00:00:00Z"))];
        let res = authorize(&peers, "peer-a", PeerOperation::SyncSend, 1_700_000_000);
        assert_eq!(res, Err(Denial::Expired));
    }

    #[test]
    fn authorize_nanos_allows_valid_window_and_enforces_boundaries() {
        let peers = [trusted_peer(
            Some("2025-01-01T00:00:00Z"),
            Some("2025-01-02T00:00:00Z"),
        )];
        let start: i64 = 1_735_689_600;
        let end: i64 = 1_735_776_000;
        assert_eq!(
            authorize(&peers, "peer-a", PeerOperation::SyncSend, start - 1),
            Err(Denial::NotYetValid)
        );
        assert_eq!(
            authorize(&peers, "peer-a", PeerOperation::SyncSend, start),
            Ok(())
        );
        assert_eq!(
            authorize(&peers, "peer-a", PeerOperation::SyncSend, end),
            Err(Denial::Expired)
        );
    }

    #[test]
    fn plane_decision_helpers_report_both_planes_independently() {
        let allowed = PlaneDecision {
            authorization: Ok(()),
            carrier: Some(LinkKind::Sync),
        };
        assert!(allowed.allowed());
        assert!(allowed.is_authorized());
        assert!(allowed.has_carrier());
        assert_eq!(allowed.denial(), None);

        let no_link = PlaneDecision {
            authorization: Ok(()),
            carrier: None,
        };
        assert!(!no_link.allowed());
        assert!(no_link.is_authorized());
        assert!(!no_link.has_carrier());
        assert_eq!(no_link.denial(), None);

        let denied = PlaneDecision {
            authorization: Err(Denial::Expired),
            carrier: Some(LinkKind::Sync),
        };
        assert!(!denied.allowed());
        assert!(!denied.is_authorized());
        assert!(denied.has_carrier());
        assert_eq!(denied.denial(), Some(Denial::Expired));
    }

    #[test]
    fn plane_section_roundtrips_all_planes() {
        for plane in Plane::ALL {
            assert_eq!(Plane::of_section(plane.section()), Some(plane));
        }
        assert_eq!(Plane::of_section("identity"), None);
    }

    #[test]
    fn denial_classification_distinguishes_temporal_and_unknown() {
        assert!(Denial::NotYetValid.is_temporal());
        assert!(Denial::Expired.is_temporal());
        assert!(!Denial::UnknownPeer.is_temporal());
        assert!(Denial::UnknownPeer.is_unknown());
        assert!(Denial::UnknownClass.is_unknown());
        assert!(!Denial::RelayNotGranted.is_unknown());
    }

    #[test]
    fn plane_decision_separates_authorization_from_transport() {
        let ok = PlaneDecision {
            authorization: Ok(()),
            carrier: Some(LinkKind::Sync),
        };
        assert!(ok.allowed() && ok.is_authorized() && ok.has_carrier());
        assert_eq!(ok.denial(), None);
        assert!(!ok.is_transport_blocked());

        let blocked = PlaneDecision {
            authorization: Ok(()),
            carrier: None,
        };
        assert!(!blocked.allowed() && blocked.is_authorized() && !blocked.has_carrier());
        assert!(blocked.is_transport_blocked());

        let denied = PlaneDecision {
            authorization: Err(Denial::Expired),
            carrier: Some(LinkKind::Query),
        };
        assert!(!denied.allowed() && !denied.is_authorized() && denied.has_carrier());
        assert_eq!(denied.denial(), Some(Denial::Expired));
        assert!(!denied.is_transport_blocked());
    }
}
