import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { bindFileListKeyboard, bindFileSearch, fileListUrl } from "./file-browser";

beforeEach(() => {
  vi.useFakeTimers();
  window.history.replaceState(null, "", "/files?page=3&per_page=50");
  document.body.innerHTML = `
    <div id="file-filter">
      <input id="file-search" value="a+b" />
      <input type="checkbox" id="show-deleted" checked />
      <form><input type="hidden" name="search" value="stale" />
        <select id="file-sort"><option value="uploaded">time</option></select>
        <input id="file-origin" value="node" />
      </form>
    </div>
    <div id="file-list-content"><a data-page-nav="/api/files?page=4&per_page=50&search=old">Next</a></div>`;
});

afterEach(() => {
  vi.useRealTimers();
  window.history.replaceState(null, "", "/");
  document.body.replaceChildren();
});

// Oracle: the displayed controls supply filters, the requested page supplies
// only pagination, and detached views may not emit any more work.
describe("file browser", () => {
  it("exposes keyboard links and keeps live filters through paging and reconnect", () => {
    bindFileSearch(vi.fn());
    const link = document.querySelector("a")!;
    expect(link.search).toBe("?search=a%2Bb&show_deleted=true&sort=uploaded&origin=node&page=4&per_page=50");
    expect(fileListUrl()).toBe(
      "/api/files?search=a%2Bb&show_deleted=true&sort=uploaded&origin=node&page=3&per_page=50",
    );
  });

  it("responds to paste and mobile input once, then cancels pending work on exit", () => {
    const load = vi.fn();
    const unbind = bindFileSearch(load);
    const input = document.querySelector<HTMLInputElement>("#file-search")!;
    input.value = "pasted text";
    input.dispatchEvent(new Event("input"));
    input.dispatchEvent(new Event("input"));
    vi.advanceTimersByTime(300);
    expect(load).toHaveBeenCalledExactlyOnceWith(
      "/api/files?search=pasted+text&show_deleted=true&sort=uploaded&origin=node",
    );
    input.dispatchEvent(new Event("input"));
    unbind();
    vi.advanceTimersByTime(300);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("gives the file list listbox semantics, roving tabindex and arrow/Home/End navigation (#26257)", () => {
    document.body.innerHTML = `
      <div id="file-list-content"><ul>
        <li class="file-item" data-name="alpha.md"><a href="/edit/alpha.md">alpha.md</a></li>
        <li class="file-item" data-name="beta.md"><a href="/edit/beta.md">beta.md</a></li>
        <li class="file-item" data-name="gamma.md"><a href="/edit/gamma.md">gamma.md</a></li>
      </ul></div>`;
    window.history.replaceState(null, "", "/files");
    const unbind = bindFileListKeyboard();
    const list = document.querySelector("ul")!;
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".file-item"));
    expect(list.getAttribute("role")).toBe("listbox");
    expect(rows.map((r) => r.getAttribute("role"))).toEqual(["option", "option", "option"]);
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["true", "false", "false"]);
    expect(rows.map((r) => r.tabIndex)).toEqual([0, -1, -1]);
    // The current folder is announced for screen readers.
    expect(document.getElementById("file-list-live")?.getAttribute("aria-live")).toBe("polite");
    expect(document.getElementById("file-list-live")?.textContent).toContain("alpha.md");

    const key = (k: string) =>
      rows[Number(rows.findIndex((r) => r.getAttribute("aria-selected") === "true"))].dispatchEvent(
        new KeyboardEvent("keydown", { key: k, bubbles: true }),
      );
    key("ArrowDown");
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["false", "true", "false"]);
    expect(rows.map((r) => r.tabIndex)).toEqual([-1, 0, -1]);
    expect(document.activeElement).toBe(rows[1]);
    expect(document.getElementById("file-list-live")?.textContent).toContain("beta.md");
    key("End");
    expect(document.activeElement).toBe(rows[2]);
    key("ArrowDown"); // clamps at the last row
    expect(document.activeElement).toBe(rows[2]);
    key("Home");
    expect(document.activeElement).toBe(rows[0]);
    key("ArrowUp"); // clamps at the first row
    expect(document.activeElement).toBe(rows[0]);
    unbind();
  });

  it("updates only the old and new rows during keyboard selection changes", () => {
    const rowsHtml = Array.from(
      { length: 200 },
      (_, i) => `<li class="file-item" data-name="file-${i}"><a href="/edit/${i}">file-${i}</a></li>`,
    ).join("");
    document.body.innerHTML = `<div id="file-list-content"><ul>${rowsHtml}</ul></div>`;
    const unbind = bindFileListKeyboard();
    const list = document.querySelector("ul")!;
    const firstRow = list.querySelector<HTMLElement>(".file-item")!;
    const observer = new MutationObserver(() => {});
    observer.observe(list, {
      subtree: true,
      attributes: true,
      attributeFilter: ["role", "aria-selected", "tabindex"],
    });

    firstRow.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(observer.takeRecords()).toHaveLength(4);
    observer.disconnect();
    unbind();
  });

  it("activates the active row with Enter/Space and finds rows by type-ahead (#26257)", () => {
    document.body.innerHTML = `
      <div id="file-list-content"><ul>
        <li class="file-item" data-name="alpha.md"><a href="/edit/alpha.md">alpha.md</a></li>
        <li class="file-item" data-name="beta.md"><a href="/edit/beta.md">beta.md</a></li>
        <li class="file-item" data-name="gamma.md"><a href="/edit/gamma.md">gamma.md</a></li>
      </ul></div>`;
    const unbind = bindFileListKeyboard();
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".file-item"));
    const clicks: string[] = [];
    for (const r of rows) {
      r.querySelector("a")!.addEventListener("click", (e) => {
        e.preventDefault();
        clicks.push(r.getAttribute("data-name")!);
      });
    }
    rows[0].dispatchEvent(new KeyboardEvent("keydown", { key: "g", bubbles: true }));
    expect(document.activeElement).toBe(rows[2]);
    rows[2].dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(clicks).toEqual(["gamma.md"]);
    rows[2].dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
    rows[1].dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
    expect(clicks).toEqual(["gamma.md", "beta.md"]);
    unbind();
  });

  it("applies a native sort form with current search and deleted state", () => {
    bindFileSearch(vi.fn());
    const form = document.querySelector("form")!;
    const data = new FormData(form);
    form.dispatchEvent(Object.assign(new Event("formdata"), { formData: data }));
    expect(data.get("search")).toBe("a+b");
    expect(data.get("show_deleted")).toBe("true");
    document.querySelector<HTMLInputElement>("#show-deleted")!.checked = false;
    document.querySelector<HTMLInputElement>("#file-search")!.value = "";
    form.dispatchEvent(Object.assign(new Event("formdata"), { formData: data }));
    expect(data.has("search")).toBe(false);
    expect(data.has("show_deleted")).toBe(false);
  });
});
