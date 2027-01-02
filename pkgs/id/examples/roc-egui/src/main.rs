//! Native Rust study desk for ID's unchanged Study Cards WebAssembly guest.
//! ABI reference: drives an in-process Wasm guest via `id_roc_web_guest::Guest`
//! (`../../roc-web-wasm/ABI.md`, `../../roc-web-wasm/platform.roc`, 14 `web_*`
//! exports + linear `memory`, `web_abi_version() -> 1`; peer to
//! `../../roc-world/ABI.md`).

use anyhow::{Context, Result, ensure};
use eframe::egui::{self, Color32, RichText};
use id_roc_web_guest::Guest;
use serde_json::{Value, json};

const STARTER: &str = include_str!("../../../apps/study/examples/si-prefixes.json");
const INK: Color32 = Color32::from_rgb(20, 45, 63);
const TEAL: Color32 = Color32::from_rgb(9, 98, 91);

struct Desk {
    guest: Guest,
    state: Value,
    is_study: bool,
    app_title: String,
    view_text: String,
    command_input: String,
    front: String,
    back: String,
    transfer: String,
    error: Option<String>,
    #[cfg(test)]
    buttons: std::collections::HashMap<String, egui::Rect>,
}

impl Desk {
    fn new(bytes: &[u8]) -> Result<Self> {
        let mut guest = Guest::new(bytes)?;
        let state = guest.records().unwrap_or(Value::Null);
        let is_study = state["app_id"] == "study";
        let app_title = if is_study {
            "Study Cards".to_owned()
        } else {
            state["app_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Universal App")
                .to_owned()
        };
        let view_text = guest.view().unwrap_or_default();
        Ok(Self {
            guest,
            state,
            is_study,
            app_title,
            view_text,
            command_input: String::new(),
            front: String::new(),
            back: String::new(),
            transfer: String::new(),
            error: None,
            #[cfg(test)]
            buttons: Default::default(),
        })
    }

    fn action(&mut self, command: &str) {
        if self.error.is_some() {
            return;
        }
        if let Err(e) = self.guest.update(command) {
            self.error = Some(format!("Guest stopped. Reopen to retry. {e}"));
            return;
        }
        if self.is_study {
            match self.guest.records() {
                Ok(record) => self.state = record,
                Err(e) => {
                    self.error = Some(format!("Guest stopped. Reopen to retry. {e}"));
                    return;
                }
            }
        } else {
            self.state = self.guest.records().unwrap_or(Value::Null);
        }
        if let Ok(view) = self.guest.view() {
            self.view_text = view;
        }
    }

    fn text(&self, name: &str) -> &str {
        self.state[name].as_str().unwrap_or_default()
    }

    fn button(&mut self, ui: &mut egui::Ui, name: &str, enabled: bool, primary: bool) -> bool {
        let label = RichText::new(name)
            .strong()
            .color(if primary { Color32::WHITE } else { INK });
        let button = egui::Button::new(label)
            .min_size(egui::vec2(94., 38.))
            .fill(if primary {
                TEAL
            } else {
                Color32::from_rgb(222, 235, 236)
            });
        let response = ui.add_enabled(enabled, button);
        #[cfg(test)]
        self.buttons.insert(name.into(), response.rect);
        response.clicked()
    }

    fn review(&mut self, ui: &mut egui::Ui) {
        let day = self.state["day"].as_u64().unwrap_or_default();
        let due = self.state["due_today"].as_u64().unwrap_or_default();
        let has_card = self.state["card_id"].is_string();
        let visible = self.state["revealed"] == true;
        let ready = has_card && visible && self.state["due_day"].as_u64().is_some_and(|n| n <= day);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "Day {day}     ·     {} cards     ·     {due} due",
                    self.state["cards"]
                ))
                .strong()
                .color(TEAL),
            );
            if self.button(ui, "Advance day", day < 365_000, false) {
                self.action(&format!("day {}", day + 1));
            }
        });
        ui.add_space(14.);
        egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(22)
            .corner_radius(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if !has_card {
                    ui.label(
                        RichText::new("Choose a starting point")
                            .size(24.)
                            .color(INK),
                    );
                    ui.label("Try three metric conversions or add your own cards below.");
                    if self.button(ui, "Load practice deck", true, true) {
                        self.action(&format!("import {}", STARTER.trim()));
                    }
                    return;
                }
                ui.label(
                    RichText::new(format!("PROMPT      /      BOX {}", self.state["box"]))
                        .strong()
                        .color(TEAL),
                );
                ui.label(RichText::new(self.text("front")).size(26.).color(INK));
                ui.add_space(16.);
                ui.separator();
                ui.add_space(12.);
                if visible {
                    ui.label(RichText::new(self.text("answer")).size(23.).color(TEAL));
                } else {
                    ui.label("Try to recall the answer before revealing it.");
                }
                ui.add_space(15.);
                ui.horizontal_wrapped(|ui| {
                    if self.button(
                        ui,
                        if visible {
                            "Hide answer"
                        } else {
                            "Reveal answer"
                        },
                        true,
                        !visible,
                    ) {
                        self.action("show");
                    }
                    if self.button(ui, "Remembered", ready, true) {
                        self.action("remember");
                    }
                    if self.button(ui, "Missed", ready, false) {
                        self.action("miss");
                    }
                    if self.button(ui, "Next due", due > 0, false) {
                        self.action("next");
                    }
                });
            });
        ui.add_space(12.);
        ui.label(RichText::new(self.text("last_msg")).monospace().color(INK));
    }

    fn compose(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.);
        ui.heading("Add a card");
        ui.add(
            egui::TextEdit::singleline(&mut self.front)
                .hint_text("Question")
                .char_limit(2048)
                .desired_width(f32::INFINITY),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.back)
                .hint_text("Answer")
                .char_limit(2048)
                .desired_width(f32::INFINITY),
        );
        let ready = !self.front.trim().is_empty() && !self.back.trim().is_empty();
        if self.button(ui, "Add card", ready, false) {
            self.action(&json!({"kind":"submit","action_id":"add_card","values":{"front":self.front,"back":self.back}}).to_string());
            if self.text("last_msg").starts_with("ADDED") {
                self.front.clear();
                self.back.clear();
            }
        }
        ui.add_space(8.);
        ui.label("This session lives in memory. Export both documents before closing.");
        egui::CollapsingHeader::new("Exchange a deck or private progress").show(ui, |ui| {
            ui.label("A deck includes answers. Share it separately from personal review dates.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Export deck").clicked() {
                    self.transfer = self.text("deck_export").to_owned();
                }
                if ui.button("Export private progress").clicked() {
                    self.transfer = self.text("progress_export").to_owned();
                }
                if ui.button("Clear text").clicked() {
                    self.transfer.clear();
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut self.transfer)
                    .hint_text("Paste or select JSON")
                    .desired_width(f32::INFINITY)
                    .desired_rows(4)
                    .char_limit(131_072),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Replace deck").clicked() {
                    self.action(&format!("import {}", self.transfer.trim()));
                    if self.text("last_msg").starts_with("IMPORTED") {
                        self.transfer.clear();
                    }
                }
                if ui.button("Restore private progress").clicked() {
                    self.action(&format!("restore {}", self.transfer.trim()));
                    if self.text("last_msg").starts_with("RESTORED") {
                        self.transfer.clear();
                    }
                }
            });
        });
    }

    fn universal_actions(&self) -> Vec<(String, String)> {
        let mut actions = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        if let Ok(doc) = serde_json::from_str::<Value>(&self.view_text)
            && let Some(items) = doc.get("actions").and_then(Value::as_array)
        {
            for item in items {
                let Some(cmd) = item.get("action").and_then(Value::as_str) else {
                    continue;
                };
                let cmd = cmd.trim();
                if cmd.is_empty() || !seen.insert(cmd.to_owned()) {
                    continue;
                }
                let label = item
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(cmd);
                actions.push((label.to_owned(), cmd.to_owned()));
            }
        }
        for (label, cmd) in [("Help", "help"), ("Reset", "reset")] {
            if seen.insert(cmd.to_owned()) {
                actions.push((label.to_owned(), cmd.to_owned()));
            }
        }
        actions
    }

    fn universal(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .fill(Color32::WHITE)
            .inner_margin(16)
            .corner_radius(10)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(if self.view_text.is_empty() {
                        "(empty view)"
                    } else {
                        &self.view_text
                    })
                    .monospace()
                    .color(INK),
                );
            });
        ui.add_space(10.);
        let actions = self.universal_actions();
        ui.horizontal_wrapped(|ui| {
            for (label, cmd) in actions {
                if self.button(ui, &label, true, false) {
                    self.action(&cmd);
                }
            }
        });
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let input_resp = ui.add(
                egui::TextEdit::singleline(&mut self.command_input)
                    .hint_text("Enter command…")
                    .char_limit(2048)
                    .desired_width(ui.available_width() - 108.),
            );
            let submitted =
                input_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = self.button(ui, "Send", !self.command_input.trim().is_empty(), true);
            if (submitted || clicked) && !self.command_input.trim().is_empty() {
                let cmd = self.command_input.trim().to_owned();
                self.command_input.clear();
                self.action(&cmd);
            }
        });
    }

    fn draw(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(244, 248, 247))
                    .inner_margin(22),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10., 9.);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new(&self.app_title).size(30.).strong().color(INK));
                    if let Some(e) = &self.error {
                        ui.colored_label(Color32::DARK_RED, e);
                        return;
                    }
                    if self.is_study {
                        self.review(ui);
                        self.compose(ui);
                    } else {
                        self.universal(ui);
                    }
                });
            });
    }
}
impl eframe::App for Desk {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx);
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args
        .next()
        .context("usage: id-study-egui PATH/TO/app-web.wasm")?;
    ensure!(
        args.next().is_none(),
        "expected exactly one WebAssembly guest module path"
    );
    let bytes = std::fs::read(path)?;
    let app = Desk::new(&bytes)?;
    let window_title = format!("ID · {}", app.app_title);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([680., 760.])
            .with_min_inner_size([330., 410.]),
        ..Default::default()
    };
    eframe::run_native(
        &window_title,
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests;
