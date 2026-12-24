#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::encryption::SCHEME_V1;
use id_groups::encryption::ordering::{MAX_PARENTS, Orderer};
use p2panda_core::SigningKey;
use p2panda_encryption::data_scheme::ControlMessage;
use p2panda_encryption::traits::{GroupMessage, Ordering};

#[test]
fn orderer_gates_delivery_until_welcome_and_drains_causal_waiters() {
    assert_eq!(MAX_PARENTS, 32);

    let alice = SigningKey::from_bytes(&[1u8; 32]).verifying_key();
    let bob = SigningKey::from_bytes(&[2u8; 32]).verifying_key();

    let sender = Orderer::init(alice, SCHEME_V1);
    assert_eq!(sender.parent_count(), 0);
    let (sender, m1) = Orderer::next_control_message(
        sender,
        &ControlMessage::Create {
            initial_members: vec![alice, bob],
        },
        &[],
    )
    .expect("m1");
    assert_eq!(m1.scheme(), SCHEME_V1);
    assert!(m1.parents().is_empty());

    let (_sender, m2) =
        Orderer::next_control_message(sender, &ControlMessage::Update, &[]).expect("m2");
    assert_eq!(m2.parents(), &[m1.id()]);

    let recv = Orderer::init(bob, SCHEME_V1);
    let recv = Orderer::queue(recv, &m2).expect("queue m2");
    assert_eq!(recv.waiting(), vec![(m2.id(), vec![m1.id()])]);

    let (recv, nothing) = Orderer::next_ready_message(recv).expect("pre-welcome");
    assert!(nothing.is_none());

    let recv = Orderer::queue(recv, &m1).expect("queue m1");
    assert!(recv.waiting().is_empty());
    let recv = Orderer::set_welcome(recv, &m1).expect("set_welcome");

    let (recv, first) = Orderer::next_ready_message(recv).expect("first");
    assert_eq!(first.expect("m1").id(), m1.id());
    let (_recv, second) = Orderer::next_ready_message(recv).expect("second");
    assert_eq!(second.expect("m2").id(), m2.id());
}
