#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use id_worlds::input_framing::{
    AssemblyError, IncompleteReason, InputAssembler, Limits, ReplyDisposition, ReplyFilter,
};

struct ConsumeEscapes;
impl ReplyFilter for ConsumeEscapes {
    fn classify(&mut self, token: &[u8]) -> ReplyDisposition {
        if token.starts_with(b"\x1b") {
            ReplyDisposition::Consume
        } else {
            ReplyDisposition::Forward
        }
    }
}

#[test]
fn assembles_split_tokens_and_filters_terminal_replies() {
    let now = Instant::now();
    let mut asm = InputAssembler::new(Limits::new(64, Duration::from_secs(2)));
    assert!(asm.is_empty());

    let tokens = asm.push(b"hi", now).unwrap();
    assert_eq!(tokens, vec![b"h".to_vec(), b"i".to_vec()]);

    // Split an escape sequence across two pushes.
    assert!(asm.push(b"\x1b[", now).unwrap().is_empty());
    assert_eq!(asm.pending_len(), 2);
    let mut filter = ConsumeEscapes;
    let forwarded = asm.push_filtered(b"Ax", now, &mut filter).unwrap();
    assert_eq!(forwarded, vec![b"x".to_vec()]);
    assert!(asm.is_empty());
}

#[test]
fn enforces_deadline_eof_and_queue_loss() {
    let t0 = Instant::now();
    let mut asm = InputAssembler::new(Limits::new(32, Duration::from_millis(50)));
    assert!(asm.push(b"\x1b[", t0).unwrap().is_empty());

    let deadline_err = asm
        .check_deadline(t0 + Duration::from_millis(100))
        .unwrap_err();
    assert!(matches!(
        deadline_err,
        AssemblyError::IncompleteToken {
            reason: IncompleteReason::Deadline,
            ..
        }
    ));

    assert!(asm.push(b"\x1b[", t0).unwrap().is_empty());
    let eof_err = asm.finish().unwrap_err();
    assert!(matches!(
        eof_err,
        AssemblyError::IncompleteToken {
            reason: IncompleteReason::Eof,
            ..
        }
    ));

    assert!(matches!(asm.queue_lost(), AssemblyError::QueueLoss));
}
