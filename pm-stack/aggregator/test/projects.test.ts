import { describe, expect, test } from "bun:test";
import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadConfig } from "../src/config.ts";
import type { OrchestrationSection, RefKey } from "../src/model.ts";
import {
  derivedProjectState,
  fetchProjectSnapshot,
  fetchProjectBoardsSnapshot,
  isProjectAudit,
  parseProjectAudit,
  fetchProjectPool,
  isProjectPoolItem,
  parseProjectItems,
  poolItemToGhItem,
  projectDisagreement,
  PROJECT_QUERY,
  resolveEpicRefs,
  resolveSpawnRollups,
} from "../src/projects.ts";
import { renderProjects } from "../src/render.ts";
import { liveSource } from "../src/sources/live.ts";
import { PROJECT_BOARDS, validateBoardRegistry } from "../src/board-registry.ts";

// A fixture GraphQL Projects v2 response, shaped exactly like the
// live read of org Project #4 (one Todo Task, one closed item, one
// draft-ish entry with no linked issue that must be skipped).
const GQL = {
  data: {
    node: {
      title: "Developing Today",
      number: 4,
      url: "https://github.com/orgs/developing-today/projects/4",
      fields: {
        nodes: [
          { id: "PVTSSF_status", name: "Status", dataType: "SINGLE_SELECT", options: [{ id: "todo", name: "Todo" }] },
          { id: "PVTSSF_area", name: "Area", dataType: "SINGLE_SELECT", options: [{ id: "lab", name: "lab-cluster" }] },
        ],
      },
      views: { nodes: [{ id: "PVTV_board", name: "Board", layout: "BOARD_LAYOUT", filter: "Status:open" }] },
      items: {
        totalCount: 3,
        pageInfo: { hasNextPage: false, endCursor: null as string | null },
        nodes: [
          {
            id: "PVTI_1",
            databaseId: 111 as number | null,
            type: "ISSUE",
            content: {
              number: 508,
              title: "EPIC: Basement cluster",
              state: "OPEN",
              url: "https://github.com/dezren39/darwin-nix/issues/508",
              repository: { nameWithOwner: "dezren39/darwin-nix" },
              updatedAt: "2026-10-20T12:05:58Z",
              author: { login: "dezren39" },
              parent: null,
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: {
              nodes: [
                {},
                { name: "In Progress", field: { name: "Status" } },
                { name: "lab-cluster", field: { name: "Area" } },
                { name: "Quarter", field: { name: "Horizon" } },
                { name: "Epic", field: { name: "Kind" } },
              ],
            },
          },
          {
            id: "PVTI_2",
            databaseId: 222,
            type: "ISSUE",
            content: {
              number: 910,
              title: "Stage 5",
              state: "CLOSED",
              url: "https://github.com/developing-today/code/issues/910",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-25T00:00:00Z",
              parent: null,
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: { nodes: [{ name: "Done", field: { name: "Status" } }] },
          },
          {
            id: "PVTI_3",
            databaseId: 333,
            type: "DRAFT_ISSUE",
            content: { title: "unlinked draft" },
            fieldValues: { nodes: [] },
          },
        ],
      },
    },
  },
};

describe("project board registry and attribution", () => {
  test("ships a valid, unique hierarchy for the three collected boards", () => {
    expect(validateBoardRegistry(PROJECT_BOARDS)).toEqual([]);
    expect(PROJECT_BOARDS.map((board) => board.id)).toEqual(["devtoday-main", "forks-main", "lab-cluster"]);
  });

  test("rejects duplicate identities and dangling parents", () => {
    const board = PROJECT_BOARDS[0]!;
    expect(validateBoardRegistry([board, { ...board, id: "duplicate", parentBoardId: "missing" }])).toEqual(
      expect.arrayContaining([
        expect.stringContaining("duplicate project identity"),
        expect.stringContaining("unknown parent"),
      ]),
    );
  });

  test("tags parsed items with their source board id", () => {
    const items = parseProjectItems(GQL, undefined, "forks-main");
    expect(items).toHaveLength(2);
    expect(items.every((item) => item.boardId === "forks-main")).toBe(true);
  });

  test("keeps healthy board items and attribution when one board read fails", async () => {
    const fetchFn: typeof fetch = Object.assign(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        const request = JSON.parse(String(init?.body)) as { variables: { id: string } };
        if (request.variables.id === PROJECT_BOARDS[2]!.nodeId) return new Response("unavailable", { status: 503 });
        return new Response(JSON.stringify(GQL));
      },
      { preconnect: () => {} },
    );

    const result = await fetchProjectBoardsSnapshot("test-token", fetchFn, "2026-11-01T21:00:00.000Z");
    expect(result.failedBoardIds).toEqual(["lab-cluster"]);
    expect(result.items).toHaveLength(4);
    expect(result.items.map((item) => item.boardId)).toEqual([
      "devtoday-main",
      "devtoday-main",
      "forks-main",
      "forks-main",
    ]);
    expect(Object.keys(result.audits)).toEqual(["devtoday-main", "forks-main"]);
  });

  test("preserves successful empty satellite board snapshots and audits", async () => {
    const empty = structuredClone(GQL);
    empty.data.node.items.totalCount = 0;
    empty.data.node.items.nodes = [];
    const fetchFn: typeof fetch = Object.assign(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        const request = JSON.parse(String(init?.body)) as { variables: { id: string } };
        return new Response(JSON.stringify(request.variables.id === PROJECT_BOARDS[1]!.nodeId ? empty : GQL));
      },
      { preconnect: () => {} },
    );

    const result = await fetchProjectBoardsSnapshot("test-token", fetchFn, "2026-11-01T21:00:00.000Z");
    expect(result.failedBoardIds).toEqual([]);
    expect(result.items).toHaveLength(4);
    expect(Object.keys(result.audits)).toEqual(["devtoday-main", "forks-main", "lab-cluster"]);
    expect(result.boards).toHaveLength(3);
  });

  test("still treats an empty overall board as a failed source", async () => {
    const empty = structuredClone(GQL);
    empty.data.node.items.totalCount = 0;
    empty.data.node.items.nodes = [];
    const fetchFn: typeof fetch = Object.assign(
      async (_input: RequestInfo | URL, init?: RequestInit) => {
        const request = JSON.parse(String(init?.body)) as { variables: { id: string } };
        return new Response(JSON.stringify(request.variables.id === PROJECT_BOARDS[0]!.nodeId ? empty : GQL));
      },
      { preconnect: () => {} },
    );

    const result = await fetchProjectBoardsSnapshot("test-token", fetchFn, "2026-11-01T21:00:00.000Z");
    expect(result.failedBoardIds).toEqual(["devtoday-main"]);
    expect(Object.keys(result.audits)).toEqual(["forks-main", "lab-cluster"]);
  });
});

function projectPage(hasNextPage: boolean, endCursor: string | null, totalCount = 25) {
  return {
    data: {
      node: {
        ...GQL.data.node,
        items: {
          ...GQL.data.node.items,
          totalCount,
          pageInfo: { hasNextPage, endCursor },
        },
      },
    },
  };
}

describe("fetchProjectPool pagination", () => {
  test("paginates past ten pages and returns every item from a long finite pool", async () => {
    // Oracle: the pool is complete iff every page was fetched and every
    // delivered item returned — no page-count cap (Drew, 2026-11-12).
    let calls = 0;
    const fetchFn: typeof fetch = Object.assign(
      async () => {
        calls++;
        return new Response(JSON.stringify(projectPage(calls < 13, calls < 13 ? `cursor-${calls}` : null, 26)));
      },
      { preconnect: () => {} },
    );

    const items = await fetchProjectPool("test-token", fetchFn);
    expect(calls).toBe(13);
    expect(items).toHaveLength(26);
  });

  test("throws when pagination does not advance instead of looping forever", async () => {
    let calls = 0;
    const fetchFn: typeof fetch = Object.assign(
      async () => {
        calls++;
        return new Response(JSON.stringify(projectPage(true, "cursor-stuck")));
      },
      { preconnect: () => {} },
    );

    await expect(fetchProjectPool("test-token", fetchFn)).rejects.toThrow(/did not advance/i);
    expect(calls).toBe(2);
  });

  test("returns every item from a finite multi-page pool", async () => {
    let calls = 0;
    const fetchFn: typeof fetch = Object.assign(
      async () => {
        calls++;
        return new Response(JSON.stringify(projectPage(calls < 3, calls < 3 ? `cursor-${calls}` : null, 6)));
      },
      { preconnect: () => {} },
    );

    const items = await fetchProjectPool("test-token", fetchFn);
    expect(calls).toBe(3);
    expect(items).toHaveLength(6);
  });

  test("returns a single-page pool unchanged", async () => {
    let calls = 0;
    const fetchFn: typeof fetch = Object.assign(
      async () => {
        calls++;
        return new Response(JSON.stringify(projectPage(false, null, 3)));
      },
      { preconnect: () => {} },
    );

    const items = await fetchProjectPool("test-token", fetchFn);
    expect(calls).toBe(1);
    expect(items).toHaveLength(2);
  });
});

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

describe("collector projects parsing (GraphQL -> feed section)", () => {
  test("parses items with fields, ref, and both URLs; skips unlinked drafts", () => {
    const pool = parseProjectItems(GQL);
    expect(pool.length).toBe(2);
    const epic = pool[0];
    expect(epic.ref).toBe("dezren39/darwin-nix#508");
    expect(epic.state).toBe("open");
    expect(epic.status).toBe("In Progress");
    expect(epic.area).toBe("lab-cluster");
    expect(epic.horizon).toBe("Quarter");
    expect(epic.kind).toBe("Epic");
    expect(epic.issueUrl).toBe("https://github.com/dezren39/darwin-nix/issues/508");
    expect(epic.url).toBe("https://github.com/orgs/developing-today/projects/4?pane=issue&itemId=111");
    expect(pool[1].state).toBe("closed");
  });

  test("a null GraphQL databaseId normalizes to absent and the item stays in the pool", () => {
    const clone = structuredClone(GQL);
    clone.data.node.items.nodes[0].databaseId = null;
    const pool = parseProjectItems(clone);
    expect(pool.length).toBe(2);
    expect(pool[0].databaseId).toBeUndefined();
    // projectItemUrl falls back to the bare board URL without an item id.
    expect(pool[0].url).toBe("https://github.com/orgs/developing-today/projects/4");
    expect(isProjectPoolItem(pool[0])).toBe(true);
  });

  test("the pool gate refuses impossible updatedAt stamps (#5202)", () => {
    const item = parseProjectItems(GQL)[0];
    // Control: the collector's own stamp passes, and the missing-stamp
    // forms (absent field, '') stay valid.
    expect(isProjectPoolItem(item)).toBe(true);
    expect(isProjectPoolItem({ ...item, updatedAt: "" })).toBe(true);
    const { updatedAt: _dropped, ...withoutStamp } = item;
    expect(isProjectPoolItem(withoutStamp)).toBe(true);
    // Impossible calendar days and non-ISO strings are refused: before
    // the gate they rolled over in Date.parse and fabricated this-week
    // activity in derive.ts momentum math.
    for (const bad of ["2026-02-29", "2026-02-30", "2026-04-31", "March 2, 2026", "not-a-date"]) {
      expect(isProjectPoolItem({ ...item, updatedAt: bad })).toBe(false);
    }
    // A real leap day and a full ISO datetime still pass.
    expect(isProjectPoolItem({ ...item, updatedAt: "2024-02-29" })).toBe(true);
    expect(isProjectPoolItem({ ...item, updatedAt: "2026-03-01T12:00:00Z" })).toBe(true);
  });

  test("derived state + disagreement", () => {
    const pool = parseProjectItems(GQL);
    // Open, no orchestration presence -> Todo, which disagrees with In Progress.
    expect(derivedProjectState(pool[0], null)).toBe("Todo");
    expect(projectDisagreement(pool[0], null)).toEqual({ project: "In Progress", derived: "Todo" });
    // Closed -> Done, agrees with Project Done.
    expect(derivedProjectState(pool[1], null)).toBe("Done");
    expect(projectDisagreement(pool[1], null)).toBeNull();
    // Orchestration lined-up presence -> In Progress, agreeing.
    const section = {
      tiers: { needsDrew: [], needsOrchestrator: [] },
      goals: [
        {
          linedUp: [
            { title: "x", ref: "dezren39/darwin-nix#508", status: "in-progress", horizon: "today", horizonWhy: "test" },
          ],
        },
      ],
      dependencies: [],
    } as unknown as OrchestrationSection;
    expect(derivedProjectState(pool[0], section)).toBe("In Progress");
    expect(projectDisagreement(pool[0], section)).toBeNull();
  });

  test("overlapping pages: a node delivered twice is counted once and the audit survives the feed gate (#8599)", async () => {
    // Page 1 delivers PVTI_1 + PVTI_2, page 2 repeats PVTI_2 and adds
    // PVTI_3 (the board mutated mid-export). totalCount is 3 distinct
    // items; without dedupe every distribution would sum to 4 and
    // isProjectAudit would discard the fetched snapshot as absent.
    const page1 = structuredClone(GQL);
    page1.data.node.items.totalCount = 3;
    page1.data.node.items.pageInfo = { hasNextPage: true, endCursor: "cursor-1" };
    page1.data.node.items.nodes = [GQL.data.node.items.nodes[0], GQL.data.node.items.nodes[1]];
    const page2 = structuredClone(GQL);
    page2.data.node.items.totalCount = 3;
    page2.data.node.items.pageInfo = { hasNextPage: false, endCursor: null };
    page2.data.node.items.nodes = [GQL.data.node.items.nodes[1], GQL.data.node.items.nodes[2]];
    const pages = [page1, page2];
    let call = 0;
    const mockFetch = (async () =>
      new Response(JSON.stringify(pages[call++]), { status: 200 })) as unknown as typeof fetch;
    const snapshot = await fetchProjectSnapshot("test-token", mockFetch, "2026-11-01T21:00:00.000Z");
    expect(call).toBe(2);
    expect(snapshot.audit.totalItems).toBe(3);
    expect(snapshot.audit.counts.status).toEqual({ "(unset)": 1, Done: 1, "In Progress": 1 });
    expect(isProjectAudit(snapshot.audit)).toBe(true);
    expect(snapshot.counts).toEqual({ reportedTotal: 2, emittedEntries: 2 });
    // The pool is deduplicated by item id as well.
    expect(snapshot.items.map((item) => item.id)).toEqual(["PVTI_1", "PVTI_2"]);
  });

  test("#24763 oracle: page-total drift rejects instead of publishing distributions for a different count", async () => {
    // The oracle is the provider's page total: one consistent snapshot must
    // have matching totals on every page and exactly that many distinct IDs.
    const nodes = Array.from({ length: 102 }, (_, index) => ({
      ...structuredClone(GQL.data.node.items.nodes[index % GQL.data.node.items.nodes.length]!),
      id: `PVTI_drift_${index}`,
      databaseId: 10_000 + index,
    }));
    const page1 = structuredClone(GQL);
    page1.data.node.items.totalCount = 101;
    page1.data.node.items.pageInfo = { hasNextPage: true, endCursor: "drift-cursor" };
    page1.data.node.items.nodes = nodes.slice(0, 100);
    const page2 = structuredClone(GQL);
    page2.data.node.items.totalCount = 102;
    page2.data.node.items.pageInfo = { hasNextPage: false, endCursor: null };
    page2.data.node.items.nodes = nodes.slice(100);
    const pages = [page1, page2];
    let calls = 0;
    const mockFetch = (async () =>
      new Response(JSON.stringify(pages[calls++]), { status: 200 })) as unknown as typeof fetch;

    await expect(fetchProjectSnapshot("test-token", mockFetch, "2026-11-01T21:00:00.000Z")).rejects.toThrow(
      /totalCount changed during pagination/i,
    );
    expect(calls).toBe(2);
  });

  test("#24763 oracle: unique over-delivery cannot exceed a stable page total", async () => {
    const page1 = structuredClone(GQL);
    page1.data.node.items.totalCount = 2;
    page1.data.node.items.pageInfo = { hasNextPage: true, endCursor: "stable-cursor" };
    page1.data.node.items.nodes = GQL.data.node.items.nodes.slice(0, 2);
    const page2 = structuredClone(GQL);
    page2.data.node.items.totalCount = 2;
    page2.data.node.items.pageInfo = { hasNextPage: false, endCursor: null };
    page2.data.node.items.nodes = [structuredClone(GQL.data.node.items.nodes[2]!)];
    const pages = [page1, page2];
    let calls = 0;
    const mockFetch = (async () =>
      new Response(JSON.stringify(pages[calls++]), { status: 200 })) as unknown as typeof fetch;

    await expect(fetchProjectSnapshot("test-token", mockFetch, "2026-11-01T21:00:00.000Z")).rejects.toThrow(
      /project export inconsistent/i,
    );
    expect(calls).toBe(2);
  });

  test("scheduled fetch keeps the full item total and publishes one-page audit metadata", async () => {
    const mockFetch = (async () => new Response(JSON.stringify(GQL), { status: 200 })) as unknown as typeof fetch;
    const snapshot = await fetchProjectSnapshot("test-token", mockFetch, "2026-11-01T21:00:00.000Z");
    expect(snapshot.items).toHaveLength(2);
    expect(snapshot.audit.totalItems).toBe(3);
    // The board's third item is a draft the pool excludes: the
    // comparable total is 3 - 1 = 2, so a complete collection shows
    // no lag (Codex P2 on PR #5180).
    expect(snapshot.counts).toEqual({ reportedTotal: 2, emittedEntries: 2 });
    expect(snapshot.audit.fields.map((field) => field.name)).toEqual(["Status", "Area"]);
    expect(snapshot.audit.views).toEqual([
      { id: "PVTV_board", name: "Board", layout: "BOARD_LAYOUT", filter: "Status:open" },
    ]);
    expect(snapshot.audit.counts.status).toEqual({ "(unset)": 1, Done: 1, "In Progress": 1 });
    expect(snapshot.audit.counts.area).toEqual({ "(unset)": 2, "lab-cluster": 1 });
    expect(snapshot.audit.counts.repo).toEqual({
      "(unlinked)": 1,
      "developing-today/code": 1,
      "dezren39/darwin-nix": 1,
    });
  });
});

describe("items-from-pool resolution", () => {
  test("pool entry builds a GhItem carrying the Project fields", () => {
    const item = poolItemToGhItem(parseProjectItems(GQL)[0]);
    expect(item.ref).toBe("dezren39/darwin-nix#508");
    expect(item.kind).toBe("issue");
    expect(item.state).toBe("open");
    expect(item.projectStatus).toBe("In Progress");
    expect(item.projectKind).toBe("Epic");
  });

  test("liveSource.items serves pool refs from the feed and labels provenance live", async () => {
    const dir = await mkdtemp(join(tmpdir(), "pm-projects-"));
    const feedFile = join(dir, "fleet-feed.json");
    const pool = parseProjectItems(GQL);
    const projectAudit = parseProjectAudit(GQL, GQL.data.node.items.nodes, new Date().toISOString());
    await writeFile(
      feedFile,
      JSON.stringify({
        version: 1,
        generatedAt: new Date().toISOString(),
        quota: { pools: [], burn: [], choices: { hasHeadroom: [], burnBeforeReset: [], doNotStart: [] } },
        attention: [],
        projects: pool,
        projectAudit,
      }),
    );
    const cfg = loadConfig({
      PM_AGG_SOURCE: "live",
      PM_AGG_FEED_FILE: feedFile,
      PM_PROJECTOR_URL: "off",
    });
    const src = liveSource(cfg);
    const items = await src.items(["dezren39/darwin-nix#508", "developing-today/code#910"]);
    expect(items.get("dezren39/darwin-nix#508")?.title).toBe("EPIC: Basement cluster");
    expect(items.get("developing-today/code#910")?.state).toBe("closed");
    expect(src.provenance().items).toContain("live (project pool");
    const served = await src.projects();
    expect(served.length).toBe(2);
    expect(await src.projectAudit?.()).toEqual(projectAudit);
  });
});

// Fixture for the #2399 graph-edges contract: an epic, a child task
// with parent + blocked-by + blocks edges and effort/mode labels, a
// grandchild (two-level chain to the epic), an orphan whose parent is
// off-board, a PR (edges are issue-only), and an edgeless labeled
// issue (sized but ungraphed). Drafts still drop.
const GQL_EDGES = {
  data: {
    node: {
      title: "Developing Today",
      number: 4,
      url: "https://github.com/orgs/developing-today/projects/4",
      items: {
        totalCount: 6,
        pageInfo: { hasNextPage: false, endCursor: null },
        nodes: [
          {
            id: "PVTI_10",
            databaseId: 1010,
            type: "ISSUE",
            content: {
              number: 2401,
              title: "EPIC: edges test",
              state: "OPEN",
              url: "https://github.com/developing-today/code/issues/2401",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              author: { login: "dezren39" },
              labels: { nodes: [{ name: "effort/l" }] },
              parent: null,
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: { nodes: [{ name: "Epic", field: { name: "Kind" } }] },
          },
          {
            id: "PVTI_11",
            databaseId: 1011,
            type: "ISSUE",
            content: {
              number: 2402,
              title: "child task",
              state: "OPEN",
              url: "https://github.com/developing-today/code/issues/2402",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              author: { login: "dezren39" },
              labels: { nodes: [{ name: "effort/s" }, { name: "mode/async" }] },
              parent: {
                number: 2401,
                url: "https://github.com/developing-today/code/issues/2401",
                repository: { nameWithOwner: "developing-today/code" },
              },
              blockedBy: {
                nodes: [
                  {
                    number: 910,
                    url: "https://github.com/developing-today/code/issues/910",
                    repository: { nameWithOwner: "developing-today/code" },
                  },
                  { number: null, repository: { nameWithOwner: "developing-today/code" } },
                ],
              },
              blocking: {
                nodes: [
                  {
                    number: 2403,
                    url: "https://github.com/developing-today/code/issues/2403",
                    repository: { nameWithOwner: "developing-today/code" },
                  },
                ],
              },
            },
            fieldValues: { nodes: [{ name: "Task", field: { name: "Kind" } }] },
          },
          {
            id: "PVTI_12",
            databaseId: 1012,
            type: "ISSUE",
            content: {
              number: 2403,
              title: "grandchild task",
              state: "OPEN",
              url: "https://github.com/developing-today/code/issues/2403",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              parent: {
                number: 2402,
                url: "https://github.com/developing-today/code/issues/2402",
                repository: { nameWithOwner: "developing-today/code" },
              },
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: { nodes: [{ name: "Task", field: { name: "Kind" } }] },
          },
          {
            id: "PVTI_13",
            databaseId: 1013,
            type: "ISSUE",
            content: {
              number: 2405,
              title: "orphan task",
              state: "OPEN",
              url: "https://github.com/developing-today/code/issues/2405",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              parent: {
                number: 1,
                url: "https://github.com/developing-today/opencode/issues/1",
                repository: { nameWithOwner: "developing-today/opencode" },
              },
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: { nodes: [{ name: "Task", field: { name: "Kind" } }] },
          },
          {
            id: "PVTI_14",
            databaseId: 1014,
            type: "PULL_REQUEST",
            content: {
              number: 2406,
              title: "a pr",
              state: "OPEN",
              url: "https://github.com/developing-today/code/pull/2406",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              author: { login: "dezren39" },
              isDraft: false,
            },
            fieldValues: { nodes: [] },
          },
          {
            id: "PVTI_15",
            databaseId: 1015,
            type: "ISSUE",
            content: {
              number: 2407,
              title: "sized but ungraphed",
              state: "OPEN",
              url: "https://github.com/developing-today/code/issues/2407",
              repository: { nameWithOwner: "developing-today/code" },
              updatedAt: "2026-10-29T00:00:00Z",
              labels: { nodes: [{ name: "effort/m" }] },
              parent: null,
              blockedBy: { nodes: [] },
              blocking: { nodes: [] },
            },
            fieldValues: { nodes: [{ name: "Task", field: { name: "Kind" } }] },
          },
        ],
      },
    },
  },
};

type MutableEdgeFixture = {
  data: {
    node: {
      items: {
        nodes: {
          id?: string;
          content?: {
            parent?: { repository?: { nameWithOwner?: string } } | null;
            blockedBy?: { nodes?: ({ repository?: { nameWithOwner?: string } } | null)[] } | null;
            blocking?: { nodes?: ({ repository?: { nameWithOwner?: string } } | null)[] } | null;
          } | null;
        }[];
      };
    };
  };
};

describe("collector graph edges (#2399 contract)", () => {
  test("dependency connections request the supported maximum (50), not a truncating 10", () => {
    // Codex P2 on PR #2744: first: 10 silently dropped dependency edges
    // past ten; GitHub supports up to 50 per relationship type.
    expect(PROJECT_QUERY).toContain("blockedBy(first: 50)");
    expect(PROJECT_QUERY).toContain("blocking(first: 50)");
  });

  test("parses parent, blocked-by, and blocks refs; drops incomplete edge nodes", () => {
    const pool = parseProjectItems(GQL_EDGES);
    expect(pool.length).toBe(6);
    const child = pool.find((p) => p.ref === "developing-today/code#2402")!;
    expect(child.parentRef).toBe("developing-today/code#2401");
    // The numberless blocked-by node drops; the good one stays.
    expect(child.blockedBy).toEqual(["developing-today/code#910"]);
    expect(child.edgeDiagnostics).toEqual([{ relation: "blockedBy", state: "unavailable", target: null }]);
    expect(child.blocks).toEqual(["developing-today/code#2403"]);
    expect(child.labels).toEqual(["effort/s", "mode/async"]);
  });

  test("parser preserves malformed endpoints as diagnostics instead of inventing refs", () => {
    const malformed = structuredClone(GQL_EDGES) as unknown as MutableEdgeFixture;
    const child = malformed.data.node.items.nodes.find((node) => node.id === "PVTI_11")!;
    child.content!.blocking!.nodes![0]!.repository!.nameWithOwner = "bad repo";
    const parsed = parseProjectItems(malformed);
    const item = parsed.find((poolItem) => poolItem.ref === "developing-today/code#2402")!;
    expect(item.blocks).toBeUndefined();
    expect(item.edgeDiagnostics).toContainEqual({ relation: "blocks", state: "malformed", target: "bad repo#2403" });
    expect(isProjectPoolItem(item)).toBe(true);
  });

  test("an explicitly unavailable relation connection is not confused with no edges", () => {
    const unavailable = structuredClone(GQL_EDGES) as unknown as MutableEdgeFixture;
    const child = unavailable.data.node.items.nodes.find((node) => node.id === "PVTI_11")!;
    child.content!.blocking = null;
    const parsed = parseProjectItems(unavailable);
    const item = parsed.find((poolItem) => poolItem.ref === "developing-today/code#2402")!;
    expect(item.blocks).toBeUndefined();
    expect(item.edgeDiagnostics).toContainEqual({ relation: "blocks", state: "unavailable", target: null });
    expect(isProjectPoolItem(item)).toBe(true);
  });

  test("an omitted requested relation field is reported as unavailable", () => {
    const omitted = structuredClone(GQL_EDGES) as unknown as MutableEdgeFixture;
    const child = omitted.data.node.items.nodes.find((node) => node.id === "PVTI_11")!;
    delete child.content!.blocking;
    delete child.content!.parent;
    const parsed = parseProjectItems(omitted);
    const item = parsed.find((poolItem) => poolItem.ref === "developing-today/code#2402")!;
    expect(item.edgeDiagnostics).toContainEqual({ relation: "blocks", state: "unavailable", target: null });
    expect(item.edgeDiagnostics).toContainEqual({ relation: "parent", state: "unavailable", target: null });
  });

  test("epic, PR, and edgeless shapes carry no edges from the parse", () => {
    const pool = parseProjectItems(GQL_EDGES);
    const epic = pool.find((p) => p.ref === "developing-today/code#2401")!;
    expect(epic.parentRef).toBeUndefined();
    expect(epic.blockedBy).toBeUndefined();
    expect(epic.blocks).toBeUndefined();
    const pr = pool.find((p) => p.ref === "developing-today/code#2406")!;
    expect(pr.contentKind).toBe("pr");
    expect(pr.parentRef).toBeUndefined();
    expect(pr.blockedBy).toBeUndefined();
    expect(pr.blocks).toBeUndefined();
    const plain = pool.find((p) => p.ref === "developing-today/code#2407")!;
    expect(plain.parentRef).toBeUndefined();
    expect(plain.labels).toEqual(["effort/m"]);
    expect(plain.edgeDiagnostics).toBeUndefined();
  });

  test("resolveEpicRefs names the nearest epic ancestor, chains included", () => {
    const resolved = resolveEpicRefs(parseProjectItems(GQL_EDGES));
    const byRef = new Map(resolved.map((p) => [p.ref, p] as const));
    // Direct child of the epic.
    expect(byRef.get("developing-today/code#2402")?.epicRef).toBe("developing-today/code#2401");
    // Grandchild walks the two-level chain to the same epic.
    expect(byRef.get("developing-today/code#2403")?.epicRef).toBe("developing-today/code#2401");
    // The epic itself, the off-board orphan, the PR, and the plain
    // issue carry no epic membership.
    expect(byRef.get("developing-today/code#2401")?.epicRef).toBeUndefined();
    expect(byRef.get("developing-today/code#2405")?.epicRef).toBeUndefined();
    expect(byRef.get("developing-today/code#2406")?.epicRef).toBeUndefined();
    expect(byRef.get("developing-today/code#2407")?.epicRef).toBeUndefined();
    // The orphan keeps its (off-board) parent ref: absence of an epic
    // is not absence of the edge.
    expect(byRef.get("developing-today/code#2405")?.parentRef).toBe("developing-today/opencode#1");
  });

  test("resolveEpicRefs clears stale membership and resolves duplicate parents deterministically", () => {
    const base = {
      url: "u",
      projectUrl: "p",
      repo: "o/r",
      issueUrl: "i",
      title: "item",
      state: "open" as const,
      contentKind: "issue" as const,
      status: null,
      area: null,
      horizon: null,
    };
    const refs = resolveEpicRefs([
      { ...base, id: "child", ref: "o/r#3", number: 3, kind: "Task", parentRef: "o/r#2", epicRef: "o/r#99" },
      { ...base, id: "parent-z", ref: "o/r#2", number: 2, kind: "Task", parentRef: "o/r#9" },
      { ...base, id: "parent-a", ref: "o/r#2", number: 2, kind: "Task", parentRef: "o/r#1" },
      { ...base, id: "epic", ref: "o/r#1", number: 1, kind: "Epic", epicRef: "o/r#99" },
      { ...base, id: "orphan", ref: "o/r#4", number: 4, kind: "Task", epicRef: "o/r#99" },
    ]);
    expect(refs[0]?.epicRef).toBe("o/r#1");
    expect(refs[3]?.epicRef).toBeUndefined();
    expect(refs[4]?.epicRef).toBeUndefined();
    const reversed = resolveEpicRefs([...refs].reverse());
    expect(reversed.find((p) => p.ref === "o/r#3")?.epicRef).toBe("o/r#1");
  });

  test("resolveEpicRefs is cycle-safe and never invents membership", () => {
    const loop = resolveEpicRefs([
      {
        id: "A",
        url: "u",
        projectUrl: "p",
        ref: "o/r#1",
        repo: "o/r",
        number: 1,
        issueUrl: "i",
        title: "a",
        state: "open",
        contentKind: "issue",
        status: null,
        area: null,
        horizon: null,
        kind: "Task",
        parentRef: "o/r#2",
      },
      {
        id: "B",
        url: "u",
        projectUrl: "p",
        ref: "o/r#2",
        repo: "o/r",
        number: 2,
        issueUrl: "i",
        title: "b",
        state: "open",
        contentKind: "issue",
        status: null,
        area: null,
        horizon: null,
        kind: "Task",
        parentRef: "o/r#1",
      },
    ]);
    expect(loop[0]?.epicRef).toBeUndefined();
    expect(loop[1]?.epicRef).toBeUndefined();
  });

  test("resolveSpawnRollups uses direct native children, summary completion, Status, and blocking edges", () => {
    const base = parseProjectItems(GQL)[0]!;
    const parent = {
      ...base,
      id: "design-parent",
      ref: "developing-today/code#3000",
      number: 3000,
      title: "Design parent",
      labels: ["design", "design/parent"],
      subIssuesSummary: { total: 3, completed: 1 },
      blockedBy: ["developing-today/code#3003", "developing-today/code#3004"],
    };
    const children = [
      {
        ...base,
        id: "done",
        ref: "developing-today/code#3001",
        number: 3001,
        parentRef: parent.ref,
        state: "closed" as const,
        status: "Done",
      },
      {
        ...base,
        id: "active",
        ref: "developing-today/code#3002",
        number: 3002,
        parentRef: parent.ref,
        status: "In Progress",
      },
      {
        ...base,
        id: "blocking",
        ref: "developing-today/code#3003",
        number: 3003,
        parentRef: parent.ref,
        status: "Todo",
      },
      {
        ...base,
        id: "resolved-blocker",
        ref: "developing-today/code#3004",
        number: 3004,
        parentRef: parent.ref,
        state: "closed" as const,
        status: "Done",
      },
    ];

    const resolved = resolveSpawnRollups([parent, ...children]);
    expect(resolved[0]?.spawnRollup).toEqual({
      total: 3,
      done: 1,
      inProgress: 1,
      blocking: ["developing-today/code#3003"],
    });
    expect(resolved[1]?.spawnRollup).toBeUndefined();
  });

  test("resolveSpawnRollups deduplicates children across boards and recognizes existing design markers", () => {
    const base = parseProjectItems(GQL)[0]!;
    const parent = {
      ...base,
      id: "design-parent",
      ref: "developing-today/code#3100",
      number: 3100,
      labels: ["kind/design"],
      kind: "Task",
      subIssuesSummary: { total: 1, completed: 0 },
    };
    const child = {
      ...base,
      id: "active-board-a",
      ref: "developing-today/code#3101",
      number: 3101,
      parentRef: parent.ref,
      status: "In Progress",
    };
    const duplicate = { ...child, id: "active-board-b", boardId: "another-board" };

    expect(resolveSpawnRollups([parent, child, duplicate])[0]?.spawnRollup).toEqual({
      total: 1,
      done: 0,
      inProgress: 1,
      blocking: [],
    });

    const projectKindDesign = {
      ...parent,
      id: "project-kind-design",
      ref: "developing-today/code#3102",
      number: 3102,
      labels: [],
      kind: "Design",
    };
    expect(resolveSpawnRollups([projectKindDesign])[0]?.spawnRollup).toEqual({
      total: 1,
      done: 0,
      inProgress: 0,
      blocking: [],
    });
  });

  test("PROJECT_QUERY and parser carry GitHub sub-issue summary without fabricating missing counts", () => {
    expect(PROJECT_QUERY).toContain("subIssuesSummary { total completed }");
    const response = structuredClone(GQL) as unknown as {
      data: { node: { items: { nodes: Array<{ content: Record<string, unknown> }> } } };
    };
    const item = response.data.node.items.nodes[0];
    if (!item) throw new Error("fixture has no project item");
    item.content.subIssuesSummary = { total: 4, completed: 2 };
    const [parent] = parseProjectItems(response);
    expect(parent?.subIssuesSummary).toEqual({ total: 4, completed: 2 });
    expect(parseProjectItems(GQL)[0]?.subIssuesSummary).toBeUndefined();
  });
});

describe("Project #4 audit snapshot (#1218)", () => {
  test("exports field definitions, views, total items, and distributions including drafts/unlinked items", () => {
    const page = {
      data: {
        node: {
          title: "Developing Today",
          number: 4,
          url: "https://github.com/orgs/developing-today/projects/4",
          fields: {
            nodes: [
              {
                id: "PVTSSF_status",
                name: "Status",
                dataType: "SINGLE_SELECT",
                options: [
                  { id: "opt_open", name: "In Progress" },
                  { id: "opt_done", name: "Done" },
                ],
              },
              { id: "PVTSSF_area", name: "Area", dataType: "SINGLE_SELECT", options: [{ id: "opt_lab", name: "lab" }] },
            ],
          },
          views: { nodes: [{ id: "PVTV_board", name: "Board", layout: "BOARD_LAYOUT", filter: "Status:open" }] },
          items: { totalCount: 3 },
        },
      },
    };
    const audit = parseProjectAudit(
      page,
      [
        {
          content: { repository: { nameWithOwner: "developing-today/code" } },
          fieldValues: {
            nodes: [
              { name: "In Progress", field: { name: "Status" } },
              { name: "lab", field: { name: "Area" } },
            ],
          },
        },
        {
          content: { repository: { nameWithOwner: "dezren39/nix" } },
          fieldValues: { nodes: [{ name: "Done", field: { name: "Status" } }] },
        },
        { content: null, fieldValues: { nodes: [{ name: "ops", field: { name: "Area" } }] } },
      ],
      "2026-11-01T21:00:00.000Z",
    );

    expect(audit).toMatchObject({
      totalItems: 3,
      fields: [
        {
          id: "PVTSSF_status",
          name: "Status",
          dataType: "SINGLE_SELECT",
          options: [
            { id: "opt_open", name: "In Progress" },
            { id: "opt_done", name: "Done" },
          ],
        },
        { id: "PVTSSF_area", name: "Area", dataType: "SINGLE_SELECT" },
      ],
      views: [{ id: "PVTV_board", name: "Board", layout: "BOARD_LAYOUT", filter: "Status:open" }],
      counts: {
        status: { Done: 1, "In Progress": 1, "(unset)": 1 },
        area: { "(unset)": 1, lab: 1, ops: 1 },
        repo: { "(unlinked)": 1, "developing-today/code": 1, "dezren39/nix": 1 },
      },
    });
    expect(isProjectAudit(audit)).toBe(true);
    expect(isProjectAudit({ ...audit, poolTotalItems: 4 })).toBe(true);
    expect(isProjectAudit({ ...audit, poolTotalItems: 2 })).toBe(false);
    expect(isProjectAudit({ ...audit, poolTotalItems: "4" })).toBe(false);
    expect(isProjectAudit({ ...audit, counts: { ...audit.counts, status: { Done: -1 } } })).toBe(false);
    expect(isProjectAudit({ ...audit, counts: { ...audit.counts, area: { lab: 2 } } })).toBe(false);
  });

  test("query requests board schema, views, and all item field values", () => {
    expect(PROJECT_QUERY).toContain("fields(first: 100)");
    expect(PROJECT_QUERY).toContain("ProjectV2SingleSelectField { options { id name } }");
    expect(PROJECT_QUERY).toContain("views(first: 100) { nodes { id name layout filter } }");
    expect(PROJECT_QUERY).toContain("fieldValues(first: 100)");
  });
});

describe("renderProjects", () => {
  test("renders cards, both links, filter, and the disagreement badge", () => {
    const pool = parseProjectItems(GQL);
    const html = renderProjects(pool, PROV, {});
    expect(html).toContain("EPIC: Basement cluster");
    expect(html).toContain("dezren39/darwin-nix#508");
    expect(html).toContain("itemId=111");
    expect(html).toContain("⚠ project: In Progress · derived: Todo");
    expect(html).toContain("/projects?area=lab-cluster");
    const filtered = renderProjects(pool, PROV, { area: "lab-cluster" });
    expect(filtered).toContain("EPIC: Basement cluster");
    expect(filtered).not.toContain("Stage 5");
  });

  test("shows the (unset) bucket for Area-unset items and filters to it (#1143)", () => {
    const pool = parseProjectItems(GQL);
    // The fixture's Stage 5 item carries no Area; the EPIC carries lab-cluster.
    const html = renderProjects(pool, PROV, {});
    expect(html).toContain("(unset) (1)");
    expect(html).toContain(`/projects?area=${encodeURIComponent("(unset)")}`);
    expect(html).toContain("carry no Area");
    const unsetOnly = renderProjects(pool, PROV, { area: "(unset)" });
    expect(unsetOnly).toContain("Stage 5");
    expect(unsetOnly).not.toContain("EPIC: Basement cluster");
    // No unset items -> no empty unset bucket or banner.
    const noUnset = renderProjects([pool[0]], PROV, {});
    expect(noUnset).not.toContain("(unset)");
  });

  test("status/kind facets filter the pool, with counts that reconcile (#1208)", () => {
    // Oracle: a facet filter shows exactly the pool items carrying that
    // field value, and each chip count equals the number of pool items
    // carrying it — the same numbers /api/projects.json carries.
    const pool = parseProjectItems(GQL);
    const html = renderProjects(pool, PROV, {});
    expect(html).toContain("In Progress (1)");
    expect(html).toContain("Done (1)");
    expect(html).toContain("Epic (1)");
    expect(html).toContain("/projects?status=In+Progress");
    expect(html).toContain("/projects?kind=Epic");
    const byStatus = renderProjects(pool, PROV, { status: "In Progress" });
    expect(byStatus).toContain("EPIC: Basement cluster");
    expect(byStatus).not.toContain("Stage 5");
    expect(byStatus).toContain("Filters show 1 of 2 pool items.");
    const byKind = renderProjects(pool, PROV, { kind: "Epic" });
    expect(byKind).toContain("EPIC: Basement cluster");
    expect(byKind).not.toContain("Stage 5");
    // Facets compose with Area and survive in each other's links.
    const composed = renderProjects(pool, PROV, { area: "lab-cluster", status: "In Progress" });
    expect(composed).toContain("EPIC: Basement cluster");
    expect(composed).toContain("status=In+Progress");
    const none = renderProjects(pool, PROV, { area: "lab-cluster", status: "Done" });
    expect(none).not.toContain("EPIC: Basement cluster");
    expect(none).toContain("Filters show 0 of 2 pool items.");
  });

  test("Area weighted progress counts duplicate board memberships once", () => {
    const base = parseProjectItems(GQL);
    const closed = {
      ...base[0]!,
      ref: "developing-today/code#500" as RefKey,
      state: "closed" as const,
      area: "lab-cluster",
      labels: ["effort/s"],
    };
    const open = {
      ...base[1]!,
      ref: "developing-today/code#501" as RefKey,
      state: "open" as const,
      area: "lab-cluster",
      labels: ["effort/s"],
    };
    const html = renderProjects([closed, { ...closed, boardId: "satellite" }, open], PROV, {});

    expect(html).toContain("<strong>lab-cluster</strong> — 50% weighted");
    expect(html).toContain("3 items"); // raw membership count is unchanged
  });

  test("audit gap renders the draft/unlinked caveat instead of dropping it silently (#1208)", () => {
    // The fixture board has 3 items; one is an unlinked draft the parser
    // cannot resolve to a ref. Oracle: the rendered pool reconciles its
    // count against the audit board total and names the gap.
    const pool = parseProjectItems(GQL);
    const audit = parseProjectAudit(GQL, GQL.data.node.items.nodes, new Date().toISOString());
    expect(audit.totalItems).toBe(3);
    expect(pool).toHaveLength(2);
    const html = renderProjects(pool, PROV, { audit });
    expect(html).toContain("Board total 3 items");
    expect(html).toContain("draft or unlinked");
    expect(html).toContain("never silently dropped");
    const noAudit = renderProjects(pool, PROV, {});
    expect(noAudit).not.toContain("Board total");
  });
});
