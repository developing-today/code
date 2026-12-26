//! Oracle: the browser runtime and the native egui widgets operate on identical
//! guest bytes and must produce the same records after every physical click.
//! Exercises the 14-export wasm32 `web_*` ABI (`../../roc-web-wasm/ABI.md`,
//! `web_abi_version() -> 1`; distinct from the 16-export Plaza `plaza_*` ABI
//! in `../../roc-world/ABI.md`).
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

fn frame(desk: &mut Desk, ctx: &egui::Context, events: Vec<Event>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(680., 760.))),
        events,
        ..Default::default()
    };
    let output = ctx.run(raw, |ctx| desk.draw(ctx));
    assert!(desk.error.is_none(), "{:?}", desk.error);
    let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
    assert!(
        !meshes.is_empty(),
        "the presenter submitted no paint primitives"
    );
}

fn click(desk: &mut Desk, ctx: &egui::Context, name: &str) {
    frame(desk, ctx, vec![]);
    let pos = desk.buttons[name].center();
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

#[test]
#[ignore = "requires compiled Study Cards and matching browser oracle, see README"]
fn identical_guest_drives_native_controls_and_browser() -> Result<()> {
    let bytes = std::fs::read("../../apps/study/web/study-web.wasm")?;
    let expected: Vec<Value> = serde_json::from_slice(&std::fs::read(
        std::env::var_os("STUDY_ORACLE").context("set STUDY_ORACLE")?,
    )?)?;
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::light());
    let mut desk = Desk::new(&bytes)?;
    frame(&mut desk, &ctx, vec![]);
    let labels = [
        "Load practice deck",
        "Next due",
        "Reveal answer",
        "Remembered",
        "Next due",
        "Reveal answer",
        "Missed",
        "Advance day",
        "Next due",
    ];
    assert_eq!(labels.len(), expected.len());
    for (k, (name, want)) in labels.iter().zip(&expected).enumerate() {
        click(&mut desk, &ctx, name);
        assert_eq!(&desk.state, want, "step {k}: {name}");
        match k {
            1 => {
                assert!(desk.text("front").contains("millimetres"));
                assert_eq!(desk.text("answer"), "");
                click(&mut desk, &ctx, "Remembered");
                assert_eq!(
                    &desk.state, want,
                    "disabled grading must not change the model"
                );
            }
            2 => assert_eq!(desk.text("answer"), "1,000 millimetres."),
            3 => assert_eq!(desk.state["due_day"], 1),
            6 => assert_eq!(desk.state["box"], 0),
            8 => assert_eq!(desk.state["day"], 1),
            _ => {}
        }
    }
    let deck = desk.text("deck_export").to_string();
    let history = desk.text("progress_export").to_string();
    assert!(!deck.contains("due_day"));
    assert!(!history.contains("millimetres"));
    let mut next = Desk::new(&bytes)?;
    next.action(&format!("import {deck}"));
    next.action(&format!("restore {history}"));
    assert_eq!(next.text("deck_export"), deck);
    assert_eq!(next.text("progress_export"), history);
    println!(
        "Study Cards: 9 widget clicks, 9 exact JS record matches, disabled grading and independent restart passed."
    );
    Ok(())
}
