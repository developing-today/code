#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::qr::decode_svg;

#[test]
fn decode_svg_rejects_malformed_svg_variants() {
    let cases = [
        "",
        "<svg></svg>",
        "<svg viewBox=\"0 0 abc 29\"><path d=\"\"/></svg>",
        "<svg viewBox=\"0 0 8 8\"><path transform=\"translate(4 4)\" d=\"\"/></svg>",
        "<svg viewBox=\"0 0 29 29\"><path transform=\"translate(bad 4)\" d=\"\"/></svg>",
        "<svg viewBox=\"0 0 29 29\"><rect/></svg>",
        "<svg viewBox=\"0 0 29 29\"><path transform=\"translate(4 4)\" d=\"Mbad\"/></svg>",
        "<svg viewBox=\"0 0 29 29\"><path transform=\"translate(4 4)\" d=\"M99 0h1v1h-1z\"/></svg>",
        "<svg viewBox=\"0 0 29 29\"><path transform=\"translate(4 4)\" d=\"\"/></svg>",
    ];
    for svg in cases {
        assert!(decode_svg(svg).is_err(), "{svg:?} should fail decode_svg");
    }
}
