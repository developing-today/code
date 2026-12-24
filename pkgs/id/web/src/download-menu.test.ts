/**
 * Tests for the download menu disclosure (#10449).
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { closeDownloadMenu, downloadMenuActions, isDownloadMenuOpen, toggleDownloadMenu } from "./download-menu";

function renderMenu(): { toggle: HTMLButtonElement; menu: HTMLElement } {
  document.body.innerHTML = `
    <span class="relative" id="download-dropdown">
      <button id="download-btn" aria-haspopup="true" aria-expanded="false" aria-controls="download-menu">dl</button>
      <span class="dropdown-menu" id="download-menu">
        <button data-dl-format="raw">raw</button>
        <button data-dl-format="json">pm json</button>
      </span>
    </span>
  `;
  return {
    toggle: document.getElementById("download-btn") as HTMLButtonElement,
    menu: document.getElementById("download-menu") as HTMLElement,
  };
}

beforeEach(() => {
  renderMenu();
});

afterEach(() => {
  document.body.innerHTML = "";
});

describe("download menu disclosure", () => {
  it("starts closed with aria-expanded=false", () => {
    expect(isDownloadMenuOpen()).toBe(false);
    expect(document.getElementById("download-btn")?.getAttribute("aria-expanded")).toBe("false");
  });

  it("toggle opens the menu and reports aria-expanded=true", () => {
    toggleDownloadMenu();
    expect(isDownloadMenuOpen()).toBe(true);
    expect(document.getElementById("download-btn")?.getAttribute("aria-expanded")).toBe("true");
  });

  it("toggle closes the menu again and reports aria-expanded=false", () => {
    toggleDownloadMenu();
    toggleDownloadMenu();
    expect(isDownloadMenuOpen()).toBe(false);
    expect(document.getElementById("download-btn")?.getAttribute("aria-expanded")).toBe("false");
  });

  it("close dismisses an open menu and reports that it was open", () => {
    toggleDownloadMenu();
    expect(closeDownloadMenu()).toBe(true);
    expect(isDownloadMenuOpen()).toBe(false);
    expect(document.getElementById("download-btn")?.getAttribute("aria-expanded")).toBe("false");
  });

  it("closing a closed menu is a no-op and does not steal focus", () => {
    const outside = document.createElement("button");
    document.body.appendChild(outside);
    outside.focus();

    expect(closeDownloadMenu(document, { restoreFocus: true })).toBe(false);
    expect(document.activeElement).toBe(outside);
  });

  it("restoreFocus returns focus to the toggle", () => {
    toggleDownloadMenu();
    (document.querySelector("[data-dl-format]") as HTMLElement).focus();

    closeDownloadMenu(document, { restoreFocus: true });
    expect(document.activeElement).toBe(document.getElementById("download-btn"));
  });

  describe("download menu actions (#26281)", () => {
    const hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    it("offers saved, current and ProseMirror-JSON as three distinct actions", () => {
      const actions = downloadMenuActions({ savedHash: hash, isProseMirror: true });
      expect(actions.map((a) => a.id)).toEqual(["saved", "current", "json"]);
      // Each action names a different source: the saved action is the blob
      // href with no API format, the buffer actions are API formats with
      // no href, so no action can serve another action's bytes.
      expect(actions[0]).toMatchObject({ format: null, href: `/blob/${hash}`, savedHash: hash });
      expect(actions[1]).toMatchObject({ format: "raw", href: null });
      expect(actions[2]).toMatchObject({ format: "json", href: null });
    });

    it("includes the saved hash in the saved-copy entry's label", () => {
      const [saved] = downloadMenuActions({ savedHash: hash, isProseMirror: true });
      expect(saved?.label).toContain(hash);
    });

    it("omits the saved action when the document has never been saved", () => {
      for (const savedHash of [null, undefined, "", "  "]) {
        const actions = downloadMenuActions({ savedHash, isProseMirror: true });
        expect(actions.map((a) => a.id)).toEqual(["current", "json"]);
      }
    });

    it("omits the JSON action for plain-text documents", () => {
      for (const isProseMirror of [false, undefined]) {
        const actions = downloadMenuActions({ savedHash: hash, isProseMirror });
        expect(actions.map((a) => a.id)).toEqual(["saved", "current"]);
      }
    });

    it("always offers the current buffer, even with no hash and no ProseMirror form", () => {
      expect(downloadMenuActions({}).map((a) => a.id)).toEqual(["current"]);
      expect(downloadMenuActions().map((a) => a.id)).toEqual(["current"]);
    });
  });

  describe("download menu disclosure (continued)", () => {
    it("does nothing when the page has no download menu", () => {
      document.body.innerHTML = "";
      expect(() => toggleDownloadMenu()).not.toThrow();
      expect(closeDownloadMenu(document, { restoreFocus: true })).toBe(false);
    });
  });
});
