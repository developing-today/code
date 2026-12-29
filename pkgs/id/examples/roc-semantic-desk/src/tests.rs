// Integration tests for the native egui `roc-semantic-desk` host driving
// Wasm32 guests over the 14-export `web_*` ABI (`../../roc-web-wasm/ABI.md`),
// distinct from the 16-export Plaza `plaza_*` ABI (`../../roc-world/ABI.md`)
// and the 3-callback native stdio ABI (`../../roc-stdio/platform.roc`).
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

fn frame(desk: &mut Desk, ctx: &egui::Context, events: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(780., 930.))),
        events,
        ..Default::default()
    };
    let out = ctx.run(raw, |ctx| desk.draw(ctx));
    assert!(!ctx.tessellate(out.shapes, out.pixels_per_point).is_empty());
    assert!(
        desk.slots[desk.current].stopped.is_none(),
        "{:?}",
        desk.slots[desk.current].stopped
    );
}

fn click(desk: &mut Desk, ctx: &egui::Context, name: &str) {
    frame(desk, ctx, vec![]);
    let pos = desk.surface.controls[name].center();
    for pressed in [true, false] {
        frame(
            desk,
            ctx,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    frame(desk, ctx, vec![]);
}

fn fill(desk: &mut Desk, ctx: &egui::Context, name: &str, s: &str) {
    click(desk, ctx, name);
    frame(desk, ctx, vec![Event::Text(s.into())]);
}
fn compare(desk: &mut Desk, sample: &Value) -> Result<()> {
    let slot = &mut desk.slots[desk.current];
    assert_eq!(slot.doc, sample["view"]);
    assert_eq!(slot.guest.records()?, sample["records"]);
    Ok(())
}

#[test]
fn unsupported_controls_never_submit() {
    let ctx = egui::Context::default();
    let mut surface = Surface::default();
    let doc = json!({"kind":"semantic","version":2,"root":{"kind":"document","children":[
        {"kind":"missing","attrs":{"fallback":"Read only"},"children":[{"kind":"button","text":"Unsafe","attrs":{"action":"do"}}]},
        {"kind":"form","attrs":{"form_id":"edit","action":"submit"},"children":[
            {"kind":"field","attrs":{"kind":"unknown","name":"name"}},
            {"kind":"button","text":"Submit","attrs":{"action":"submit"}}]}
    ]}});
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| surface.render(ui, &doc));
    });
    assert!(surface.controls.is_empty() && surface.queued.is_none());
    assert!(parse(r#"{"kind":"semantic","version":3,"root":{}}"#).is_err());
}

#[test]
#[ignore = "requires both compiled guests and browser oracle"]
fn one_binary_two_documents() -> Result<()> {
    let samples: Value = serde_json::from_slice(&std::fs::read(
        std::env::var_os("SEMANTIC_ORACLE").context("set SEMANTIC_ORACLE")?,
    )?)?;
    let mut desk = Desk::new(vec![
        Slot::open(&std::fs::read("../../apps/study/web/study-web.wasm")?)?,
        Slot::open(&std::fs::read(
            "../../apps/checklist/web/checklist-web.wasm",
        )?)?,
    ]);
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    frame(&mut desk, &ctx, vec![]);
    let idle = ctx.run(Default::default(), |ctx| desk.draw(ctx));
    assert!(
        !idle.viewport_output.values().any(|viewport| viewport
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::ViewportCommand::Title(_)))),
        "the title must not request another frame when unchanged"
    );
    fill(&mut desk, &ctx, "Prompt", "Capital of Iceland");
    fill(&mut desk, &ctx, "Answer", "Reykjavík");
    click(&mut desk, &ctx, "Add Card");
    compare(&mut desk, &samples[0])?;
    assert!(!desk.slots[0].doc.to_string().contains("Reykjavík"));
    click(&mut desk, &ctx, "Reveal Answer");
    compare(&mut desk, &samples[1])?;
    assert!(desk.slots[0].doc.to_string().contains("Reykjavík"));
    click(&mut desk, &ctx, "Remembered");
    compare(&mut desk, &samples[2])?;

    fill(&mut desk, &ctx, "Prompt", "private draft");
    fill(&mut desk, &ctx, "Command", "stale command");
    desk.surface.queued = Some("should never run".into());
    ctx.copy_text("pending clipboard".into());
    desk.switch(&ctx);
    assert!(ctx.output(|o| o.commands.is_empty()));
    assert!(ctx.memory(|m| m.focused().is_none()));
    assert!(
        desk.surface.drafts.is_empty()
            && desk.surface.queued.is_none()
            && desk.surface.line.is_empty()
    );

    frame(&mut desk, &ctx, vec![]);
    fill(&mut desk, &ctx, "Command", "add box1 Apples");
    click(&mut desk, &ctx, "Send");
    compare(&mut desk, &samples[3])?;
    assert!(desk.slots[1].doc.to_string().contains("Apples"));
    click(&mut desk, &ctx, "Sync all replicas");
    compare(&mut desk, &samples[4])?;
    desk.switch(&ctx);
    frame(&mut desk, &ctx, vec![]);
    compare(&mut desk, &samples[2])?;
    assert!(desk.surface.drafts.values().all(String::is_empty));
    println!(
        "Two semantic guests: five matching browser views + records, form, grade, table, named action, switch isolation passed"
    );
    Ok(())
}
