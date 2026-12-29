import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { bindFileBatch, submitFileAction } from "./file-batch";

const dest = "1a".repeat(32);
const receipt = { name: "a", dest_name: "a", dest, hash: "ab".repeat(32), already_present: true, replaced: false };
const ok = (data: unknown) => ({ ok: true, json: async () => data });

// Oracle: success must identify the selected source, destination and
// registered name. A gateway's 2xx HTML or unrelated receipt never counts.
describe("file operation receipts", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it.each([
    null,
    {},
    { ...receipt, name: "b" },
    { ...receipt, dest_name: "b" },
    { ...receipt, dest: "00".repeat(32) },
    { ...receipt, already_present: "yes" },
  ])("rejects invalid or unrelated send receipts", async (data) => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(ok(data)));
    expect((await submitFileAction("a", { kind: "send", dest })).ok).toBe(false);
  });

  it("recognizes already-present bytes and reports the hash", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(ok(receipt)));
    const result = await submitFileAction("a", { kind: "send", dest });
    expect(result.ok).toBe(true);
    expect(result.message).toContain("Already present");
    expect(result.message).toContain(receipt.hash);
  });

  it("requires positive confirmation of a tag write", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(ok({ ok: false })));
    expect((await submitFileAction("a", { kind: "tag", key: "x", value: "" })).ok).toBe(false);
  });

  it("times out a hung POST without retrying and tells the user to check before retrying", async () => {
    vi.useFakeTimers();
    try {
      const fetchMock = vi.fn(
        (_input: RequestInfo | URL, init?: RequestInit) =>
          new Promise<Response>((_resolve, reject) => {
            init?.signal?.addEventListener("abort", () => reject(new DOMException("aborted", "AbortError")));
          }),
      );
      vi.stubGlobal("fetch", fetchMock);
      const pending = submitFileAction("a", { kind: "send", dest });
      await vi.advanceTimersByTimeAsync(10_000);
      expect(await pending).toEqual({
        ok: false,
        message: "Request timed out. Check before retrying.",
      });
      expect(fetchMock).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});

const boxes =
  '<div class="file-item"><input type="checkbox" class="file-select" data-name="a"></div>' +
  '<div class="file-item"><input type="checkbox" class="file-select" data-name="b"></div>';

// Oracle: checked visible names determine one immutable submission. Results
// remove only confirmed names. A new view must never inherit hidden entries.
describe("batch lifecycle", () => {
  beforeEach(() => {
    document.body.innerHTML = `
      <div id="bulk-action-bar" hidden>
        <span id="bulk-count"></span>
        <input id="bulk-tag-key" value="place"><input id="bulk-tag-value" value="lake">
        <input id="bulk-send-dest" value="${dest}">
      </div>
      <p id="bulk-status"></p><button id="bulk-stop"></button>
      <details id="bulk-receipts"><ol></ol></details>
      <section id="file-list-content">${boxes}</section>`;
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    document.body.replaceChildren();
  });
  const checkAll = () => {
    for (const box of document.querySelectorAll<HTMLInputElement>(".file-select")) box.click();
  };

  it("adopts choices made before initialization and keeps them through the first socket refresh", () => {
    checkAll();
    const batch = bindFileBatch(vi.fn())!;
    expect(document.querySelector("#bulk-count")?.textContent).toBe("2 selected");
    document.querySelector("#file-list-content")!.innerHTML = boxes;
    batch.refresh();
    expect(document.querySelectorAll(".file-select:checked")).toHaveLength(2);
  });

  it("rejects duplicate actions and stops before the next file", async () => {
    const refresh = vi.fn();
    const batch = bindFileBatch(refresh)!;
    checkAll();
    const fetch = vi.fn().mockResolvedValue(ok({ ok: true }));
    vi.stubGlobal("fetch", fetch);
    const first = batch.run("tag");
    const repeated = batch.run("send");
    document.querySelector<HTMLButtonElement>("#bulk-stop")!.click();
    await Promise.all([first, repeated]);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(document.querySelector("#bulk-status")?.textContent).toContain("1 not attempted");
    expect(document.querySelector(".file-select:checked")?.getAttribute("data-name")).toBe("b");
  });

  it("drops hidden selections when rows change", async () => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    document.querySelector("#file-list-content")!.innerHTML = boxes;
    document.querySelector<HTMLElement>(".file-item")!.style.display = "none";
    batch.refresh();
    const fetch = vi.fn().mockResolvedValue(ok({ ok: true }));
    vi.stubGlobal("fetch", fetch);
    await batch.run("tag");
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(JSON.parse(fetch.mock.calls[0][1].body)).toEqual({ subject: "b", key: "place", value: "lake" });
  });

  it.each(["hide", "replace"])("skips queued files after an in-flight list change (%s)", async (change) => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    const fetch = vi.fn().mockResolvedValue(ok(receipt));
    vi.stubGlobal("fetch", fetch);
    const running = batch.run("send");
    expect(fetch).toHaveBeenCalledTimes(1);
    const second = document.querySelector<HTMLElement>(".file-item:last-child")!;
    if (change === "hide") second.style.display = "none";
    else document.querySelector("#file-list-content")!.replaceChildren();
    batch.refresh();
    await running;
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(document.querySelector("#bulk-status")?.textContent).toContain("1 not attempted");
  });

  // Oracle: a finished batch lists one receipt row per file with its outcome
  // and reason, and only unconfirmed names stay selected for a retry.
  const rows = () => [...document.querySelectorAll<HTMLElement>("#bulk-receipts li")];
  const fail = (status: number) => ({ ok: false, status, json: async () => null });

  it("reports every file confirmed when the whole batch succeeds", async () => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(ok({ ok: true })));
    await batch.run("tag");
    expect(rows().map((row) => [row.textContent, row.dataset.outcome])).toEqual([
      ["a — Tag added", "confirmed"],
      ["b — Tag added", "confirmed"],
    ]);
    expect(document.querySelector("#bulk-status")?.textContent).toBe("Tagged 2 of 2.");
    expect(document.querySelectorAll(".file-select:checked")).toHaveLength(0);
    expect(document.querySelector<HTMLDetailsElement>("#bulk-receipts")!.open).toBe(false);
  });

  it("shows each file's outcome and reason in a mixed batch and retries only the failed file", async () => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    const fetch = vi
      .fn()
      .mockImplementation(async (_url: string, init: { body: string }) =>
        JSON.parse(init.body).subject === "a" ? ok({ ok: true }) : fail(404),
      );
    vi.stubGlobal("fetch", fetch);
    await batch.run("tag");
    expect(rows().map((row) => [row.textContent, row.dataset.outcome])).toEqual([
      ["a — Tag added", "confirmed"],
      ["b — File no longer available.", "unconfirmed"],
    ]);
    expect(document.querySelector("#bulk-status")?.textContent).toBe(
      "Tagged 1 of 2. 1 unconfirmed. Review the remaining selection before retrying.",
    );
    expect(document.querySelector(".file-select:checked")?.getAttribute("data-name")).toBe("b");
    expect(document.querySelector<HTMLDetailsElement>("#bulk-receipts")!.open).toBe(true);

    fetch.mockReset().mockResolvedValue(ok({ ok: true }));
    await batch.run("tag");
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(JSON.parse(fetch.mock.calls[0][1].body).subject).toBe("b");
    expect(document.querySelector("#bulk-status")?.textContent).toBe("Tagged 1 of 1.");
  });

  it("reports no file confirmed when the whole batch fails", async () => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(fail(503)));
    await batch.run("tag");
    expect(rows().map((row) => [row.textContent, row.dataset.outcome])).toEqual([
      ["a — Service unavailable.", "unconfirmed"],
      ["b — Service unavailable.", "unconfirmed"],
    ]);
    expect(document.querySelector("#bulk-status")?.textContent).toBe(
      "Tagged 0 of 2. 2 unconfirmed. Review the remaining selection before retrying.",
    );
    expect(document.querySelectorAll(".file-select:checked")).toHaveLength(2);
    expect(document.querySelector<HTMLDetailsElement>("#bulk-receipts")!.open).toBe(true);
  });

  it("does not begin another send when navigating away mid-transfer", async () => {
    const batch = bindFileBatch(vi.fn())!;
    checkAll();
    const fetch = vi.fn().mockResolvedValue(ok(receipt));
    vi.stubGlobal("fetch", fetch);
    const running = batch.run("send");
    document.body.replaceChildren();
    await running;
    expect(fetch).toHaveBeenCalledTimes(1);
  });
});
