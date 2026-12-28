import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_MARK_COLOR,
  MARK_COLORS,
  getCurrentTabMarkColor,
  getMarkColor,
  initMarkColor,
  isValidMarkColor,
  markAssetUrl,
  setMarkColor,
  type MarkColor,
} from "./mark-color";

/**
 * Oracles for the mark color preference:
 *  - default: with no stored preference, the active colorway is green.
 *  - resolution: each of the eight options resolves to its own asset path.
 *  - restart: a stored choice is what a fresh load (initMarkColor) applies.
 *  - rejection: unknown stored values fall back to the green default.
 */
describe("mark color preference", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute("data-mark-color");
    document.body.innerHTML = "";
  });

  it("defaults to green with no stored preference (oracle: default)", () => {
    expect(DEFAULT_MARK_COLOR).toBe("green");
    expect(getMarkColor()).toBe("green");
    initMarkColor();
    expect(document.documentElement.getAttribute("data-mark-color")).toBe("green");
  });

  it("resolves each option to its own asset path (oracle: resolution)", () => {
    expect(MARK_COLORS).toEqual([
      "green",
      "cyan",
      "orange",
      "purple",
      "red",
      "yellow",
      "pink",
      "white",
    ]);
    const urls = new Set<string>();
    for (const color of MARK_COLORS) {
      expect(isValidMarkColor(color)).toBe(true);
      expect(markAssetUrl(color)).toBe(`/assets/mark-${color}.png`);
      urls.add(markAssetUrl(color));
    }
    expect(urls.size).toBe(MARK_COLORS.length);
  });

  it("survives a restart: a stored choice is applied on init (oracle: restart)", () => {
    for (const color of MARK_COLORS) {
      localStorage.clear();
      setMarkColor(color);
      // Simulate a fresh page load: DOM state resets, storage persists.
      document.documentElement.removeAttribute("data-mark-color");
      expect(getMarkColor()).toBe(color);
      initMarkColor();
      expect(document.documentElement.getAttribute("data-mark-color")).toBe(color);
      expect(getCurrentTabMarkColor()).toBe(color);
    }
  });

  it("falls back to green for an unknown stored value (oracle: rejection)", () => {
    localStorage.setItem("id-mark-color", "chartreuse");
    expect(getMarkColor()).toBe("green");
    initMarkColor();
    expect(document.documentElement.getAttribute("data-mark-color")).toBe("green");
  });

  it("swaps every rendered mark image when the color changes (oracle: recolor)", () => {
    document.body.innerHTML = `
      <img data-mark-img src="/assets/mark-green.png" alt="">
      <img data-mark-img src="/assets/mark-green.png" alt="">
      <img src="/assets/other.png" alt="">`;
    setMarkColor("purple");
    const srcs = Array.from(document.querySelectorAll("img")).map((img) =>
      img.getAttribute("src"),
    );
    expect(srcs).toEqual(["/assets/mark-purple.png", "/assets/mark-purple.png", "/assets/other.png"]);
  });

  it("marks the active settings button pressed (oracle: recolor)", () => {
    document.body.innerHTML = MARK_COLORS.map(
      (color) => `<button class="mark-btn" data-mark-color="${color}"></button>`,
    ).join("");
    setMarkColor("pink" as MarkColor);
    for (const button of document.querySelectorAll("button.mark-btn")) {
      expect(button.getAttribute("aria-pressed")).toBe(
        String(button.getAttribute("data-mark-color") === "pink"),
      );
    }
  });
});
