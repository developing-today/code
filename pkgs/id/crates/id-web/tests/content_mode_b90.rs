#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_web::{ContentMode, MediaType, detect_mode, detect_mode_with_content};

#[test]
fn detect_mode_classifies_markdown_media_and_plain_extensions() {
    assert_eq!(detect_mode("README.md"), ContentMode::Markdown);
    assert_eq!(detect_mode("notes.txt"), ContentMode::Plain);
    assert_eq!(
        detect_mode("photo.png"),
        ContentMode::Media(MediaType::Image)
    );
    assert_eq!(
        detect_mode("clip.mp4"),
        ContentMode::Media(MediaType::Video)
    );
    assert_eq!(
        detect_mode("track.mp3"),
        ContentMode::Media(MediaType::Audio)
    );
    assert_eq!(detect_mode("paper.pdf"), ContentMode::Media(MediaType::Pdf));
}

#[test]
fn detect_mode_with_content_falls_back_to_binary_for_non_utf8() {
    assert_eq!(
        detect_mode_with_content("data.unknown", b"hello utf8"),
        ContentMode::Raw
    );
    assert_eq!(
        detect_mode_with_content("data.unknown", &[0xFF, 0xFE, 0x00, 0x01]),
        ContentMode::Binary
    );
}

#[test]
fn content_mode_and_media_type_helpers_match_contract() {
    assert!(ContentMode::Markdown.is_editable());
    assert!(ContentMode::Markdown.has_toolbar());
    assert!(ContentMode::Plain.is_editable());
    assert!(!ContentMode::Binary.is_editable());
    assert!(!ContentMode::Media(MediaType::Image).is_editable());
    assert_eq!(ContentMode::Markdown.as_str(), "markdown");
    assert_eq!(MediaType::Image.mime_prefix(), "image");
    assert_eq!(MediaType::Pdf.mime_prefix(), "application/pdf");
}
