//! Cross-platform native lowering determinism, form/section lowering, and
//! non-native target rejection tests for `id-render` (Refs #4403, #3447).

use std::collections::BTreeSet;

use id_render::compose::{ComposeData, TargetSpec, compose};
use id_render::lower_native::{emit_native_json, lower_native};
use id_render::{parse, validate};

const SUPER_APP_DOC: &str = r#"<document version="1">
  <page title="Super Roc Workspace">
    <section>
      <heading level="1">Super Roc Workspace</heading>
      <form action="sync-now">
        <field kind="text" label="Workspace name" bind="workspace.name" required></field>
        <button action="sync-now">Sync</button>
      </form>
    </section>
  </page>
</document>"#;

#[test]
fn lower_native_is_deterministic_for_structured_forms_and_emits_platform_json() -> Result<(), String>
{
    let doc = parse(SUPER_APP_DOC).map_err(|err| format!("parse failed: {err:?}"))?;
    validate(&doc).map_err(|err| format!("validate failed: {err:?}"))?;

    let mac_target = TargetSpec {
        name: "mac".to_owned(),
        form_factor: "desktop".to_owned(),
        capabilities: BTreeSet::new(),
    };
    let composed_a = compose(&doc, &mac_target, &ComposeData::default())
        .map_err(|err| format!("compose A failed: {err:?}"))?;
    let composed_b = compose(&doc, &mac_target, &ComposeData::default())
        .map_err(|err| format!("compose B failed: {err:?}"))?;

    let (artefact_a, report_a) =
        lower_native(&doc, &composed_a).map_err(|err| format!("lower_native A failed: {err:?}"))?;
    let (artefact_b, report_b) =
        lower_native(&doc, &composed_b).map_err(|err| format!("lower_native B failed: {err:?}"))?;

    if artefact_a.platform != "mac" || artefact_a.control_sequence.is_empty() {
        return Err(format!(
            "unexpected native artefact: platform={}, controls={}",
            artefact_a.platform,
            artefact_a.control_sequence.len()
        ));
    }

    let json_a = emit_native_json(&artefact_a, &report_a);
    let json_b = emit_native_json(&artefact_b, &report_b);
    if json_a != json_b {
        return Err(
            "emit_native_json output was non-deterministic across identical runs".to_owned(),
        );
    }
    if !json_a.contains("mac") {
        return Err("emit_native_json output omitted target platform name".to_owned());
    }
    Ok(())
}

#[test]
fn lower_native_rejects_web_target_across_form_factors() -> Result<(), String> {
    let doc = parse(SUPER_APP_DOC).map_err(|err| format!("parse failed: {err:?}"))?;
    validate(&doc).map_err(|err| format!("validate failed: {err:?}"))?;

    for form_factor in ["desktop", "mobile"] {
        let web_target = TargetSpec {
            name: "web".to_owned(),
            form_factor: form_factor.to_owned(),
            capabilities: BTreeSet::new(),
        };
        let composed = compose(&doc, &web_target, &ComposeData::default())
            .map_err(|err| format!("compose web/{form_factor} failed: {err:?}"))?;
        if lower_native(&doc, &composed).is_ok() {
            return Err(format!(
                "lower_native unexpectedly accepted web/{form_factor} target"
            ));
        }
    }
    Ok(())
}
