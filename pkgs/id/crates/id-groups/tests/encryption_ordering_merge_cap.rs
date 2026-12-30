#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::encryption::SCHEME_V1;
use id_groups::encryption::ordering::{MAX_PARENTS, Orderer, OrdererError};
use p2panda_core::SigningKey;
use p2panda_encryption::data_scheme::ControlMessage;
use p2panda_encryption::traits::Ordering;

#[test]
fn exceeding_max_parents_refuses_until_begin_merge_is_called() {
    let me = SigningKey::from_bytes(&[1u8; 32]).verifying_key();
    let mut recv = Orderer::init(me, SCHEME_V1);

    for idx in 0..=(MAX_PARENTS as u8) {
        let peer = SigningKey::from_bytes(&[idx.wrapping_add(10); 32]).verifying_key();
        let peer_state = Orderer::init(peer, SCHEME_V1);
        let (_, msg) =
            Orderer::next_control_message(peer_state, &ControlMessage::Update, &[]).expect("msg");
        if idx == 0 {
            recv = Orderer::set_welcome(recv, &msg).expect("welcome");
        }
        recv = Orderer::queue(recv, &msg).expect("queue");
        let (next_recv, delivered) = Orderer::next_ready_message(recv).expect("deliver");
        assert!(delivered.is_some());
        recv = next_recv;
    }

    assert_eq!(recv.parent_count(), MAX_PARENTS + 1);
    let err = Orderer::next_control_message(recv.clone(), &ControlMessage::Update, &[])
        .expect_err("must refuse over MAX_PARENTS");
    assert!(matches!(
        err,
        OrdererError::TooManyParents { count, cap } if count == MAX_PARENTS + 1 && cap == MAX_PARENTS
    ));

    recv.begin_merge();
    let (after_merge, merged) =
        Orderer::next_control_message(recv, &ControlMessage::Update, &[]).expect("merge succeeds");
    assert_eq!(merged.parents().len(), MAX_PARENTS);
    assert!(merged.direct_schemes().is_empty());
    assert!(after_merge.parent_count() <= MAX_PARENTS);
}
