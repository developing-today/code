import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createChecklistLocalization } from "../player/checklist-localization.mjs";

const localeRoot = new URL("../../id/apps/checklist/locales/", import.meta.url);
const [metadata, baseSource, overlaySource] = await Promise.all([
  readFile(new URL("catalogue.json", localeRoot), "utf8").then(JSON.parse),
  readFile(new URL("en-US.ftl", localeRoot), "utf8"),
  readFile(new URL("ar.example.ftl", localeRoot), "utf8"),
]);
const catalog = createChecklistLocalization({
  metadata, baseSource, overlaySource, appVersion: metadata.app_release,
});

test("packaged Checklist selection resolves release text and plural messages", () => {
  // Oracle: outputs are formatted directly from the package's FTL files and metadata.
  const english = catalog.resolve("en-US", "checklist-title", { name: "todo" });
  assert.equal(english.text, "Checklist: todo");
  assert.equal(english.appRelease, "0.1.0");
  assert.equal(catalog.resolve("ar", "checklist-title", { name: "todo" }).text, "قائمة التحقق: todo");
  assert.deepEqual([0, 1, 2, 3, 11, 100].map(count =>
    catalog.resolve("ar", "checklist-item-count", { count }).text),
  ["لا عناصر", "عنصر واحد", "عنصران", "3 عناصر", "11 عنصرًا", "100 عنصر"]);
});

test("missing and unsupported messages fall back to packaged English without translating protected help", () => {
  // Oracle: the selected overlay's missing key and an unsupported locale both resolve to the base.
  const missing = catalog.resolve("ar", "checklist-empty-state");
  assert.equal(missing.text, "No items yet");
  assert.equal(missing.status, "missing_message_fallback");
  assert.equal(missing.resolvedLocale, "en-US");
  const unsupported = catalog.resolve("fa", "checklist-title", { name: "todo" });
  assert.equal(unsupported.text, "Checklist: todo");
  assert.equal(unsupported.status, "unsupported_locale_fallback");
  const protectedHelp = catalog.resolve("ar", "checklist-command-hint");
  assert.equal(protectedHelp.text, "Commands: add, tick, edit");
  assert.equal(protectedHelp.status, "packaged");
});

test("catalogue release mismatch fails closed", () => {
  // Oracle: a translation bundle is usable only with the exact packaged guest release.
  assert.throws(() => createChecklistLocalization({
    metadata, baseSource, overlaySource, appVersion: "0.2.0",
  }), /does not match/);
});
