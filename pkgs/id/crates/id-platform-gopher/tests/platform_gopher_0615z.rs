//! Integration tests for id-platform-gopher RFC 1436 dot-stuffing and registry lifecycle (Refs #18845).

use std::error::Error;
use std::sync::Arc;

use id_platform_gopher::{
    GopherAppDriver, GopherRegistry, dot_stuff_gopher_text, unstuff_gopher_text,
};

struct StaticGopherDriver;

impl GopherAppDriver for StaticGopherDriver {
    fn handle_selector(&self, selector: &str, _query: Option<&str>) -> String {
        format!("selector={selector}")
    }
}

#[test]
fn dot_stuff_and_unstuff_round_trip_leading_dots_and_tabs() -> Result<(), Box<dyn Error>> {
    let input = "header\n.leading\n..double\n.\ncol1\tcol2\nfooter";
    let encoded = dot_stuff_gopher_text(input);
    assert!(encoded.ends_with("\r\n.\r\n"));
    assert!(encoded.contains("\r\n..leading\r\n"));
    assert!(encoded.contains("\r\n...double\r\n"));
    assert!(encoded.contains("\r\n..\r\n"));
    assert!(encoded.contains("col1\tcol2\r\n"));

    let Some(decoded) = unstuff_gopher_text(&encoded) else {
        return Err("expected dot-stuffed text to decode cleanly".into());
    };
    assert_eq!(decoded, input);

    assert_eq!(dot_stuff_gopher_text(""), ".\r\n");
    assert_eq!(unstuff_gopher_text(".\r\n"), Some(String::new()));
    assert_eq!(unstuff_gopher_text("missing terminator\r\n"), None);
    Ok(())
}

#[test]
fn gopher_registry_register_and_unregister_lifecycle() {
    let registry = GopherRegistry::new();
    assert!(format!("{registry:?}").contains("app_count: 0"));

    registry.register("demo", Arc::new(StaticGopherDriver));
    assert!(format!("{registry:?}").contains("app_count: 1"));

    assert!(registry.unregister("demo"));
    assert!(!registry.unregister("demo"));
    assert!(format!("{registry:?}").contains("app_count: 0"));
}
