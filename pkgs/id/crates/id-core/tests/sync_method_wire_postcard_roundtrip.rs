//! Integration oracle verifying that `sync_method::Request` and `Answer`
//! round-trip cleanly through `postcard`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{Answer, Request, SyncMethod};
use p2panda_core::Hash;

#[test]
fn request_and_answer_variants_round_trip_through_postcard() {
    for method in [SyncMethod::Log, SyncMethod::Range] {
        let req = Request {
            topic: Hash::digest([0xab_u8; 4]),
            method,
        };
        let bytes = postcard::to_allocvec(&req).expect("encode Request");
        let decoded: Request = postcard::from_bytes(&bytes).expect("decode Request");
        assert_eq!(decoded, req);
    }

    for ans in [
        Answer::Agree(SyncMethod::Log),
        Answer::Agree(SyncMethod::Range),
        Answer::Refuse,
    ] {
        let bytes = postcard::to_allocvec(&ans).expect("encode Answer");
        let decoded: Answer = postcard::from_bytes(&bytes).expect("decode Answer");
        assert_eq!(decoded, ans);
    }
}
