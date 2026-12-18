import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { bindFileSearch, fileListUrl } from "./file-browser";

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
