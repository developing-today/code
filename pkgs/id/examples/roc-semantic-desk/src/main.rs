//! One desktop shell for the semantic document subset in roc-world/Ui.roc.
//! ABI reference: renders `../../roc-world/Ui.roc` semantic documents from an
//! in-process Wasm guest via `id_roc_web_guest::Guest` (`../../roc-web-wasm/ABI.md`,
//! `../../roc-web-wasm/platform.roc`, 14 `web_*` exports + linear `memory`,
//! `web_abi_version() -> 1`; peer to `../../roc-world/ABI.md`).
use anyhow::{Context, Result, ensure};
use eframe::egui::{self, Color32, Key, RichText};
use id_roc_web_guest::Guest;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn parse(raw: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(raw).context("expected a semantic guest document")?;
    ensure!(
        v["kind"] == "semantic"
            && matches!(v["version"].as_u64(), Some(1 | 2))
            && v["root"].is_object(),
        "unsupported guest view, expected semantic version 1 or 2"
    );
    Ok(v)
}

struct Slot {
    guest: Guest,
    doc: Value,
    stopped: Option<String>,
}

impl Slot {
    fn open(bytes: &[u8]) -> Result<Self> {
        let mut guest = Guest::new(bytes)?;
        let doc = parse(&guest.view()?)?;
        Ok(Self {
            guest,
            doc,
            stopped: None,
        })
    }
    fn title(&self) -> &str {
        self.doc["title"].as_str().unwrap_or("Document")
    }
    fn send(&mut self, input: &str) -> Result<()> {
        self.guest.update(input)?;
        self.doc = parse(&self.guest.view()?)?;
        Ok(())
    }
}

#[derive(Default)]
struct Surface {
    drafts: HashMap<(String, String), String>,
    line: String,
    queued: Option<String>,
    #[cfg(test)]
    controls: HashMap<String, egui::Rect>,
}

fn entries(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

const INK: Color32 = Color32::from_rgb(31, 49, 70);
const SEA: Color32 = Color32::from_rgb(9, 95, 97);

impl Surface {
    fn button(&mut self, ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
        let response = ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
                .fill(SEA)
                .min_size(egui::vec2(80., 31.)),
        );
        #[cfg(test)]
        self.controls.insert(label.into(), response.rect);
        response.clicked()
    }

    fn command(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("F2");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.line)
                    .desired_width((ui.available_width() - 115.).max(130.))
                    .hint_text("Command for this guest")
                    .char_limit(16384),
            );
            if ui.input(|i| i.key_pressed(Key::F2)) {
                field.request_focus()
            }
            #[cfg(test)]
            self.controls.insert("Command".into(), field.rect);
            let ready = !self.line.trim().is_empty();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if self.button(ui, "Send", ready) || (ready && enter) {
                self.queued = Some(std::mem::take(&mut self.line));
            }
        });
    }

    fn render(&mut self, ui: &mut egui::Ui, doc: &Value) {
        let mut used = HashSet::new();
        self.node(ui, &doc["root"], &mut used);
        ui.horizontal_wrapped(|ui| {
            for a in entries(&doc["actions"]) {
                let id = string(a, "id");
                let label = string(a, "label");
                let action = string(a, "action");
                if id.is_empty()
                    || label.is_empty()
                    || action.is_empty()
                    || !used.insert(id.to_owned())
                {
                    continue;
                }
                if self.button(ui, label, a["disabled"] != true) {
                    self.queued = Some(action.to_owned());
                }
            }
        });
    }

    // Support flat text forms only. An unsupported control invalidates the
    // entire submission so we cannot silently send an incomplete form.
    fn form(&mut self, ui: &mut egui::Ui, node: &Value) {
        let a = &node["attrs"];
        let form = string(a, "form_id");
        let action = string(a, "action");
        let mut names = HashSet::new();
        let mut submit = None;
        let kids = entries(&node["children"]);
        let valid = kids.iter().all(|n| {
            let attrs = &n["attrs"];
            let name = string(attrs, "name");
            match string(n, "kind") {
                "field" => {
                    string(attrs, "kind") == "text" && !name.is_empty() && names.insert(name)
                }
                "button" if string(attrs, "action") == action && submit.is_none() => {
                    submit = Some(n);
                    true
                }
                _ => false,
            }
        });
        let Some(button) = submit.filter(|_| valid && !form.is_empty() && !action.is_empty())
        else {
            ui.colored_label(INK, "Unsupported form · submission unavailable");
            return;
        };
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            for n in kids.iter().filter(|n| n["kind"] == "field") {
                let field = &n["attrs"];
                let name = string(field, "name");
                let label = string(field, "label");
                let draft = self
                    .drafts
                    .entry((form.into(), name.into()))
                    .or_insert_with(|| string(field, "value").to_owned());
                let title = ui.label(label);
                let response = ui
                    .add_enabled(
                        field["disabled"] != true,
                        egui::TextEdit::singleline(draft)
                            .desired_width(f32::INFINITY)
                            .char_limit(131072),
                    )
                    .labelled_by(title.id);
                #[cfg(test)]
                self.controls.insert(label.into(), response.rect);
                #[cfg(not(test))]
                let _ = response;
            }
            if self.button(
                ui,
                string(button, "text"),
                button["attrs"]["disabled"] != true,
            ) {
                let mut values = serde_json::Map::new();
                for name in names {
                    let value = self
                        .drafts
                        .remove(&(form.into(), name.into()))
                        .unwrap_or_default();
                    values.insert(name.to_owned(), Value::String(value));
                }
                self.queued = Some(
                    json!({"kind":"submit","form_id":form,"action_id":action,"values":values})
                        .to_string(),
                );
                self.drafts.retain(|(id, _), _| id != form);
            }
        });
    }

    fn node(&mut self, ui: &mut egui::Ui, node: &Value, used: &mut HashSet<String>) {
        if let Some(s) = node.as_str() {
            ui.label(s);
            return;
        }
        let kind = string(node, "kind");
        let a = &node["attrs"];
        let title = string(a, "title");
        let text = string(node, "text");
        let children = entries(&node["children"]);
        let nested = |desk: &mut Self, ui: &mut egui::Ui, used: &mut HashSet<String>| {
            for (i, child) in children.iter().enumerate() {
                ui.push_id(i, |ui| desk.node(ui, child, used));
            }
        };
        ui.add_enabled_ui(a["disabled"] != true, |ui| match kind {
            "document" | "page" | "section" | "card" | "panel" | "list" | "toolbar" => {
                if !title.is_empty() {
                    ui.label(
                        RichText::new(title)
                            .strong()
                            .color(INK)
                            .size(if kind == "page" { 26. } else { 17. }),
                    );
                }
                if kind == "toolbar" {
                    ui.horizontal_wrapped(|ui| nested(self, ui, used));
                } else {
                    nested(self, ui, used)
                }
            }
            "heading" => {
                ui.heading(text);
            }
            "alert" | "status-bar" => {
                ui.label(RichText::new(text).color(SEA).strong());
            }
            "item" => {
                ui.label(format!("•  {text}"));
                nested(self, ui, used)
            }
            "text" => {
                if !text.is_empty() {
                    ui.label(text);
                }
                nested(self, ui, used)
            }
            "table" => {
                ui.strong(title);
                egui::ScrollArea::horizontal().show(ui, |ui| {
                    egui::Grid::new("cells")
                        .striped(true)
                        .spacing([16., 10.])
                        .show(ui, |ui| {
                            for row in children {
                                if row["kind"] != "row" {
                                    ui.label("Unsupported row");
                                    ui.end_row();
                                    continue;
                                }
                                for cell in entries(&row["children"]) {
                                    if cell["kind"] != "cell" {
                                        ui.label("Unsupported cell");
                                        continue;
                                    }
                                    if cell["attrs"]["kind"] == "header" {
                                        ui.strong(string(cell, "text"));
                                    } else {
                                        ui.label(string(cell, "text"));
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });
            }
            "button" => {
                let action = string(a, "action");
                used.insert(action.to_owned());
                if self.button(ui, text, !action.is_empty()) {
                    self.queued = Some(action.to_owned());
                }
            }
            "form" => self.form(ui, node),
            _ => {
                let fallback = string(a, "fallback");
                ui.colored_label(INK, format!("Unsupported element · {kind}   {fallback}"));
            }
        });
    }
}

struct Desk {
    slots: Vec<Slot>,
    current: usize,
    surface: Surface,
    generation: u64,
    window_title: Option<String>,
}
impl Desk {
    fn new(slots: Vec<Slot>) -> Self {
        Self {
            slots,
            current: 0,
            surface: Surface::default(),
            generation: 0,
            window_title: None,
        }
    }
    fn switch(&mut self, ctx: &egui::Context) {
        self.current = (self.current + 1) % self.slots.len();
        self.generation += 1;
        self.surface = Surface::default();
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id)
            }
            m.data.clear();
        });
        ctx.output_mut(|out| out.commands.clear());
        ctx.request_repaint();
    }
    fn draw(&mut self, ctx: &egui::Context) {
        // Every viewport command requests another frame. Keep an idle desk idle.
        let title = self.slots[self.current].title();
        if self.window_title.as_deref() != Some(title) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("ID Desk · {title}")));
            self.window_title = Some(title.to_owned());
        }
        let mut switch = false;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .inner_margin(18)
                    .fill(Color32::from_rgb(246, 248, 249)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10., 7.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "ID DESK     /     {} of {}",
                            self.current + 1,
                            self.slots.len()
                        ))
                        .strong()
                        .color(SEA),
                    );
                    if self.slots.len() > 1 {
                        switch = ui.button("Next app   F6").clicked()
                            || ui.input(|i| i.key_pressed(Key::F6));
                    }
                });
                if switch {
                    return;
                }
                ui.separator();
                let slot = &self.slots[self.current];
                if let Some(e) = &slot.stopped {
                    ui.colored_label(Color32::DARK_RED, e);
                    return;
                }
                ui.push_id(self.generation, |ui| {
                    self.surface.command(ui);
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| self.surface.render(ui, &slot.doc));
                });
            });
        if switch {
            self.switch(ctx);
            return;
        }
        if let Some(input) = self.surface.queued.take() {
            let slot = &mut self.slots[self.current];
            if let Err(e) = slot.send(&input) {
                slot.stopped = Some(format!("Guest stopped. Reopen this module to retry. {e}"));
            }
            ctx.request_repaint();
        }
    }
}
impl eframe::App for Desk {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
}

fn main() -> Result<()> {
    let mut slots = Vec::new();
    for path in std::env::args_os().skip(1) {
        let bytes = std::fs::read(&path).with_context(|| format!("reading {path:?}"))?;
        slots.push(Slot::open(&bytes).with_context(|| format!("opening {path:?}"))?);
    }
    ensure!(
        !slots.is_empty(),
        "usage: id-semantic-desk GUEST.wasm [GUEST.wasm ...]"
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([780., 820.]),
        ..Default::default()
    };
    eframe::run_native(
        "ID Desk",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(Desk::new(slots)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod tests;
