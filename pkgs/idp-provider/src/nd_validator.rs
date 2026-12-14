//! IPv6 / ICMPv6 Neighbor Discovery validation (RFC 4861, code#25266).
//!
//! Two oracles from RFC 4861 that a receiving node applies before it
//! lets a Neighbor Discovery message touch its neighbor cache:
//!
//! * **Hop Limit 255 (§6.1.1, §7.1.1, §8.1).** Every Router
//!   Solicitation, Router Advertisement, Neighbor Solicitation,
//!   Neighbor Advertisement, and Redirect MUST be received with an IP
//!   Hop Limit of 255. A packet that crossed a router has a smaller
//!   hop limit, so 255 proves the sender is on-link; anything else is
//!   discarded silently. This is the anti-spoofing core of ND — an
//!   off-link attacker cannot forge a Redirect or an advertisement.
//! * **Source-address shape (§6.1.1, §7.1.1, §7.1.2, §8.1).** The IP
//!   source must never be multicast. Advertisements and Redirects
//!   must come from a link-local address; solicitations may also use
//!   the unspecified address (Duplicate Address Detection probes and
//!   solicited-node requests from a not-yet-configured node).
//!
//! And the Neighbor Unreachability Detection state machine (§7.3.2,
//! §7.3.3) that decides whether a cached neighbor is still reachable:
//! `INCOMPLETE -> REACHABLE / STALE`, `REACHABLE -> STALE` when the
//! reachability window lapses, `STALE -> DELAY` on first use,
//! `DELAY -> PROBE` when no upper-layer confirmation arrives within
//! `DELAY_FIRST_PROBE_TIME`, and `PROBE ->` entry deleted when
//! `MAX_UNICAST_SOLICIT` probes go unanswered. Under a half-link
//! failure (frames leave, replies never return) the machine must walk
//! exactly `REACHABLE -> STALE -> DELAY -> PROBE -> deleted` — never
//! declare the neighbor reachable again on stale evidence.
//!
//! The module is a pure validator / state model: it parses nothing
//! off a wire, it judges caller-supplied packet facts and events.

/// The only Hop Limit an ND message may carry (RFC 4861 §6.1.1).
pub const ND_REQUIRED_HOP_LIMIT: u8 = 255;

/// `DELAY_FIRST_PROBE_TIME` (RFC 4861 §10): seconds in DELAY before
/// the entry moves to PROBE when no confirmation arrives.
pub const DELAY_FIRST_PROBE_TIME_SECS: u64 = 5;

/// `MAX_UNICAST_SOLICIT` (RFC 4861 §10): probes sent in PROBE before
/// the entry is deleted.
pub const MAX_UNICAST_SOLICIT: u8 = 3;

/// `MAX_MULTICAST_SOLICIT` (RFC 4861 §10): solicitations sent in
/// INCOMPLETE before resolution is declared failed.
pub const MAX_MULTICAST_SOLICIT: u8 = 3;

/// `RETRANS_TIMER` (RFC 4861 §10): milliseconds between solicitations.
pub const RETRANS_TIMER_MS: u64 = 1_000;

/// The five ICMPv6 Neighbor Discovery message kinds (RFC 4861 §3–§8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NdKind {
    RouterSolicitation,
    RouterAdvertisement,
    NeighborSolicitation,
    NeighborAdvertisement,
    Redirect,
}

impl NdKind {
    /// The ICMPv6 type number of the message.
    pub fn icmpv6_type(self) -> u8 {
        match self {
            NdKind::RouterSolicitation => 133,
            NdKind::RouterAdvertisement => 134,
            NdKind::NeighborSolicitation => 135,
            NdKind::NeighborAdvertisement => 136,
            NdKind::Redirect => 137,
        }
    }

    /// Whether the message is an advertisement-class message whose
    /// source RFC 4861 requires to be link-local (RA §6.1.1 via the
    /// router's link-local address, NA §7.1.1, Redirect §8.1).
    /// Solicitations may instead carry the unspecified address.
    pub fn requires_link_local_source(self) -> bool {
        matches!(
            self,
            NdKind::RouterAdvertisement | NdKind::NeighborAdvertisement | NdKind::Redirect
        )
    }
}

/// The shape of a packet's IP source address, as the validator sees
/// it. ND cares about the class, not the bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NdSource {
    /// `::` — legal only for solicitations (DAD, RFC 4861 §7.1.1).
    Unspecified,
    /// `fe80::/10`.
    LinkLocal,
    /// Any other unicast address.
    Global,
    /// A multicast address — never a legal source.
    Multicast,
}

/// The facts of one received ND packet that validation judges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NdPacket {
    pub kind: NdKind,
    pub hop_limit: u8,
    pub source: NdSource,
}

/// Why a packet was discarded. The packet is dropped in every case;
/// the variant exists so callers (and tests) can name the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NdRejection {
    /// Hop Limit was not exactly 255 (RFC 4861: "MUST be 255").
    HopLimitNot255 { got: u8 },
    /// The source address is multicast.
    MulticastSource,
    /// The unspecified address on a message that may not use it.
    UnspecifiedSource { kind: NdKind },
    /// An advertisement-class message from a non-link-local source.
    NonLinkLocalSource { kind: NdKind },
}

impl std::fmt::Display for NdRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NdRejection::HopLimitNot255 { got } => {
                write!(f, "hop limit {got} is not the required 255")
            }
            NdRejection::MulticastSource => write!(f, "source address is multicast"),
            NdRejection::UnspecifiedSource { kind } => {
                write!(f, "unspecified source address is not valid for {kind:?}")
            }
            NdRejection::NonLinkLocalSource { kind } => {
                write!(f, "{kind:?} source address is not link-local")
            }
        }
    }
}

impl std::error::Error for NdRejection {}

/// Validate one received ND packet against the RFC 4861 reception
/// rules modelled here. Hop Limit is judged first: it is the check
/// that proves the sender is on-link, so a packet failing it is
/// discarded without its other fields being trusted.
pub fn validate_nd_packet(packet: &NdPacket) -> Result<(), NdRejection> {
    if packet.hop_limit != ND_REQUIRED_HOP_LIMIT {
        return Err(NdRejection::HopLimitNot255 {
            got: packet.hop_limit,
        });
    }
    match packet.source {
        NdSource::Multicast => Err(NdRejection::MulticastSource),
        NdSource::Unspecified => {
            if packet.kind.requires_link_local_source() {
                Err(NdRejection::UnspecifiedSource { kind: packet.kind })
            } else {
                Ok(())
            }
        }
        NdSource::LinkLocal => Ok(()),
        NdSource::Global => {
            if packet.kind.requires_link_local_source() {
                Err(NdRejection::NonLinkLocalSource { kind: packet.kind })
            } else {
                Ok(())
            }
        }
    }
}

/// The NUD states of a neighbor cache entry (RFC 4861 §7.3.2), plus
/// `Deleted` for the terminal outcome the RFC expresses as removing
/// the entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NudState {
    Incomplete,
    Reachable,
    Stale,
    Delay,
    Probe,
    Deleted,
}

/// Events that drive the NUD state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NudEvent {
    /// Address resolution succeeded with a solicited confirmation
    /// (a Neighbor Advertisement with the Solicited flag set).
    ResolutionConfirmed,
    /// Address resolution succeeded without solicited confirmation
    /// (e.g. an unsolicited advertisement): the entry is usable but
    /// not confirmed reachable (§7.3.2: it becomes STALE).
    ResolutionUnconfirmed,
    /// Address resolution failed (multicast solicitations exhausted).
    ResolutionFailed,
    /// A positive reachability confirmation (upper-layer hint, or a
    /// solicited NA / RS / TCP progress per §7.3.3).
    ReachabilityConfirmation,
    /// The reachable window (`ReachableTime`) lapsed with no fresh
    /// confirmation.
    ReachableTimeExpired,
    /// A packet is being sent to the neighbor from a STALE entry:
    /// the entry enters DELAY (§7.3.3).
    PacketSent,
    /// `DELAY_FIRST_PROBE_TIME` elapsed in DELAY with no confirmation.
    DelayExpired,
    /// A unicast probe in PROBE was answered.
    ProbeAnswered,
    /// A unicast probe in PROBE went unanswered.
    ProbeUnanswered,
}

/// A transition the state machine does not allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTransition {
    pub state: NudState,
    pub event: NudEvent,
}

impl std::fmt::Display for InvalidTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "event {:?} is not valid in state {:?}",
            self.event, self.state
        )
    }
}

impl std::error::Error for InvalidTransition {}

/// One neighbor cache entry's NUD state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeighborEntry {
    state: NudState,
    probes_sent: u8,
}

impl Default for NeighborEntry {
    fn default() -> Self {
        Self::new()
    }
}

impl NeighborEntry {
    /// A fresh entry: resolution has not completed (INCOMPLETE).
    pub fn new() -> Self {
        NeighborEntry {
            state: NudState::Incomplete,
            probes_sent: 0,
        }
    }

    pub fn state(&self) -> NudState {
        self.state
    }

    /// Probes sent in the current PROBE visit (reset on every state
    /// change, so a later PROBE visit starts its budget fresh).
    pub fn probes_sent(&self) -> u8 {
        self.probes_sent
    }

    /// Whether NUD currently considers the neighbor reachable — true
    /// only in REACHABLE. STALE/DELAY/PROBE entries may still be
    /// *used* (packets flow, and that use is what drives the machine),
    /// but reachability is unconfirmed in all three.
    pub fn is_reachable(&self) -> bool {
        self.state == NudState::Reachable
    }

    fn enter(&mut self, state: NudState) {
        self.state = state;
        self.probes_sent = 0;
    }

    /// Apply one event. Returns the new state, or
    /// [`InvalidTransition`] when the event cannot occur in the
    /// current state (the entry is left unchanged in that case).
    pub fn on_event(&mut self, event: NudEvent) -> Result<NudState, InvalidTransition> {
        let invalid = InvalidTransition {
            state: self.state,
            event,
        };
        match (self.state, event) {
            (NudState::Incomplete, NudEvent::ResolutionConfirmed) => {
                self.enter(NudState::Reachable)
            }
            (NudState::Incomplete, NudEvent::ResolutionUnconfirmed) => {
                self.enter(NudState::Stale)
            }
            (NudState::Incomplete, NudEvent::ResolutionFailed) => self.enter(NudState::Deleted),
            (NudState::Reachable, NudEvent::ReachableTimeExpired) => self.enter(NudState::Stale),
            (NudState::Reachable, NudEvent::ReachabilityConfirmation) => {
                self.enter(NudState::Reachable)
            }
            (NudState::Stale, NudEvent::PacketSent) => self.enter(NudState::Delay),
            (NudState::Stale, NudEvent::ReachabilityConfirmation) => {
                self.enter(NudState::Reachable)
            }
            (NudState::Delay, NudEvent::ReachabilityConfirmation) => {
                self.enter(NudState::Reachable)
            }
            (NudState::Delay, NudEvent::DelayExpired) => self.enter(NudState::Probe),
            (NudState::Probe, NudEvent::ProbeAnswered) => self.enter(NudState::Reachable),
            (NudState::Probe, NudEvent::ReachabilityConfirmation) => {
                self.enter(NudState::Reachable)
            }
            (NudState::Probe, NudEvent::ProbeUnanswered) => {
                self.probes_sent += 1;
                if self.probes_sent >= MAX_UNICAST_SOLICIT {
                    self.enter(NudState::Deleted);
                }
            }
            _ => return Err(invalid),
        }
        Ok(self.state)
    }
}
