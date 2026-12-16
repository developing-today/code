use idp_provider::tls_alpn_conformance::{
    ALERT_NO_APPLICATION_PROTOCOL, AlpnRule, Handler, ObservedSession, audit_session, handler_for,
    select_protocol,
};

fn rules(findings: &[idp_provider::tls_alpn_conformance::AlpnFinding]) -> Vec<AlpnRule> {
    findings.iter().map(|f| f.rule).collect()
}

fn session(
    selected: Option<&str>,
    alert: Option<u8>,
    alert_fatal: bool,
    handler: Option<Handler>,
) -> ObservedSession {
    ObservedSession {
        selected: selected.map(|s| s.to_string()),
        alert,
        alert_fatal,
        handler,
    }
}

#[test]
fn server_preference_wins_over_client_order() {
    // Client offers http/1.1 first; the server prefers h2 and
    // both are mutual, so h2 is selected (RFC 7301 §3.1).
    let picked = select_protocol(&["h2", "http/1.1"], &["http/1.1", "h2"]);
    assert_eq!(picked.as_deref(), Ok("h2"));
}

#[test]
fn disjoint_offer_aborts_with_alert_120() {
    assert_eq!(ALERT_NO_APPLICATION_PROTOCOL, 120);
    assert_eq!(
        select_protocol(&["h2"], &["spdy/3"]),
        Err(ALERT_NO_APPLICATION_PROTOCOL)
    );
    // An empty client offer is disjoint too.
    assert_eq!(
        select_protocol(&["h2", "http/1.1"], &[]),
        Err(ALERT_NO_APPLICATION_PROTOCOL)
    );
}

#[test]
fn conformant_sessions_are_quiet() {
    let ok = session(Some("h2"), None, false, Some(Handler::Http2));
    assert!(audit_session(&["h2", "http/1.1"], &["http/1.1", "h2"], &ok).is_empty());
    let aborted = session(None, Some(120), true, None);
    assert!(audit_session(&["h2"], &["spdy/3"], &aborted).is_empty());
}

#[test]
fn disjoint_offer_that_completes_is_flagged() {
    let s = session(Some("h2"), None, false, Some(Handler::Http2));
    assert_eq!(
        rules(&audit_session(&["h2"], &["spdy/3"], &s)),
        vec![AlpnRule::DisjointOfferAccepted]
    );
}

#[test]
fn wrong_or_nonfatal_alert_on_disjoint_is_flagged() {
    let wrong_code = session(None, Some(40), true, None);
    assert_eq!(
        rules(&audit_session(&["h2"], &["spdy/3"], &wrong_code)),
        vec![AlpnRule::WrongAlertOnDisjoint]
    );
    let non_fatal = session(None, Some(120), false, None);
    assert_eq!(
        rules(&audit_session(&["h2"], &["spdy/3"], &non_fatal)),
        vec![AlpnRule::WrongAlertOnDisjoint]
    );
}

#[test]
fn unoffered_and_out_of_order_selections_are_flagged() {
    let imposed = session(Some("h3"), None, false, Some(Handler::Unknown));
    assert_eq!(
        rules(&audit_session(
            &["h2", "http/1.1"],
            &["h2", "http/1.1"],
            &imposed
        )),
        vec![AlpnRule::ProtocolNotOffered]
    );
    let out_of_order = session(Some("http/1.1"), None, false, Some(Handler::Http11));
    assert_eq!(
        rules(&audit_session(
            &["h2", "http/1.1"],
            &["http/1.1", "h2"],
            &out_of_order
        )),
        vec![AlpnRule::PreferenceOrderViolation]
    );
    let none_selected = session(None, None, false, None);
    assert_eq!(
        rules(&audit_session(&["h2"], &["h2"], &none_selected)),
        vec![AlpnRule::PreferenceOrderViolation]
    );
}

#[test]
fn handler_must_match_the_negotiated_protocol() {
    // Payload sniffing routed an h2-negotiated connection to
    // the HTTP/1.1 handler: exactly the failure this binds.
    let sniffed = session(Some("h2"), None, false, Some(Handler::Http11));
    assert_eq!(
        rules(&audit_session(&["h2", "http/1.1"], &["h2"], &sniffed)),
        vec![AlpnRule::HandlerMismatch]
    );
    assert_eq!(handler_for("h2"), Handler::Http2);
    assert_eq!(handler_for("http/1.1"), Handler::Http11);
    assert_eq!(handler_for("mqtt"), Handler::Unknown);
}
