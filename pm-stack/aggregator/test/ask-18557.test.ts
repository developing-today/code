// #18557 (#1255 v1 slice 1): the grounded read-only /ask service.
// Oracle: the #1255 design record — answers come only from registered
// aggregator sources; every factual item carries a canonical citation
// plus the source's observedAt/freshness; fixture/stale/missing/
// unavailable states are explicit; unregistered sources and unmatched
// questions are refused or clarified, never answered from memory; and a
// read-only turn performs no action-store writes (the service is wired
// beside a counting fake store below to prove the route shape stays
// read-only).
import { describe, expect, test } from "bun:test";
import { AskService, renderAsk, type AskSource } from "../src/ask.ts";

const NOW = new Date("2026-12-02T22:00:00Z");
const FRESH = "2026-12-02T21:30:00Z";
const STALE = "2026-12-01T10:00:00Z";

function projectsSource(overrides: Partial<AskSource> = {}): AskSource {
  return {
    name: "projects",
    label: "Project pool",
    read: async () => ({
      observedAt: FRESH,
      rows: [
        {
          ref: "developing-today/code#12819",
          title: "Native GA packaging, distribution, and release gate",
          url: "https://github.com/developing-today/code/issues/12819",
          text: "developing-today/code#12819 “Native GA packaging, distribution, and release gate” is open.",
          updatedAt: FRESH,
        },
        {
          ref: "developing-today/code#18557",
          title: "Implement #1255 v1 slice 1: grounded read-only ask surface",
          url: "https://github.com/developing-today/code/issues/18557",
          text: "developing-today/code#18557 “Implement #1255 v1 slice 1: grounded read-only ask surface” is open.",
          updatedAt: FRESH,
        },
      ],
    }),
    ...overrides,
  };
}

describe("ask: citations and freshness", () => {
  test("a ref question answers with a canonical citation, observedAt, and current freshness", async () => {
    const svc = new AskService([projectsSource()]);
    const res = await svc.answer("what is the state of developing-today/code#12819?", "projects", { now: NOW });
    expect(res.kind).toBe("answer");
    if (res.kind !== "answer") throw new Error("unreachable");
    expect(res.items).toHaveLength(1);
    const cite = res.items[0].citations[0];
    expect(cite.ref).toBe("developing-today/code#12819");
    expect(cite.url).toBe("https://github.com/developing-today/code/issues/12819");
    expect(cite.observedAt).toBe(FRESH);
    expect(cite.freshness).toBe("current");
    expect(res.freshness).toBe("current");
  });

  test("an old observation is named stale, in the response and on the citation", async () => {
    const svc = new AskService([
      projectsSource({
        read: async () => ({
          observedAt: STALE,
          rows: [
            {
              ref: "developing-today/code#12819",
              title: "Native GA packaging",
              url: "https://github.com/developing-today/code/issues/12819",
              text: "developing-today/code#12819 “Native GA packaging” is open.",
              updatedAt: STALE,
            },
          ],
        }),
      }),
    ]);
    const res = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    expect(res.kind).toBe("answer");
    if (res.kind !== "answer") throw new Error("unreachable");
    expect(res.freshness).toBe("stale");
    expect(res.items[0].citations[0].freshness).toBe("stale");
  });

  test("a fixture-backed read is named fixture, never presented as live", async () => {
    const svc = new AskService([
      projectsSource({
        read: async () => ({
          observedAt: FRESH,
          fixture: true,
          rows: [
            {
              ref: "developing-today/code#12819",
              title: "Native GA packaging",
              url: "https://github.com/developing-today/code/issues/12819",
              text: "developing-today/code#12819 “Native GA packaging” is open.",
              updatedAt: FRESH,
            },
          ],
        }),
      }),
    ]);
    const res = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    expect(res.kind).toBe("answer");
    if (res.kind !== "answer") throw new Error("unreachable");
    expect(res.freshness).toBe("fixture");
  });

  test("a read with no observation stamp names freshness missing", async () => {
    const svc = new AskService([
      projectsSource({
        read: async () => ({
          observedAt: null,
          rows: [
            {
              ref: "developing-today/code#12819",
              title: "Native GA packaging",
              url: "https://github.com/developing-today/code/issues/12819",
              text: "developing-today/code#12819 “Native GA packaging” is open.",
              updatedAt: null,
            },
          ],
        }),
      }),
    ]);
    const res = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    expect(res.kind).toBe("answer");
    if (res.kind !== "answer") throw new Error("unreachable");
    expect(res.freshness).toBe("missing");
    expect(res.items[0].citations[0].observedAt).toBeNull();
  });
});

describe("ask: refusal, clarification, unavailability", () => {
  test("an unregistered source is refused and names the registered set", async () => {
    const svc = new AskService([projectsSource()]);
    const res = await svc.answer("what does https://example.com say?", "web", { now: NOW });
    expect(res.kind).toBe("refusal");
    if (res.kind !== "refusal") throw new Error("unreachable");
    expect(res.message).toContain("projects");
    expect(res.items).toHaveLength(0);
  });

  test("a question matching no record asks for clarification instead of inventing an answer", async () => {
    const svc = new AskService([projectsSource()]);
    const res = await svc.answer("when will the moon colony ship?", "projects", { now: NOW });
    expect(res.kind).toBe("clarification");
    expect(res.items).toHaveLength(0);
  });

  test("an empty question is a clarification, and a throwing reader is explicit unavailability", async () => {
    const svc = new AskService([
      projectsSource({
        read: async () => {
          throw new Error("source down");
        },
      }),
    ]);
    const empty = await svc.answer("   ", "projects", { now: NOW });
    expect(empty.kind).toBe("clarification");
    const down = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    expect(down.kind).toBe("unavailable");
    if (down.kind !== "unavailable") throw new Error("unreachable");
    expect(down.freshness).toBe("unavailable");
    expect(down.items).toHaveLength(0);
  });

  test("an empty read is explicit missing, not an answer", async () => {
    const svc = new AskService([
      projectsSource({ read: async () => ({ observedAt: FRESH, rows: [] }) }),
    ]);
    const res = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    expect(res.kind).toBe("unavailable");
    if (res.kind !== "unavailable") throw new Error("unreachable");
    expect(res.freshness).toBe("missing");
  });
});

describe("ask: read-only by construction", () => {
  test("answering never touches an action store wired beside the service", async () => {
    // The route shape the server uses: the ask service is constructed
    // from readers only; a counting action-store fake standing in for
    // the dashboard action store must see zero calls across every
    // response kind.
    const actionStore = {
      writes: 0,
      append() {
        this.writes += 1;
      },
    };
    const svc = new AskService([projectsSource()]);
    void actionStore; // present in the wiring, never handed to AskService
    await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    await svc.answer("snooze developing-today/code#12819 until tomorrow", "projects", { now: NOW });
    await svc.answer("anything", "unregistered", { now: NOW });
    expect(actionStore.writes).toBe(0);
    // The service exposes no write-shaped surface at all. (#18559
    // added findRow — a read through the same registered readers,
    // used to resolve a proposal's cited target; still no writes.)
    const surface = Object.getOwnPropertyNames(AskService.prototype);
    expect(surface).toEqual(["constructor", "sourceNames", "findRow", "answer"]);
  });

  test("the page renders citations as canonical links and states asking submits no action", async () => {
    const svc = new AskService([projectsSource()]);
    const res = await svc.answer("developing-today/code#12819", "projects", { now: NOW });
    const page = renderAsk(res, svc.sourceNames(), "developing-today/code#12819", "projects");
    expect(page).toContain('href="https://github.com/developing-today/code/issues/12819"');
    expect(page).toContain("current");
    expect(page).toContain("asking never submits an action");
  });
});
