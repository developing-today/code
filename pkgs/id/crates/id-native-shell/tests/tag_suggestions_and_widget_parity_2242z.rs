//! Contract tests for native-shell WidgetModel focus/accent parity and
//! local-only tag-suggestion disclosure/validation rules.
//!
//! Covers `id_native_shell::widget` (#12657 step 2c) and
//! `id_native_shell::tag_suggestions` (#788) without requiring a windowing
//! backend or live Ollama daemon.

use id::world_presentation::{WidgetControl, WidgetSurface};
use id_native_shell::tag_suggestions::{MAX_FILE_BYTES, MAX_SUGGESTIONS, SelectedFile, Suggestion};
use id_native_shell::widget::{WidgetControlKind, WidgetModel, control_color, example_widgets};

#[test]
fn widget_model_preserves_order_focus_wrap_and_deterministic_accents() {
    let model = WidgetModel::from_surface(&example_widgets());
    assert_eq!(model.title.as_deref(), Some("Harbor Controls"));
    assert_eq!(model.control_count(), 3);
    assert!(!model.is_empty());
    assert_eq!(model.focusable_count(), 3);
    assert_eq!(model.focus_index, Some(0));
    assert_eq!(
        model.focused_control().map(|c| c.id.as_str()),
        Some("start")
    );
    assert_eq!(model.action_at(0), Some("start"));
    assert_eq!(model.action_at(1), Some("lights"));
    assert_eq!(model.action_at(2), Some("enter_harbor"));
    assert_eq!(model.action_at(3), None);

    if let Some(lights) = model.control_by_id("lights") {
        assert_eq!(lights.kind, WidgetControlKind::Toggle);
        assert_eq!(lights.on, Some(true));
        assert_eq!(lights.row, 1);
    } else {
        assert!(false, "expected lights toggle control in example_widgets");
    }

    assert_eq!(model.focus_step(None, true), Some(0));
    assert_eq!(model.focus_step(Some(0), true), Some(1));
    assert_eq!(model.focus_step(Some(2), true), Some(0));
    assert_eq!(model.focus_step(None, false), Some(2));
    assert_eq!(model.focus_step(Some(0), false), Some(2));

    assert_eq!(
        control_color(WidgetControlKind::Button, "start"),
        control_color(WidgetControlKind::Button, "start")
    );
    assert_ne!(
        control_color(WidgetControlKind::Button, "same"),
        control_color(WidgetControlKind::Link, "same")
    );
}

#[test]
fn widget_model_skips_display_only_controls_and_handles_unfocusable_surfaces() {
    let mixed = WidgetSurface {
        version: 1,
        title: None,
        controls: vec![
            WidgetControl::Button {
                id: "hdr".to_owned(),
                label: "Read-only header".to_owned(),
                action: None,
            },
            WidgetControl::Toggle {
                id: "mute".to_owned(),
                label: "Mute".to_owned(),
                action: Some("toggle_mute".to_owned()),
                on: false,
            },
            WidgetControl::Button {
                id: "footer".to_owned(),
                label: "Read-only footer".to_owned(),
                action: None,
            },
        ],
    };
    let model = WidgetModel::from_surface(&mixed);
    assert_eq!(model.control_count(), 3);
    assert_eq!(model.focusable_count(), 1);
    assert_eq!(model.focus_index, Some(1));
    assert_eq!(model.action_at(0), None);
    assert_eq!(model.action_at(1), Some("toggle_mute"));
    assert_eq!(model.focus_step(None, true), Some(1));
    assert_eq!(model.focus_step(Some(1), true), Some(1));
    assert_eq!(model.focus_step(Some(1), false), Some(1));

    let display_only = WidgetSurface {
        version: 1,
        title: Some("Static".to_owned()),
        controls: vec![WidgetControl::Button {
            id: "info".to_owned(),
            label: "Status".to_owned(),
            action: None,
        }],
    };
    let static_model = WidgetModel::from_surface(&display_only);
    assert_eq!(static_model.focusable_count(), 0);
    assert_eq!(static_model.focus_index, None);
    assert_eq!(static_model.focused_control(), None);
    assert_eq!(static_model.focus_step(None, true), None);
    assert_eq!(static_model.focus_step(None, false), None);
}

#[test]
fn tag_suggestion_validation_and_disclosure_prepare_enforce_boundaries() {
    assert_eq!(MAX_FILE_BYTES, 32 * 1024);
    assert_eq!(MAX_SUGGESTIONS, 12);

    let good = Suggestion {
        key: "topic".to_owned(),
        value: "roc-parity".to_owned(),
    };
    assert!(good.is_valid());
    assert_eq!(good.formatted(), "topic=roc-parity");

    assert!(
        !Suggestion {
            key: "   ".to_owned(),
            value: "v".to_owned()
        }
        .is_valid()
    );
    assert!(
        !Suggestion {
            key: "k".to_owned(),
            value: "".to_owned()
        }
        .is_valid()
    );
    assert!(
        !Suggestion {
            key: "k\n".to_owned(),
            value: "v".to_owned()
        }
        .is_valid()
    );
    assert!(
        !Suggestion {
            key: "k".to_owned(),
            value: "v\t".to_owned()
        }
        .is_valid()
    );
    assert!(
        !Suggestion {
            key: "k".repeat(65),
            value: "v".to_owned()
        }
        .is_valid()
    );
    assert!(
        !Suggestion {
            key: "k".to_owned(),
            value: "v".repeat(129)
        }
        .is_valid()
    );

    let temp_dir = std::env::temp_dir();
    assert!(SelectedFile::prepare(&temp_dir, Vec::new(), "llama3.2").is_err());

    let unique = format!(
        "id_native_shell_tag_parity_2242z_{}.txt",
        std::process::id()
    );
    let file_path = temp_dir.join(&unique);
    let write_res = std::fs::write(&file_path, b"hello roc native shell");
    assert!(write_res.is_ok());

    assert!(SelectedFile::prepare(&file_path, Vec::new(), "  ").is_err());
    assert!(SelectedFile::prepare(&file_path, Vec::new(), "bad\nmodel").is_err());

    let prepared = SelectedFile::prepare(&file_path, Vec::new(), "llama3.2");
    let _ = std::fs::remove_file(&file_path);

    assert!(prepared.is_ok());
    if let Ok((selected, disclosure)) = prepared {
        assert!(disclosure.matches_file(&selected));
        assert_eq!(disclosure.display_name, unique);
        assert_eq!(disclosure.byte_count, 22);
        assert_eq!(disclosure.model, "llama3.2");
        let summary = disclosure.summary_line();
        assert!(summary.contains(&unique));
        assert!(summary.contains("22 bytes"));
        assert!(summary.contains("llama3.2"));
    }
}
