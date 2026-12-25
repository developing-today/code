#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_line::{WorldLine, parse_line};

#[test]
fn parses_chat_commands_and_rejects_tab_separators() {
    assert_eq!(parse_line(""), None);
    assert_eq!(
        parse_line("hello world"),
        Some(WorldLine::Chat("hello world".to_owned()))
    );
    assert_eq!(parse_line("/help"), Some(WorldLine::Help));
    assert_eq!(parse_line("/quit"), Some(WorldLine::Quit));
    assert_eq!(parse_line("/stats"), Some(WorldLine::Stats));
    assert_eq!(parse_line("/caps"), Some(WorldLine::Caps));
    assert_eq!(parse_line("/queue"), Some(WorldLine::Queue));
    assert_eq!(parse_line("/flush"), Some(WorldLine::Flush));
    assert_eq!(
        parse_line("/records demo/"),
        Some(WorldLine::Records {
            prefix: Some("demo/".to_owned())
        })
    );
    assert_eq!(
        parse_line("/logs 30"),
        Some(WorldLine::Logs { seconds: Some(30) })
    );
    assert_eq!(
        parse_line("/resolve thread-1 into doc-2"),
        Some(WorldLine::Resolve {
            thread: "thread-1".to_owned(),
            into: Some("doc-2".to_owned()),
        })
    );
    assert!(matches!(
        parse_line("/help\tme"),
        Some(WorldLine::Message(_))
    ));
}
