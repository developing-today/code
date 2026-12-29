#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::widget::{WidgetControlKind, WidgetModel, control_color, example_widgets};

#[test]
fn widget_model_focus_steps_and_control_colors_work() {
    let model = WidgetModel::from_surface(&example_widgets());
    let first = model.focus_step(None, true);
    let last = model.focus_step(None, false);
    assert!(first.is_some());
    assert!(last.is_some());
    if let Some(idx) = first {
        assert!(model.focus_step(Some(idx), true).is_some());
    }

    assert_ne!(
        control_color(WidgetControlKind::Button, "w"),
        control_color(WidgetControlKind::Toggle, "w")
    );
}
