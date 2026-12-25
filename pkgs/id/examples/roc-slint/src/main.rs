//! A declarative Slint window over the unchanged Study Cards Wasm guest.
//! Drives the guest through `id_study_slint::Study` on the 14-export wasm32
//! `web_*` ABI (`../../roc-web-wasm/ABI.md`, `web_abi_version() -> 1`;
//! distinct from the 16-export Plaza `plaza_*` ABI in `../../roc-world/ABI.md`).
use std::{cell::RefCell, rc::Rc};

use anyhow::{Context, Result, ensure};
use arboard::Clipboard;
use id_study_slint::{Action, Study};
use slint::ComponentHandle;

slint::include_modules!();

fn sync_view(ui: &StudyWindow, study: &Study) {
    ui.set_front(study.field("front").into());
    ui.set_answer(study.field("answer").into());
    ui.set_day_summary(
        format!(
            "Day {}  ·  {} due  ·  {} cards",
            study.record()["day"],
            study.record()["due_today"],
            study.record()["cards"]
        )
        .into(),
    );
    ui.set_last_message(study.field("last_msg").into());
    ui.set_notice(study.notice().into());
    ui.set_view_revision(study.revision().min(i32::MAX as u64) as i32);
    ui.set_revealed(study.record()["revealed"] == true);
    ui.set_can_reveal(study.can_reveal());
    ui.set_can_grade(study.can_grade());
    ui.set_can_next(study.can_next());
    ui.set_can_advance_day(study.can_advance_day());
    ui.set_stopped(study.stopped());
}

fn bind_actions(ui: &StudyWindow, study: Rc<RefCell<Study>>) {
    #[collapse_debuginfo(yes)]
    macro_rules! bind {
        ($callback:ident, $action:expr) => {{
            let weak = ui.as_weak();
            let state = Rc::clone(&study);
            ui.$callback(move |revision| {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                let mut model = state.borrow_mut();
                match model.dispatch($action, revision.max(0) as u64) {
                    Ok(Some(payload)) => match Clipboard::new()
                        .and_then(|mut c| c.set_text(payload))
                    {
                        Ok(()) => {
                            let label = match $action {
                                Action::CopyDeck => "Deck copied. Save it as a separate file.",
                                Action::CopyProgress => {
                                    "Private progress copied. Save it separately from the deck."
                                }
                                _ => "Copied.",
                            };
                            model.set_notice(label);
                        }
                        Err(error) => model.set_notice(format!("Clipboard unavailable: {error}")),
                    },
                    Ok(None) => {}
                    Err(error) => model.set_notice(error.to_string()),
                }
                sync_view(&ui, &model);
            });
        }};
    }

    bind!(on_next_due, Action::Next);
    bind!(on_reveal, Action::Reveal);
    bind!(on_miss, Action::Miss);
    bind!(on_remember, Action::Remember);
    bind!(on_advance_day, Action::Day);
    bind!(on_copy_deck, Action::CopyDeck);
    bind!(on_copy_progress, Action::CopyProgress);
}

fn main() -> Result<()> {
    let paths: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        (2..=3).contains(&paths.len()),
        "usage: id-study-slint STUDY.wasm DECK.json [PROGRESS.json]"
    );
    let wasm = std::fs::read(&paths[0]).context("read Study Cards module")?;
    let deck = std::fs::read_to_string(&paths[1]).context("read deck")?;
    let progress = paths
        .get(2)
        .map(std::fs::read_to_string)
        .transpose()
        .context("read progress")?;
    let study = Rc::new(RefCell::new(Study::open(
        &wasm,
        &deck,
        progress.as_deref(),
    )?));
    let ui = StudyWindow::new()?;
    slint::set_xdg_app_id("developing.today.id-study-slint");
    sync_view(&ui, &study.borrow());
    bind_actions(&ui, study);
    ui.run().context("run Slint event loop")?;
    Ok(())
}
