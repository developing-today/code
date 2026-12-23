import { expect, it, vi } from "vitest";
import { renderWorldDocuments } from "./world-documents-list";

it("keeps a 5,000-document library bounded and opens the focused document", () => {
  const root = document.createElement("div");
  document.body.append(root);
  try {
    const open = vi.fn();
    const names = Array.from({ length: 5000 }, (_, index) => `document-${index}`);
    renderWorldDocuments(root, names, open);
    const rows = () => [...root.querySelectorAll("button")];
    const press = (key: string) => document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
    );
    expect(rows().length).toBeLessThanOrEqual(13);
    expect(rows()[0]?.textContent).toBe("document-0");
    root.focus();
    press("ArrowDown");
    expect(document.activeElement?.textContent).toBe("document-0");

    root.scrollTop = 16000;
    root.dispatchEvent(new Event("scroll"));
    expect(rows().length).toBeLessThanOrEqual(14);
    expect(rows().some(row => row.textContent === "document-500")).toBe(true);
    expect(document.activeElement?.textContent).toBe("document-0");

    press("End");
    expect(document.activeElement?.textContent).toBe("document-4999");
    (document.activeElement as HTMLButtonElement).click();
    expect(open).toHaveBeenCalledExactlyOnceWith("document-4999");
    press("ArrowUp");
    expect(document.activeElement?.textContent).toBe("document-4998");
    press("Home");
    expect(document.activeElement?.textContent).toBe("document-0");
    expect(rows().length).toBeLessThanOrEqual(13);

    renderWorldDocuments(root, ["small-a", "small-b"], open);
    expect(rows().map(row => row.textContent)).toEqual(["small-a", "small-b"]);
    expect(root.getAttribute("tabindex")).toBeNull();
    expect(root.onscroll).toBeNull();
    expect(root.onkeydown).toBeNull();
  } finally {
    root.remove();
  }
});

it("supports PageDown/PageUp navigation and ignores malformed keydown targets or negative scrollTop", () => {
  const root = document.createElement("div");
  document.body.append(root);
  try {
    const open = vi.fn();
    const names = Array.from({ length: 200 }, (_, index) => `doc-${index}`);
    renderWorldDocuments(root, names, open);
    const press = (key: string) => document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
    );

    root.focus();
    press("ArrowDown");
    expect(document.activeElement?.textContent).toBe("doc-0");

    press("PageDown");
    expect(document.activeElement?.textContent).toBe("doc-8");
    press("PageUp");
    expect(document.activeElement?.textContent).toBe("doc-0");

    // Negative rubber-band overscroll must clamp to row 0 without blanking rows.
    root.scrollTop = -128;
    root.dispatchEvent(new Event("scroll"));
    expect(root.querySelectorAll("button").length).toBeGreaterThan(0);

    // A button with an empty documentIndex must not coerce Number("") -> 0.
    const orphan = document.createElement("button");
    orphan.dataset.documentIndex = "";
    root.append(orphan);
    orphan.focus();
    const event = new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true });
    orphan.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(orphan);
  } finally {
    root.remove();
  }
});
