#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};

struct ConsumeCsiR;

impl ReplyFilter for ConsumeCsiR {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.ends_with(b"R") && token.starts_with(b"\x1b[") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

#[test]
fn assembler_reassembles_split_escape_and_filters_probe_replies() {
    let t0 = Instant::now();
    let mut asm = InputAssembler::new(Limits::new(64, Duration::from_secs(2)));
    assert!(asm.is_empty());

    let out1 = asm.push(b"a\x1b[1;", t0).unwrap();
    assert_eq!(out1, vec![b"a".to_vec()]);
    assert!(!asm.is_empty());

    let mut filter = ConsumeCsiR;
    let out2 = asm
        .push_filtered(b"5Rx", t0 + Duration::from_millis(50), &mut filter)
        .unwrap();
    assert_eq!(out2, vec![b"x".to_vec()]);
    assert!(asm.is_empty());

    // Incomplete token triggers deadline and finish errors
    let _ = asm.push(b"\x1b[", t0 + Duration::from_secs(1)).unwrap();
    assert!(asm.check_deadline(t0 + Duration::from_secs(5)).is_err());

    let _ = asm.push(b"\x1b[", t0 + Duration::from_secs(6)).unwrap();
    assert!(asm.finish().is_err());
}
