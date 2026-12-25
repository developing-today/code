#![cfg(feature = "client")]

use fleet_queue::broker_tls::{BrokerTlsClient, BrokerTlsLeg};

#[test]
fn broker_tls_leg_display_names_are_distinct_and_non_empty() {
    let q = BrokerTlsLeg::QueueBroker.display();
    let s = BrokerTlsLeg::SecretsBroker.display();
    assert!(!q.is_empty());
    assert!(!s.is_empty());
    assert_ne!(q, s);
}

#[test]
fn plain_and_break_glass_clients_carry_no_trust_bundle_version() {
    assert_eq!(BrokerTlsClient::Plain.bundle_version(), None);
    assert_eq!(BrokerTlsClient::break_glass().bundle_version(), None);
    assert_eq!(
        BrokerTlsClient::break_glass_for(BrokerTlsLeg::SecretsBroker).bundle_version(),
        None
    );
}
