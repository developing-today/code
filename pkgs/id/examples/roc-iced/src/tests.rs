// Parity test comparing the wasm32 Study Cards guest (`web_*` ABI in
// `../../roc-web-wasm/ABI.md`) against the native `study-stdio` host
// (3-callback stdio ABI in `../../roc-stdio/platform.roc`); distinct
// from the 16-export Plaza `plaza_*` ABI (`../../roc-world/ABI.md`).
use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

const DECK: &str = include_str!("../../../apps/study/examples/si-prefixes.json");

fn terminal(commands: &str) -> Result<(Value, Value)> {
    let mut process = Command::new("../../apps/study/stdio/study-stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    process.stdin.take().unwrap().write_all(
        format!("import {}\n{commands}\ndeck\nprogress\nquit\n", DECK.trim()).as_bytes(),
    )?;
    let result = process.wait_with_output()?;
    ensure!(
        result.status.success(),
        "terminal exited with {}",
        result.status
    );
    let stdout = String::from_utf8(result.stdout)?;
    let doc = |prefix: &str| -> Result<Value> {
        let json = stdout
            .lines()
            .find_map(|line| line.split_once(prefix).map(|(_, value)| value))
            .context("missing terminal document")?;
        Ok(serde_json::from_str(json)?)
    };
    Ok((doc("DECK_JSON ")?, doc("PROGRESS_JSON ")?))
}

fn compare(desk: &Study, commands: &str) -> Result<()> {
    let (deck, progress) = terminal(commands)?;
    assert_eq!(
        serde_json::from_str::<Value>(desk.field("deck_export"))?,
        deck
    );
    assert_eq!(
        serde_json::from_str::<Value>(desk.field("progress_export"))?,
        progress
    );
    Ok(())
}

#[test]
#[ignore = "requires the two compiled Study Cards hosts, see README"]
fn study_iced_matches_stdio() -> Result<()> {
    let wasm = std::fs::read("../../apps/study/web/study-web.wasm")?;
    assert!(Study::open(&wasm, "{}", None).is_err());
    assert!(Study::open(&wasm, DECK, Some("{}")).is_err());
    let mut desk = Study::open(&wasm, DECK, None)?;
    let _ = desk.update(Message::Key(Action::Next));
    assert!(desk.guest.view()?.contains("add_card"));
    let hidden = desk.record.clone();
    assert_eq!(desk.field("answer"), "");
    let _ = desk.update(Message::Key(Action::Miss));
    assert_eq!(desk.record, hidden);
    let _ = desk.update(Message::Key(Action::Reveal));
    assert_eq!(desk.field("answer"), "1,000 millimetres.");
    let grade = Message::Button(desk.revision, Action::Miss);
    let _ = desk.update(grade.clone());
    let completed = desk.record.clone();
    for _ in 0..3 {
        let _ = desk.view();
        let _ = desk.update(grade.clone());
        assert_eq!(desk.record, completed);
    }
    compare(&desk, "next\nshow\nmiss")?;
    let deck = desk.field("deck_export").to_owned();
    let progress = desk.field("progress_export").to_owned();
    drop(desk);
    let mut desk = Study::open(&wasm, &deck, Some(&progress))?;
    for action in [Action::Day, Action::Next, Action::Reveal, Action::Remember] {
        let _ = desk.update(Message::Key(action));
    }
    assert!(desk.error.is_none());
    assert_eq!(desk.record["day"], 1);
    assert_eq!(desk.record["box"], 1);
    assert_eq!(desk.record["due_day"], 2);
    compare(
        &desk,
        &format!("restore {progress}\nday 1\nnext\nshow\nremember"),
    )?;
    println!(
        "Iced and stdio: exact deck + personal schedule matches after miss, restart and next-day recall."
    );
    Ok(())
}
