import { afterEach, expect, it } from "vitest";
import { type GraphReport, historyPanel, liveLabel } from "./collab-graph-audit";
import { installGraphEditor } from "./collab-graph-mount";

const host = "1".repeat(64),
  author = "2".repeat(64),
  servedBy = "3".repeat(64);
function report(): GraphReport {
  const batches = [0, 1, 2].map((sequence) => ({ sequence, host, author, authorSequence: sequence + 4 }));
  return { class: "deterministic", version: 3, batches, gaps: [], host, servedBy };
}

afterEach(() => {
  document.body.replaceChildren();
  delete window.openIdGraph;
  delete window.openIdGraphAudit;
});

it("keeps unsaved, live and reconnecting edits captured only", () => {
  for (const status of ["live", "offline", "joining", "closed"] as const) {
    expect(liveLabel(status, false)).toContain("Captured only");
    expect(liveLabel(status, true)).not.toMatch(/Class [123]|replay/);
  }
  expect(liveLabel("live", false)).toMatch(/^Live/);
  expect(liveLabel("offline", true)).toContain("Unsynced changes");
});

it("shows the closed class, exact missing positions and distinct custody identities", () => {
  const current = report();
  const complete = historyPanel(current);
  expect(complete.textContent).toContain("Class 1");
  for (const text of ["Hosted by " + host, "Served by " + servedBy, "Edited by " + author])
    expect(complete.textContent).toContain(text);
  current.gaps = [{ author, first: 5, last: 6, start: 1, end: 2, availability: "elsewhere" }];
  expect(() => historyPanel(current)).toThrow();
  current.class = "approximation";
  current.version = 1;
  const partial = historyPanel(current);
  for (const text of ["Class 2", "Verified through version 1", "Missing batches 1–2", "Sequence 5–6"])
    expect(partial.textContent).toContain(text);
  current.gaps[0].availability = "lost";
  expect(() => historyPanel(current)).toThrow();
  current.class = "unrepeatable";
  current.version = null;
  const lost = historyPanel(current);
  expect(lost.textContent).toContain("Class 3");
  expect(lost.textContent).not.toContain("Version");
  current.gaps[0].first = 3;
  expect(() => historyPanel(current)).toThrow();
});

it("removes the private history on revocation, even during a delayed read", async () => {
  const root = document.createElement("article");
  document.body.append(root);
  installGraphEditor(root);
  const first = new AbortController();
  await window.openIdGraphAudit!({ read: async () => report(), signal: first.signal });
  expect(root.textContent).toContain("Class 1");
  first.abort();
  expect(root.textContent).toBe("");
  const second = new AbortController();
  const read = async () => {
    second.abort();
    return report();
  };
  await expect(window.openIdGraphAudit!({ read, signal: second.signal })).rejects.toThrow();
  expect(root.childElementCount).toBe(0);
});
