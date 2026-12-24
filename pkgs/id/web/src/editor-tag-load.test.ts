import { describe, expect, it } from "vitest";
import { createEditorTagLoadGuard } from "./editor-tag-load";

describe("editor tag request ownership", () => {
  it("drops late completions after navigation, including back to the same file", () => {
    let panel = { dataset: { filename: "first%20file" } };
    const begin = createEditorTagLoadGuard(() => panel);
    const first = begin("first file");
    expect(first?.()).toBe(true);
    panel = { dataset: { filename: "next" } };
    expect(first?.()).toBe(false);
    panel = { dataset: { filename: "first%20file" } };
    expect(first?.()).toBe(false);
    expect(begin("first file")?.()).toBe(true);
  });

  it("only allows the newest response for one panel", () => {
    const panel = { dataset: { filename: "same" } };
    const begin = createEditorTagLoadGuard(() => panel);
    const older = begin("same");
    expect(begin("elsewhere")).toBeNull();
    expect(older?.()).toBe(true);
    const newer = begin("same");
    expect(older?.()).toBe(false);
    expect(newer?.()).toBe(true);
  });

  it("fails closed after in-place filename changes or malformed state", () => {
    const panel = { dataset: { filename: "one" } };
    const begin = createEditorTagLoadGuard(() => panel);
    const one = begin("one");
    panel.dataset.filename = "two";
    expect(one?.()).toBe(false);
    panel.dataset.filename = "%E0";
    expect(begin("two")).toBeNull();
    expect(createEditorTagLoadGuard(() => null)("one")).toBeNull();
  });
});
