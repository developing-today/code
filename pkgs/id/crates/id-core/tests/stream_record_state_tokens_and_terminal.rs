#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::stream_record::{
    CHUNK_DOMAIN_PREFIX, STREAM_ADDRESS_TAG, STREAM_FORMAT_VERSION, StreamState,
    TERMINAL_DOMAIN_PREFIX, TerminalKind,
};

#[test]
fn stream_state_and_terminal_kind_tokens_roundtrip_and_classify_terminal() {
    assert_eq!(STREAM_FORMAT_VERSION, 1);
    assert_eq!(CHUNK_DOMAIN_PREFIX, b"id/stream-chunk/v1\0");
    assert_eq!(TERMINAL_DOMAIN_PREFIX, b"id/stream-terminal/v1\0");
    assert_eq!(STREAM_ADDRESS_TAG, b"id-stream");

    let states = [
        (StreamState::Open, "open", false),
        (StreamState::Paused, "paused", false),
        (StreamState::Finalizing, "finalizing", false),
        (StreamState::Completed, "completed", true),
        (StreamState::Aborted, "aborted", true),
        (StreamState::Expired, "expired", true),
    ];
    for (st, tok, term) in states {
        assert_eq!(st.token(), tok);
        assert_eq!(StreamState::from_token(tok), Some(st));
        assert_eq!(st.is_terminal(), term);
    }
    assert_eq!(StreamState::from_token("unknown"), None);

    let kinds = [
        (TerminalKind::Completed, "completed", StreamState::Completed),
        (TerminalKind::Aborted, "aborted", StreamState::Aborted),
        (TerminalKind::Expired, "expired", StreamState::Expired),
    ];
    for (k, tok, lands) in kinds {
        assert_eq!(k.token(), tok);
        assert_eq!(TerminalKind::from_token(tok), Some(k));
        assert_eq!(k.lands_in(), lands);
    }
    assert_eq!(TerminalKind::from_token("open"), None);
}
