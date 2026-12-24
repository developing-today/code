#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_line::{WorldLine, parse_line};

#[test]
fn parses_bare_and_argument_world_line_verbs() {
    assert_eq!(parse_line(""), None);
    assert_eq!(parse_line("/help"), Some(WorldLine::Help));
    assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
    assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
    assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
    assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
    assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));

    assert_eq!(
        parse_line("/records"),
        Some(WorldLine::Records { prefix: None })
    );
    assert_eq!(
        parse_line("/records program-publish/"),
        Some(WorldLine::Records {
            prefix: Some("program-publish/".to_owned())
        })
    );
    assert_eq!(
        parse_line("/document my file.txt"),
        Some(WorldLine::Document("my file.txt".to_owned()))
    );
    assert_eq!(
        parse_line("/logs 60"),
        Some(WorldLine::Logs { seconds: Some(60) })
    );
    assert_eq!(
        parse_line("/anchor obj-1 about"),
        Some(WorldLine::Anchor {
            target: "obj-1".to_owned(),
            relation: Some("about".to_owned())
        })
    );
    assert_eq!(parse_line("/anchor list"), Some(WorldLine::AnchorList));
    assert_eq!(
        parse_line("/anchor confirm 3"),
        Some(WorldLine::AnchorConfirm { proposal: 3 })
    );
}
