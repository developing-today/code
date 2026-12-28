//! Web shell content-type mapping, UTF-8 binary detection, and editable/toolbar
//! capability matrix parity tests for `id-web` (Refs #4409, Refs #3447).

use id_web::{
    ContentMode, MediaType, detect_mode, detect_mode_with_content, get_content_type, is_valid_utf8,
};

#[test]
fn content_type_and_mode_detection_cover_text_code_and_media_extensions() {
    assert!(get_content_type("index.html").contains("text/html"));
    assert!(get_content_type("style.css").contains("text/css"));
    assert!(get_content_type("data.json").contains("application/json"));
    assert!(get_content_type("photo.png").contains("image/png"));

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
}

#[test]
fn utf8_validation_and_unknown_extension_fallback_match_web_shell_contract() {
    assert!(is_valid_utf8(b"pure utf-8 roc source"));
    assert!(!is_valid_utf8(&[0xFF, 0xFE, 0x00, 0x80]));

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
