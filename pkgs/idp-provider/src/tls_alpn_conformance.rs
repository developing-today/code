//! TLS ALPN negotiation conformance model (issue #25382,
//! RFC 7301).
//!
//! Oracles: when the client's ALPN offer and the server's
//! supported list do not overlap, the server MUST abort the
//! handshake with a fatal `no_application_protocol` alert
//! (120) — silently continuing without ALPN, or picking a
//! protocol the client never offered, are both conformance
//! failures. Selection follows the *server's* preference
//! order among the protocols the client offered. After the
//! handshake, the application handler is bound strictly by
//! the protocol named in the ServerHello: dispatching from
//! payload sniffing can route a connection to a handler for
//! a protocol that was never negotiated.

/// The TLS alert code for `no_application_protocol`.
pub const ALERT_NO_APPLICATION_PROTOCOL: u8 = 120;

/// The conformance rules, one per acceptance criterion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlpnRule {
    /// The offer and the supported list are disjoint, yet
    /// the handshake completed (no fatal alert 120).
    DisjointOfferAccepted,
    /// The selected protocol is not in the client's offer —
    /// the server imposed a protocol never negotiated.
    ProtocolNotOffered,
    /// The selected protocol is mutual but is not the
    /// server's most-preferred mutual protocol.
    PreferenceOrderViolation,
    /// A fatal alert other than 120 (or a non-fatal alert)
    /// was used for a disjoint offer.
    WrongAlertOnDisjoint,
    /// The handler that served the connection is not the
    /// handler bound to the negotiated protocol.
    HandlerMismatch,
}

/// The application handler a negotiated protocol binds to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Handler {
    Http2,
    Http11,
    Unknown,
}

/// The handler bound to a protocol identifier. Only the
/// negotiated value decides; payload bytes never do.
pub fn handler_for(protocol: &str) -> Handler {
    match protocol {
        "h2" => Handler::Http2,
        "http/1.1" => Handler::Http11,
        _ => Handler::Unknown,
    }
}

/// Server-side selection per RFC 7301 §3.1: the server's
/// most-preferred protocol that the client also offered.
/// `Err(ALERT_NO_APPLICATION_PROTOCOL)` when the lists are
/// disjoint (including an empty client offer).
pub fn select_protocol(server_preference: &[&str], client_offer: &[&str]) -> Result<String, u8> {
    for wanted in server_preference {
        if client_offer.iter().any(|offered| offered == wanted) {
            return Ok((*wanted).to_string());
        }
    }
    Err(ALERT_NO_APPLICATION_PROTOCOL)
}

/// One completed (or aborted) handshake, as observed by a
/// conformance probe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedSession {
    /// The protocol named in the ServerHello, if the
    /// handshake completed with ALPN.
    pub selected: Option<String>,
    /// The alert code that aborted the handshake, if any.
    pub alert: Option<u8>,
    /// Whether that alert was fatal.
    pub alert_fatal: bool,
    /// The handler that actually served the connection, if
    /// the handshake completed.
    pub handler: Option<Handler>,
}

/// One conformance violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AlpnFinding {
    pub rule: AlpnRule,
    pub detail: String,
}

fn finding(rule: AlpnRule, detail: String) -> AlpnFinding {
    AlpnFinding { rule, detail }
}

/// Audit one observed session against the negotiation
/// oracle. A correct session yields no findings.
pub fn audit_session(
    server_preference: &[&str],
    client_offer: &[&str],
    session: &ObservedSession,
) -> Vec<AlpnFinding> {
    let mut out = Vec::new();
    match select_protocol(server_preference, client_offer) {
        Err(expected_alert) => {
            // Disjoint: only a fatal 120 is conformant.
            if session.selected.is_some() || session.handler.is_some() {
                out.push(finding(
                    AlpnRule::DisjointOfferAccepted,
                    "disjoint ALPN offer completed the handshake instead of aborting \
                     with fatal no_application_protocol (120)"
                        .to_string(),
                ));
            } else if session.alert != Some(expected_alert) || !session.alert_fatal {
                out.push(finding(
                    AlpnRule::WrongAlertOnDisjoint,
                    format!(
                        "disjoint ALPN offer aborted with alert {:?} (fatal={}), expected \
                         fatal {}",
                        session.alert, session.alert_fatal, expected_alert
                    ),
                ));
            }
        }
        Ok(expected) => {
            match &session.selected {
                None => {
                    out.push(finding(
                        AlpnRule::PreferenceOrderViolation,
                        format!(
                            "mutual protocol {expected:?} exists but the ServerHello \
                             named no protocol"
                        ),
                    ));
                }
                Some(selected) if !client_offer.iter().any(|o| o == selected) => {
                    out.push(finding(
                        AlpnRule::ProtocolNotOffered,
                        format!(
                            "server selected {selected:?}, which the client never offered"
                        ),
                    ));
                }
                Some(selected) if *selected != expected => {
                    out.push(finding(
                        AlpnRule::PreferenceOrderViolation,
                        format!(
                            "server selected {selected:?}; its own preference order \
                             requires {expected:?} first"
                        ),
                    ));
                }
                Some(_) => {}
            }
            if let (Some(selected), Some(handler)) = (&session.selected, session.handler) {
                let bound = handler_for(selected);
                if handler != bound {
                    out.push(finding(
                        AlpnRule::HandlerMismatch,
                        format!(
                            "connection for negotiated {selected:?} was served by \
                             {handler:?}; the negotiated protocol binds {bound:?}"
                        ),
                    ));
                }
            }
        }
    }
    out
}
