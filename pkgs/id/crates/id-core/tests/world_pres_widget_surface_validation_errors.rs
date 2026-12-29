#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{MAX_WIDGET_CONTROLS, WidgetControl, WidgetSurface};

fn button(id: &str, label: &str) -> WidgetControl {
    WidgetControl::Button {
        id: id.to_owned(),
        label: label.to_owned(),
        action: Some("act".to_owned()),
    }
}

#[test]
fn widget_surface_rejects_bad_version_empty_dups_controls_and_cap() {
    assert!(
        WidgetSurface {
            version: 2,
            title: None,
            controls: vec![button("b1", "Ok")],
        }
        .validate()
        .is_err()
    );

    assert!(
        WidgetSurface {
            version: 1,
            title: None,
            controls: vec![],
        }
        .validate()
        .is_err()
    );

    assert!(
        WidgetSurface {
            version: 1,
            title: None,
            controls: vec![button("b1", "One"), button("b1", "Two")],
        }
        .validate()
        .is_err()
    );

    assert!(
        WidgetSurface {
            version: 1,
            title: None,
            controls: vec![button("b1", "Bad\x07Label")],
        }
        .validate()
        .is_err()
    );

    let too_many = WidgetSurface {
        version: 1,
        title: None,
        controls: (0..=MAX_WIDGET_CONTROLS)
            .map(|i| button(&format!("b-{i}"), "Ok"))
            .collect(),
    };
    assert!(too_many.validate().is_err());
}
