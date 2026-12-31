#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::screen_codec::{decode_patch, encode_patch};
use id_core::world_presentation::{CellRun, ScreenCell, ScreenPatch, StyleToken};

#[test]
fn screen_patch_empty_and_populated_roundtrip() {
    let empty = ScreenPatch {
        version: 1,
        width: 80,
        height: 24,
        runs: Vec::new(),
    };
    let enc_empty = encode_patch(&empty).unwrap();
    assert_eq!(decode_patch(&enc_empty).unwrap(), empty);

    let populated = ScreenPatch {
        version: 1,
        width: 40,
        height: 10,
        runs: vec![CellRun {
            start: 0,
            cells: vec![
                ScreenCell {
                    symbol: "Ω".to_owned(),
                    fg: 7,
                    bg: 0,
                    bold: true,
                    italic: false,
                    strike: false,
                    dim: false,
                    opacity: None,
                    columns: 1,
                    token: Some(StyleToken::Heading),
                },
                ScreenCell {
                    symbol: "水".to_owned(),
                    fg: 2,
                    bg: 0,
                    bold: false,
                    italic: false,
                    strike: false,
                    dim: false,
                    opacity: None,
                    columns: 2,
                    token: Some(StyleToken::Link),
                },
            ],
        }],
    };
    let enc = encode_patch(&populated).unwrap();
    assert_eq!(decode_patch(&enc).unwrap(), populated);
}
