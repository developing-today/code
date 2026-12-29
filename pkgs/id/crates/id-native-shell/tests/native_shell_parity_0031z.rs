//! Additive cross-platform scene, widget focus, and audio cue parity tests
//! for `id-native-shell` (Refs #1831, Refs #5781).

use id::world_presentation::SceneShape;
use id_native_shell::audio::{AudioModel, CuePhase, cue_tone_hz, example_audio};
use id_native_shell::scene::{SceneModel, example_scene, node_color};
use id_native_shell::widget::{WidgetControlKind, WidgetModel, control_color, example_widgets};

#[test]
fn scene_and_widget_models_lower_deterministically_and_cycle_focus() -> Result<(), String> {
    let scene = SceneModel::from_surface(&example_scene());
    if scene.nodes.is_empty() {
        return Err("example_scene lowered to zero scene nodes".to_owned());
    }

    if node_color(SceneShape::Box, "hub") != node_color(SceneShape::Box, "hub") {
        return Err("node_color was not deterministic for identical shape and id".to_owned());
    }
    if node_color(SceneShape::Box, "hub") == node_color(SceneShape::Sphere, "hub") {
        return Err("distinct SceneShape variants collapsed to identical color".to_owned());
    }

    let widgets = WidgetModel::from_surface(&example_widgets());
    let first = widgets
        .focus_step(None, true)
        .ok_or_else(|| "expected initial forward focus target".to_owned())?;
    let last = widgets
        .focus_step(None, false)
        .ok_or_else(|| "expected initial backward focus target".to_owned())?;
    let next = widgets
        .focus_step(Some(first), true)
        .ok_or_else(|| "expected next forward focus target".to_owned())?;
    if widgets.focus_step(Some(last), false).is_none() {
        return Err("expected backward focus step from last target".to_owned());
    }
    if first == next && first != last {
        return Err("forward focus_step stalled on multi-widget surface".to_owned());
    }

    if control_color(WidgetControlKind::Button, "act")
        == control_color(WidgetControlKind::Toggle, "act")
    {
        return Err("distinct WidgetControlKind variants collapsed to identical color".to_owned());
    }
    Ok(())
}

#[test]
fn audio_cue_tones_and_phase_progression_are_finite_and_deterministic() -> Result<(), String> {
    for cue in ["chime", "alert", "step"] {
        let hz_a = cue_tone_hz(cue);
        let hz_b = cue_tone_hz(cue);
        if hz_a != hz_b || !hz_a.is_finite() || hz_a <= 0.0 {
            return Err(format!("invalid cue_tone_hz({cue:?}): {hz_a}"));
        }
    }

    let model = AudioModel::from_surface(&example_audio());
    if model.cue_phase(0, 0) != (CuePhase::Sounding { offset_ms: 0 })
        || model.cue_phase(0, 1_200) != CuePhase::Finished
        || model.cue_phase(1, 1_199) != CuePhase::Waiting
        || model.cue_phase(99, 0) != CuePhase::Finished
    {
        return Err("example_audio CuePhase transitions drifted from contract".to_owned());
    }
    Ok(())
}
