import { describe, expect, test } from "bun:test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadConfig } from "../src/config.ts";
import type { BoardItem, GhItem, RefKey } from "../src/model.ts";
import {
  ConflictRulingsStore,
  KANEO_RULING_CLASS_ID,
  validateRulingInput,
  type ConflictRuling,
} from "../src/conflict-rulings.ts";
import { conflictInbox, detectConflicts } from "../src/conflicts.ts";
import { deriveToday, todayStatusNote } from "../src/derive.ts";
import { buildHealth } from "../src/health.ts";
import { renderConflicts, renderHealth } from "../src/render.ts";

// #1282 slice 3: the Kaneo-vs-GitHub conflict class. Seeded disagreement
// fixtures on purpose: a Kaneo card in "in-progress" whose linked GitHub
// issue is closed (derived Done). The inbox entry, its ruling, the Today
// status note and the health count are all asserted from that fixture.

const NOW = Date.parse("2026-11-03T12:00:00Z");
const REF: RefKey = "developing-today/code#1282";

function ghItem(partial: Partial<GhItem> = {}): GhItem {
  return {
    ref: REF,
    kind: "issue",
    url: "https://github.com/developing-today/code/issues/1282",
    title: "conflict inbox",
    state: "closed",
    labels: [],
    author: "dezren39",
    updatedAt: "2026-11-01T00:00:00Z",
    ...partial,
  };
}

function card(partial: Partial<BoardItem> = {}): BoardItem {
  return {
    id: "kaneo:pm-stack/task-1",
    title: "Kaneo card for the inbox",
    repo: "developing-today/code",
    source: "kaneo",
    status: "in-progress",
    updatedAt: "2026-10-27T12:00:00Z",
    kaneoUrl: "https://kaneo.example/pm-stack/task-1",
    links: [{ ref: REF, relation: "tracks" }],
    ...partial,
  };
}

function ruling(trusted: "kaneo" | "github" = "github"): ConflictRuling {
  return {
    classId: KANEO_RULING_CLASS_ID,
    trusted,
    createdAt: "2026-11-02T12:00:00Z",
    createdBy: "drew:test",
    reason: null,
  };
}

const items = () => new Map<RefKey, GhItem>([[REF, ghItem()]]);

const PROV = {
  board: "x",
  roadmap: "x",
  items: "x",
  comments: "x",
  quota: "x",
  usage: "x",
  attention: "x",
  orchestration: "x",
  dns: "x",
  registry: "x",
  aa: "x",
};

describe("kaneo-vs-github detection (#1282 slice 3)", () => {
  test("a Kaneo column that disagrees with its linked GitHub item becomes an entry", () => {
    const [entry] = detectConflicts({ pool: [], board: [card()], items: items(), now: NOW });
    expect(entry).toEqual({
      id: "kaneo-vs-github:kaneo:pm-stack/task-1",
      classId: "kaneo-vs-github",
      classLabel: "Kaneo card vs GitHub state",
      item: { ref: REF, title: "Kaneo card for the inbox", url: "https://kaneo.example/pm-stack/task-1" },
      sources: { a: "Kaneo board column", b: "GitHub derived state" },
      values: { a: "in-progress", b: "Done" },
      observedAt: "2026-10-27T12:00:00Z",
      ageDays: 7,
      ageBasis: "kaneo-card-updated-at",
      href: "https://kaneo.example/pm-stack/task-1",
    });
  });

  test("Project Status is the GitHub side when GitHub derives nothing", () => {
    const open = new Map<RefKey, GhItem>([[REF, ghItem({ state: "open", projectStatus: "Todo" })]]);
    const [entry] = detectConflicts({ pool: [], board: [card()], items: open, now: NOW });
    expect(entry?.sources.b).toBe("GitHub Project Status");
    expect(entry?.values).toEqual({ a: "in-progress", b: "Todo" });
  });

  test("agreeing sources, non-Kaneo cards and unlinked cards produce nothing", () => {
    const agree = card({ status: "done" });
    const github = card({ id: "gh:developing-today/code#1282", source: "github" });
    const unlinked = card({ id: "kaneo:pm-stack/task-2", links: [] });
    expect(detectConflicts({ pool: [], board: [agree, github, unlinked], items: items(), now: NOW })).toEqual([]);
    // Without the items read there is nothing to compare against.
    expect(detectConflicts({ pool: [], board: [card()], now: NOW })).toEqual([]);
  });

  test("an undated card is listed as undated, never as age zero", () => {
    const [entry] = detectConflicts({ pool: [], board: [card({ updatedAt: undefined })], items: items(), now: NOW });
    expect(entry?.ageDays).toBeNull();
    expect(entry?.ageBasis).toBe("undated");
  });
});

describe("kaneo-vs-github ruling (#1282 slice 3)", () => {
  test("validateRulingInput accepts kaneo and github, and nothing else, for the class", () => {
    for (const trusted of ["kaneo", "github"] as const) {
      const parsed = validateRulingInput({ classId: "kaneo-vs-github", trusted });
      expect(parsed.ok).toBe(true);
    }
    expect(validateRulingInput({ classId: "kaneo-vs-github", trusted: "project" }).ok).toBe(false);
    expect(validateRulingInput({ classId: "project-vs-derived", trusted: "github" }).ok).toBe(false);
  });

  test("the store round-trips a Kaneo ruling beside a project ruling", async () => {
    const file = join(mkdtempSync(join(tmpdir(), "rulings-kaneo-")), "rulings.json");
    const store = new ConflictRulingsStore(file);
    await store.set({ classId: "project-vs-derived", trusted: "derived", reason: null }, "drew:test");
    await store.set({ classId: "kaneo-vs-github", trusted: "github", reason: "GitHub closes on merge" }, "drew:test");
    const reloaded = new ConflictRulingsStore(file);
    expect((await reloaded.getForClass("kaneo-vs-github"))?.trusted).toBe("github");
    expect((await reloaded.getForClass("project-vs-derived"))?.trusted).toBe("derived");
    expect(await reloaded.revoke("kaneo-vs-github")).toBe(true);
    expect(await reloaded.getForClass("kaneo-vs-github")).toBeNull();
    expect((await reloaded.all()).map((r) => r.classId)).toEqual(["project-vs-derived"]);
  });

  test("a standing ruling suppresses the class, and revoking re-surfaces it", () => {
    const open = conflictInbox({ pool: [], board: [card()], items: items(), now: NOW });
    expect(open.total).toBe(1);
    expect(open.byClass.find((c) => c.classId === "kaneo-vs-github")?.count).toBe(1);

    const ruled = conflictInbox({ pool: [], board: [card()], items: items(), now: NOW, rulings: [ruling()] });
    expect(ruled.total).toBe(0);
    expect(ruled.suppressed.map((e) => e.id)).toEqual(["kaneo-vs-github:kaneo:pm-stack/task-1"]);
    expect(ruled.suppressedByClass.find((c) => c.classId === "kaneo-vs-github")?.count).toBe(1);
    expect(ruled.rulings).toEqual([ruling()]);

    const revoked = conflictInbox({ pool: [], board: [card()], items: items(), now: NOW, rulings: [] });
    expect(revoked.total).toBe(1);
  });

  test("a project-vs-derived ruling never suppresses Kaneo entries", () => {
    const projectRuling: ConflictRuling = { ...ruling(), classId: "project-vs-derived", trusted: "derived" };
    const inbox = conflictInbox({ pool: [], board: [card()], items: items(), now: NOW, rulings: [projectRuling] });
    expect(inbox.total).toBe(1);
    expect(inbox.suppressed).toEqual([]);
  });
});

describe("Today status note honors the Kaneo ruling (#1282 slice 3)", () => {
  const links = [{ ref: REF, relation: "tracks" as const }];

  test("without a ruling the clash shows as ⚠", () => {
    expect(todayStatusNote("kaneo", "in-progress", links, items())).toBe("⚠ kaneo: in-progress · derived: Done");
  });

  test("trusting GitHub shows GitHub's value as trusted; trusting Kaneo shows nothing", () => {
    expect(todayStatusNote("kaneo", "in-progress", links, items(), ruling("github"))).toBe(
      "github: Done (trusted by ruling)",
    );
    expect(todayStatusNote("kaneo", "in-progress", links, items(), ruling("kaneo"))).toBeUndefined();
  });

  test("the Kaneo ruling leaves Grist notes alone", () => {
    expect(todayStatusNote("grist", "Planned", links, items(), ruling("github"))).toBe(
      "⚠ grist: Planned · derived: Done",
    );
  });

  test("deriveToday threads the ruling to the Kaneo objectives", () => {
    const at = new Date("2026-11-03T12:00:00Z");
    const plain = deriveToday([card()], [], items(), null, at);
    expect(plain.objectives[0]?.statusNote).toBe("⚠ kaneo: in-progress · derived: Done");
    const ruled = deriveToday([card()], [], items(), null, at, undefined, [], ruling("github"));
    expect(ruled.objectives[0]?.statusNote).toBe("github: Done (trusted by ruling)");
  });
});

describe("the page and health count include the class (#1282 slice 3)", () => {
  test("/conflicts lists the Kaneo class and its ruling card", () => {
    const html = renderConflicts(conflictInbox({ pool: [], board: [card()], items: items(), now: NOW }), PROV);
    expect(html).toContain('id="class-kaneo-vs-github"');
    expect(html).toContain("Kaneo card vs GitHub state (1)");
    expect(html).toContain("Kaneo board column");
    expect(html).toContain("GitHub derived state");
    expect(html).toContain('"classId":"kaneo-vs-github"');

    const ruled = renderConflicts(
      conflictInbox({ pool: [], board: [card()], items: items(), now: NOW, rulings: [ruling()] }),
      PROV,
    );
    expect(ruled).toContain("trusts <strong>github</strong>");
    expect(ruled).toContain("A trust ruling stands for Kaneo card vs GitHub state");
  });

  test("buildHealth counts Kaneo disagreements", async () => {
    const inbox = conflictInbox({ pool: [], board: [card()], items: items(), now: NOW });
    const view = await buildHealth(
      { mode: "fixtures", cfg: loadConfig({ PM_AGG_DEV: "1" }), feed: null, feedFileMtimeMs: null, conflicts: inbox },
      { now: NOW },
    );
    expect(view.conflicts?.total).toBe(1);
    const html = renderHealth(view, PROV as Parameters<typeof renderHealth>[1]);
    expect(html).toContain("1 live source conflict");
  });
});
