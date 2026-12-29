//! Oracle: the compiled stdio host must produce the same public deck and
//! private schedule documents as the Slint presenter after the same actions.
//! Compares the wasm32 Study Cards guest (`web_*` ABI in
//! `../../roc-web-wasm/ABI.md`) against the native `study-stdio` host
//! (3-callback stdio ABI in `../../roc-stdio/platform.roc`); distinct
//! from the 16-export Plaza `plaza_*` ABI (`../../roc-world/ABI.md`).
use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use id_study_slint::{Action, Study};
use serde_json::Value;

const DECK: &str = include_str!("../../../apps/study/examples/si-prefixes.json");

fn stdio(commands: &str) -> Result<(Value, Value)> {
    let mut process = Command::new("../../apps/study/stdio/study-stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("start the compiled Study Cards stdio oracle")?;
    process
        .stdin
        .take()
        .context("open stdio oracle input")?
        .write_all(
            format!("import {}\n{commands}\ndeck\nprogress\nquit\n", DECK.trim()).as_bytes(),
        )?;
    let output = process.wait_with_output()?;
    ensure!(
        output.status.success(),
        "stdio oracle exited with {}",
        output.status
    );
    let stdout = String::from_utf8(output.stdout)?;
    let document = |prefix: &str| -> Result<Value> {
        let json = stdout
            .lines()
            .find_map(|line| line.split_once(prefix).map(|(_, value)| value))
            .with_context(|| format!("stdio oracle omitted {prefix}"))?;
        Ok(serde_json::from_str(json)?)
    };
    Ok((document("DECK_JSON ")?, document("PROGRESS_JSON ")?))
}

fn assert_matches_stdio(study: &Study, commands: &str) -> Result<()> {
    let (deck, progress) = stdio(commands)?;
    assert_eq!(
        serde_json::from_str::<Value>(study.field("deck_export"))?,
        deck,
        "public deck must match the stdio host"
    );
    assert_eq!(
        serde_json::from_str::<Value>(study.field("progress_export"))?,
        progress,
        "private schedule must match the stdio host"
    );
    Ok(())
}

#[test]
#[ignore = "requires the compiled Study Cards WebAssembly and stdio hosts; see README"]
fn slint_presenter_matches_stdio_across_reveal_miss_save_restore_and_next_day() -> Result<()> {
    let wasm = std::fs::read("../../apps/study/web/study-web.wasm")
        .context("build Study Cards first with apps/study/verify.sh")?;
    let mut study = Study::open(&wasm, DECK, None)?;

    // The first generation has no selected card, so a premature grade is a
    // no-op. Selecting uses the same command as the stdio host's `next`.
    let initial_revision = study.revision();
    let initial_record = study.record().clone();
    study.dispatch(Action::Miss, initial_revision)?;
    assert_eq!(study.record(), &initial_record);
    study.dispatch(Action::Next, initial_revision)?;
    assert!(study.field("front").contains("millimetres"));
    assert_eq!(study.field("answer"), "", "answer is hidden before reveal");

    // Redraw/view reads are observational, not grading events.
    let selected = study.record().clone();
    for _ in 0..3 {
        let _ = study.view()?;
        assert_eq!(study.record(), &selected);
    }

    let reveal_revision = study.revision();
    study.dispatch(Action::Reveal, reveal_revision)?;
    assert_eq!(study.field("answer"), "1,000 millimetres.");
    let miss_revision = study.revision();
    study.dispatch(Action::Miss, miss_revision)?;
    let after_miss = study.record().clone();
    study.dispatch(Action::Miss, miss_revision)?;
    assert_eq!(
        study.record(),
        &after_miss,
        "a duplicate callback carrying the old view revision must not grade twice"
    );
    assert_eq!(study.record()["due_day"], 1);
    assert_matches_stdio(&study, "next\nshow\nmiss")?;

    // Explicit save is a data export, not an implicit disk write. Closing the
    // presenter discards only its in-memory instance; reopening with the saved
    // deck and private progress must resume the same schedule.
    let revision = study.revision();
    let deck = study
        .dispatch(Action::CopyDeck, revision)?
        .context("copy-deck action returns the public deck")?;
    let progress = study
        .dispatch(Action::CopyProgress, revision)?
        .context("copy-progress action returns private progress")?;
    assert!(!deck.contains("due_day"));
    assert!(!progress.contains("millimetres"));
    drop(study);

    let mut restored = Study::open(&wasm, &deck, Some(&progress))?;
    for action in [Action::Day, Action::Next, Action::Reveal, Action::Remember] {
        let revision = restored.revision();
        restored.dispatch(action, revision)?;
    }
    assert_eq!(restored.record()["day"], 1);
    assert_eq!(restored.record()["box"], 1);
    assert_eq!(restored.record()["due_day"], 2);
    assert_matches_stdio(
        &restored,
        &format!("restore {progress}\nday 1\nnext\nshow\nremember"),
    )?;
    Ok(())
}
