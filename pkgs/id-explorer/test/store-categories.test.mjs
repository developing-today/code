import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const PKG_DIR = resolve(import.meta.dirname, "..");

function loadStoreCategorizer() {
  const src = readFileSync(resolve(PKG_DIR, "store/store.mjs"), "utf8");
  const sectionsMatch = src.match(/const sections = new Map\((\[[\s\S]*?\])\.flatMap/);
  assert.ok(sectionsMatch, "Could not locate sections definition in store/store.mjs");

  const sectionEntries = new Function(`return ${sectionsMatch[1]};`)();
  const seen = new Map();
  const duplicates = [];
  const sections = new Map();
  for (const [label, names] of sectionEntries) {
    for (const id of names.split(/\s+/).filter(Boolean)) {
      if (seen.has(id)) duplicates.push({ id, first: seen.get(id), second: label });
      seen.set(id, label);
      sections.set(id, label);
    }
  }

  function category(x) {
    if (x.namespace && x.namespace !== "id") return "Community";
    if (x.kind === "platform") return "Platforms";
    if (x.kind === "cartridge-machine") return "Cartridge machines";
    if (x.kind === "fixture-subset") return "Examples & Fixtures";
    const mapped = sections.get(x.id);
    if (mapped) return mapped;
    if (x.category === "game" || x.category === "simulation") return "Games";
    if (x.category === "social") return "Social";
    return x.id.endsWith("-viewer") ? "Viewers" : "Tools";
  }

  return { sections, duplicates, category };
}

test("store.mjs sections map has zero duplicate app IDs across categories", () => {
  const { duplicates } = loadStoreCategorizer();
  assert.deepEqual(duplicates, []);
});

test("Examples & Fixtures holds verified reference/first-slice apps and excludes flagships", () => {
  const { sections, category } = loadStoreCategorizer();
  const packaged = JSON.parse(readFileSync(resolve(PKG_DIR, "src/packaged.json"), "utf8"));
  const byId = new Map(packaged.map((entry) => [entry.id, entry]));

  for (const id of ["burrow", "colony", "cells", "orbit"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected ${id} in packaged.json`);
    assert.equal(category(entry), "Examples & Fixtures", `Expected ${id} under Examples & Fixtures`);
  }

  assert.equal(category(byId.get("lounge")), "Social", "Expected graduated lounge under Social");
  for (const id of ["aquarium-stocking", "launchpad"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected ${id} in packaged.json`);
    assert.equal(category(entry), "Tools", `Expected graduated ${id} under Tools`);
  }

  for (const id of ["checklist", "obsidian", "notebook", "bookmarks"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected flagship ${id} in packaged.json`);
    assert.equal(category(entry), "Notes & work", `Expected flagship ${id} under Notes & work`);
  }

  for (const id of ["chess", "shogi", "checkers", "sokoban"]) {
    const entry = byId.get(id);
    assert.ok(entry, `Expected flagship game ${id} in packaged.json`);
    assert.equal(category(entry), "Games", `Expected flagship game ${id} under Games`);
  }
  assert.equal(sections.get("driftline"), "Games", "Expected live game driftline under Games");

  const valid = new Set([
    "Cartridge machines",
    "Community",
    "Examples & Fixtures",
    "Files & graphs",
    "Games",
    "Notes & work",
    "Platforms",
    "Social",
    "Tools",
    "Viewers",
  ]);
  for (const entry of packaged) {
    const cat = category(entry);
    assert.ok(valid.has(cat), `Unexpected category "${cat}" for ${entry.id}`);
  }
  assert.equal(category({ id: "chip-8", namespace: "id", kind: "cartridge-machine" }), "Cartridge machines");
  assert.equal(category({ id: "wasm-4", namespace: "id", kind: "cartridge-machine" }), "Cartridge machines");
  assert.equal(category({ id: "flock-roc", namespace: "id", kind: "fixture-subset" }), "Examples & Fixtures");
  assert.equal(category({ id: "roc-world", namespace: "id", kind: "platform" }), "Platforms");
});
