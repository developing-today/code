#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{WidgetControl, WidgetSurface, WorldSurface};

#[test]
fn widget_controls_expose_accessors_and_project_to_text() {
    let btn = WidgetControl::Button {
        id: "b1".to_owned(),
        label: "Save".to_owned(),
        action: Some("save_doc".to_owned()),
    };
    let tog = WidgetControl::Toggle {
        id: "t1".to_owned(),
        label: "Dark Mode".to_owned(),
        action: None,
        on: true,
    };
    let lnk = WidgetControl::Link {
        id: "l1".to_owned(),
        label: "Help".to_owned(),
        action: "open_help".to_owned(),
    };

    assert_eq!(btn.id(), "b1");
    assert_eq!(btn.label(), "Save");
    assert_eq!(btn.action(), Some("save_doc"));
    assert_eq!(btn.kind_str(), "button");

    assert_eq!(tog.action(), None);
    assert_eq!(tog.kind_str(), "toggle");

    assert_eq!(lnk.action(), Some("open_help"));
    assert_eq!(lnk.kind_str(), "link");

    let surface = WidgetSurface {
        version: 1,
        title: Some("Controls".to_owned()),
        controls: vec![btn, tog, lnk],
    };
    assert!(surface.validate().is_ok());
    let proj = WorldSurface::Widget(surface).text_projection();
    assert!(proj.contains("Controls"));
    assert!(proj.contains("Save"));
    assert!(proj.contains("Dark Mode"));
    assert!(proj.contains("Help"));
}
