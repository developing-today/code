#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_tui_shell::render::{
    CHAT_TITLE, DOCUMENT_TITLE, Focus, INPUT_TITLE, PROMPT, Prompt, SELECTOR_TITLE, areas,
};
use ratatui::layout::Rect;

#[test]
fn render_titles_and_default_prompt_focus_are_stable() {
    assert_eq!(SELECTOR_TITLE, " Rooms ");
    assert_eq!(DOCUMENT_TITLE, " Document ");
    assert_eq!(CHAT_TITLE, " Chat ");
    assert_eq!(INPUT_TITLE, " Say ");
    assert_eq!(PROMPT, "> ");

    let prompt = Prompt::default();
    assert_eq!(prompt.focus, Focus::Chat);
    assert!(prompt.text.is_empty());
    assert!(prompt.status.is_none());
}

#[test]
fn areas_partitions_viewport_into_four_regions() {
    let viewport = Rect::new(0, 0, 120, 40);
    let layout = areas(viewport);

    assert_eq!(layout.input.height, 3);
    assert_eq!(layout.input.width, viewport.width);
    assert_eq!(
        layout.selector.width + layout.document.width,
        viewport.width
    );
    assert_eq!(
        layout.document.height + layout.chat.height + layout.input.height,
        viewport.height
    );
}
