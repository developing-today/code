//! A keyboard-first Iced review window for the unchanged Study Cards Wasm.
//!
//! Hosts `study-web.wasm` via `id_roc_web_guest::Guest`; invokes no raw Wasm
//! guest ABI exports directly (see `../../roc-web-wasm/ABI.md` for ABI v1).
use anyhow::{Context, Result, ensure};
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Element, Fill, Subscription, Task, Theme, clipboard, keyboard};
use id_roc_web_guest::Guest;
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
enum Action {
    Next,
    Reveal,
    Miss,
    Remember,
    Day,
    CopyDeck,
    CopyProgress,
}

#[derive(Clone, Debug)]
enum Message {
    Button(u64, Action),
    Key(Action),
}

struct Study {
    guest: Guest,
    record: Value,
    revision: u64,
    error: Option<String>,
}

impl Study {
    fn open(wasm: &[u8], deck: &str, progress: Option<&str>) -> Result<Self> {
        let mut guest = Guest::new(wasm)?;
        ensure!(
            guest.records()?["app_id"] == "study",
            "expected a Study Cards guest"
        );
        guest.update(&format!("import {}", deck.trim()))?;
        let mut record = guest.records()?;
        ensure!(
            record["last_msg"]
                .as_str()
                .unwrap_or("")
                .starts_with("IMPORTED"),
            "invalid deck: {}",
            record["last_msg"]
        );
        ensure!(
            record["cards"].as_u64().unwrap_or(0) > 0,
            "choose a nonempty deck"
        );
        if let Some(history) = progress {
            guest.update(&format!("restore {}", history.trim()))?;
            record = guest.records()?;
            ensure!(
                record["last_msg"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("RESTORED"),
                "invalid progress: {}",
                record["last_msg"]
            );
        }
        Ok(Self {
            guest,
            record,
            revision: 0,
            error: None,
        })
    }

    fn field(&self, name: &str) -> &str {
        self.record[name].as_str().unwrap_or_default()
    }

    fn enabled(&self, action: Action) -> bool {
        let day = self.record["day"].as_u64().unwrap_or_default();
        match action {
            Action::Remember | Action::Miss => {
                self.record["revealed"] == true
                    && self.record["due_day"]
                        .as_u64()
                        .is_some_and(|due| due <= day)
            }
            Action::Next => self.record["due_today"].as_u64().unwrap_or_default() > 0,
            Action::Day => day < 365_000,
            _ => true,
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        if self.error.is_some() {
            return Task::none();
        }
        let action = match msg {
            Message::Button(generation, _) if generation != self.revision => return Task::none(),
            Message::Button(_, a) | Message::Key(a) => a,
        };
        if !self.enabled(action) {
            return Task::none();
        }
        let command = match action {
            Action::Next => "next".to_owned(),
            Action::Reveal => "show".to_owned(),
            Action::Miss => "miss".to_owned(),
            Action::Remember => "remember".to_owned(),
            Action::Day => format!(
                "day {}",
                self.record["day"].as_u64().unwrap_or_default() + 1
            ),
            Action::CopyDeck => return clipboard::write(self.field("deck_export").to_owned()),
            Action::CopyProgress => {
                return clipboard::write(self.field("progress_export").to_owned());
            }
        };
        match self
            .guest
            .update(&command)
            .and_then(|()| self.guest.records())
        {
            Ok(record) => {
                self.record = record;
                self.revision += 1;
            }
            Err(e) => self.error = Some(format!("Guest stopped. Reopen your files to retry. {e}")),
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        if let Some(error) = &self.error {
            return container(text(error.as_str())).padding(24).into();
        }
        let control = |label: &'static str, action: Action| {
            button(text(label).size(16)).padding(12).on_press_maybe(
                self.enabled(action)
                    .then_some(Message::Button(self.revision, action)),
            )
        };
        let revealed = self.record["revealed"] == true;
        let answer = if revealed {
            self.field("answer")
        } else {
            "Recall the answer, then press R."
        };
        let body = column![
            text("STUDY CARDS    /    PRACTICE").size(15),
            text(format!("Day {}    ·    {} due    ·    {} cards", self.record["day"],self.record["due_today"],self.record["cards"])).size(21),
            container(column![
                text(self.field("front")).size(28),
                text(answer).size(21),
            ].spacing(22)).padding(22).width(Fill).style(container::rounded_box),
            row![
                control(if revealed {"R   Hide"} else {"R   Reveal"},Action::Reveal),
                control("M   Missed", Action::Miss),
                control("K   Remembered",Action::Remember),
            ].spacing(10),
            row![
                control("N   Next due",Action::Next),
                control("D   Advance day",Action::Day),
            ].spacing(10),
            text(self.field("last_msg")).size(15),
            text("Save before closing").size(20),
            text("Paste each copy into a separate file. The deck includes answers. Keep personal progress private. Clipboard history may retain copies.").size(15),
            row![
                control("C   Copy deck",Action::CopyDeck),
                control("S   Copy progress",Action::CopyProgress),
            ].spacing(10),
        ].spacing(16).padding(28).width(Fill);
        scrollable(body).into()
    }
}

fn keys(_: &Study) -> Subscription<Message> {
    // Release events avoid auto-repeat when a user holds a key down.
    keyboard::on_key_release(|key, modifiers| {
        if !modifiers.is_empty() {
            return None;
        }
        let keyboard::Key::Character(c) = key else {
            return None;
        };
        Some(Message::Key(match c.as_str() {
            "n" => Action::Next,
            "r" => Action::Reveal,
            "m" => Action::Miss,
            "k" => Action::Remember,
            "d" => Action::Day,
            "c" => Action::CopyDeck,
            "s" => Action::CopyProgress,
            _ => return None,
        }))
    })
}

fn main() -> Result<()> {
    let paths: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        (2..=3).contains(&paths.len()),
        "usage: id-study-iced STUDY.wasm DECK.json [PROGRESS.json]"
    );
    let wasm = std::fs::read(&paths[0]).context("read Study Cards module")?;
    let deck = std::fs::read_to_string(&paths[1]).context("read deck")?;
    let progress = paths
        .get(2)
        .map(std::fs::read_to_string)
        .transpose()
        .context("read progress")?;
    let app = Study::open(&wasm, &deck, progress.as_deref())?;
    iced::application("ID Study Cards - Iced", Study::update, Study::view)
        .subscription(keys)
        .theme(|_| Theme::Dark)
        .window(iced::window::Settings {
            size: iced::Size::new(640., 700.),
            min_size: Some(iced::Size::new(510., 400.)),
            ..Default::default()
        })
        .run_with(move || (app, Task::none()))
        .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests;
