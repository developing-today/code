//! Web shell content-type mapping, UTF-8 binary detection, and editable/toolbar
//! capability matrix parity tests for `id-web` (Refs #4409, Refs #3447).
//!
//! Adaptation (fix10 merge-up to current origin/main): `get_content_type` and
//! `is_valid_utf8` are no longer reachable from integration tests —
//! `content_mode` is a private module on current main and the crate-root
//! re-export covers only `ContentMode`, `MediaType`, `detect_mode` and
//! `detect_mode_with_content`. The MIME-string and direct UTF-8 assertions
//! are therefore dropped; the UTF-8 contract is retained behaviourally
//! through `detect_mode_with_content` (unknown extension: valid UTF-8 ->
//! Raw, invalid UTF-8 -> Binary), and the extension-mapping contract is
//! retained through `detect_mode`'s mode/media classification.

use id_web::{ContentMode, MediaType, detect_mode, detect_mode_with_content};

#[test]
fn content_type_and_mode_detection_cover_text_code_and_media_extensions() {
    // Code/config extensions (incl. html/css/json) classify as Raw on
    // current main; media and prose extensions keep dedicated modes.
    assert_eq!(detect_mode("index.html"), ContentMode::Raw);
    assert_eq!(detect_mode("style.css"), ContentMode::Raw);
    assert_eq!(detect_mode("data.json"), ContentMode::Raw);
    assert_eq!(MediaType::Image.mime_prefix(), "image");
    assert_eq!(MediaType::Pdf.mime_prefix(), "application/pdf");

    assert_eq!(detect_mode("doc.md"), ContentMode::Markdown);
    assert_eq!(detect_mode("readme.txt"), ContentMode::Plain);
    assert_eq!(
        detect_mode("diagram.svg"),
        ContentMode::Media(MediaType::Image)
    );
    assert_eq!(
        detect_mode("manual.pdf"),
        ContentMode::Media(MediaType::Pdf)
    );
    assert_eq!(
        detect_mode("photo.png"),
        ContentMode::Media(MediaType::Image)
    );
}

#[test]
fn utf8_validation_and_unknown_extension_fallback_match_web_shell_contract() {
    assert_eq!(
        detect_mode_with_content("artifact.binx", b"pure utf-8 roc source"),
        ContentMode::Raw
    );
    assert_eq!(
        detect_mode_with_content("artifact.binx", &[0xFF, 0xFE, 0x00, 0x80]),
        ContentMode::Binary
    );
    assert_eq!(
        detect_mode_with_content("artifact.binx", b"plain utf-8 text"),
        ContentMode::Raw
    );
    assert_eq!(
        detect_mode_with_content("artifact.binx", &[0x80, 0x81, 0xFF]),
        ContentMode::Binary
    );

    assert!(ContentMode::Markdown.is_editable());
    assert!(ContentMode::Markdown.has_toolbar());
    assert!(ContentMode::Plain.is_editable());
    assert!(!ContentMode::Binary.is_editable());
    assert!(!ContentMode::Binary.has_toolbar());
}
