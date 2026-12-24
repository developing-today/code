#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::events::{
    NativeEvent, native_event_frame, resize_dimensions, resize_frame_for_window,
};
use id_native_shell::{MAX_RESIZE_HEIGHT, MAX_RESIZE_WIDTH};

#[test]
fn resize_dimensions_clamps_to_contract_bounds() {
    assert_eq!(resize_dimensions(800, 600, 0, 0), (1, 1));
    assert_eq!(
        resize_dimensions(999_999, 999_999, 1, 1),
        (MAX_RESIZE_WIDTH, MAX_RESIZE_HEIGHT)
    );
    assert_eq!(resize_dimensions(800, 480, 10, 20), (80, 24));
    assert!(resize_frame_for_window(800, 480, 10, 20).is_ok());
}

#[test]
fn native_event_frame_encodes_all_variants() {
    let key = native_event_frame(&NativeEvent::KeyInput(b"a".to_vec())).unwrap();
    assert_eq!(key["type"], "input");

    let paste = native_event_frame(&NativeEvent::Paste("hello".to_owned())).unwrap();
    assert_eq!(paste["type"], "paste");

    let resize = native_event_frame(&NativeEvent::Resize {
        width: 80,
        height: 24,
    })
    .unwrap();
    assert_eq!(resize["type"], "resize");

    let chat = native_event_frame(&NativeEvent::Chat("hi".to_owned())).unwrap();
    assert_eq!(chat["type"], "chat");
}
