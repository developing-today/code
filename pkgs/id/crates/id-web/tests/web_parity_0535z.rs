//! Integration tests for id-web content mode detection and UTF-8 parity (Refs #4409).

use id_web::{ContentMode, MediaType, detect_mode, detect_mode_with_content};

#[test]
fn content_mode_metadata_invariants_across_all_variants() {
    assert_eq!(ContentMode::Rich.as_str(), "rich");
    assert!(ContentMode::Rich.is_editable());
    assert!(ContentMode::Rich.has_toolbar());

    assert_eq!(ContentMode::Markdown.as_str(), "markdown");
    assert!(ContentMode::Markdown.is_editable());
    assert!(ContentMode::Markdown.has_toolbar());

    assert_eq!(ContentMode::Plain.as_str(), "plain");
    assert!(ContentMode::Plain.is_editable());
    assert!(!ContentMode::Plain.has_toolbar());

    assert_eq!(ContentMode::Raw.as_str(), "raw");
    assert!(ContentMode::Raw.is_editable());
    assert!(!ContentMode::Raw.has_toolbar());

    assert_eq!(ContentMode::Binary.as_str(), "binary");
    assert!(!ContentMode::Binary.is_editable());
    assert!(!ContentMode::Binary.has_toolbar());

    let media_cases = [
        (MediaType::Image, "image/"),
        (MediaType::Video, "video/"),
        (MediaType::Audio, "audio/"),
        (MediaType::Pdf, "application/pdf"),
    ];
    for (media, expected_prefix) in media_cases {
        assert_eq!(media.mime_prefix(), expected_prefix);
        let mode = ContentMode::Media(media);
        assert_eq!(mode.as_str(), "media");
        assert!(!mode.is_editable());
        assert!(!mode.has_toolbar());
    }
}

#[test]
fn detect_mode_handles_compound_prosemirror_case_and_paths() {
    assert_eq!(detect_mode("notes.pm.json"), ContentMode::Rich);
    assert_eq!(detect_mode("nested/path/Doc.PM.JSON"), ContentMode::Rich);
    assert_eq!(detect_mode("config.json"), ContentMode::Raw);
    assert_eq!(detect_mode("src/main.rs"), ContentMode::Raw);
    assert_eq!(detect_mode("README"), ContentMode::Raw);
    assert_eq!(detect_mode("docs/guide.md"), ContentMode::Markdown);
    assert_eq!(detect_mode("CHANGELOG.MARKDOWN"), ContentMode::Markdown);
    assert_eq!(detect_mode("todo.txt"), ContentMode::Plain);
    assert_eq!(
        detect_mode("photo.webp"),
        ContentMode::Media(MediaType::Image)
    );
    assert_eq!(
        detect_mode("clip.webm"),
        ContentMode::Media(MediaType::Video)
    );
    assert_eq!(
        detect_mode("track.flac"),
        ContentMode::Media(MediaType::Audio)
    );
    assert_eq!(
        detect_mode("manual.pdf"),
        ContentMode::Media(MediaType::Pdf)
    );
}

#[test]
fn detect_mode_with_content_falls_back_to_binary_for_invalid_utf8() {
    let valid_utf8 = b"hello world
";
    let invalid_utf8: &[u8] = &[0xff, 0xfe, 0x80, 0x00];

    assert_eq!(
        detect_mode_with_content("notes.txt", valid_utf8),
        ContentMode::Plain
    );
    assert_eq!(
        detect_mode_with_content("notes.txt", invalid_utf8),
        ContentMode::Binary
    );
    assert_eq!(
        detect_mode_with_content("doc.pm.json", invalid_utf8),
        ContentMode::Binary
    );
    assert_eq!(
        detect_mode_with_content("unknown_blob", invalid_utf8),
        ContentMode::Binary
    );
    assert_eq!(
        detect_mode_with_content("photo.png", invalid_utf8),
        ContentMode::Media(MediaType::Image)
    );
    assert_eq!(
        detect_mode_with_content("manual.pdf", invalid_utf8),
        ContentMode::Media(MediaType::Pdf)
    );
}
