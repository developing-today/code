#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{WorldSurface, parse_surface};

#[test]
fn parse_surface_handles_plain_text_valid_text_json_and_duplicate_keys() {
    assert_eq!(parse_surface("just plain text").unwrap(), None);

    let valid = r#"{"kind":"text","version":1,"width":40,"lines":["hello","world"]}"#;
    let parsed = parse_surface(valid).unwrap().unwrap();
    match parsed {
        WorldSurface::Text(t) => {
            assert_eq!(t.version, 1);
            assert_eq!(t.width, 40);
            assert_eq!(t.lines, vec!["hello", "world"]);
        }
        other => panic!("expected Text surface, got {other:?}"),
    }

    let dup_key = r#"{"kind":"text","version":99,"version":1,"width":40,"lines":["hi"]}"#;
    assert!(parse_surface(dup_key).is_err());
}
