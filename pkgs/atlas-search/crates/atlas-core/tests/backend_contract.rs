//! Contract tests for `atlas_core::backend`.

use atlas_core::backend::MESSAGE_CHUNKS_WINDOW;

#[test]
fn message_chunks_window_is_positive_one_million() {
    assert_eq!(MESSAGE_CHUNKS_WINDOW, 1_000_000);
}
