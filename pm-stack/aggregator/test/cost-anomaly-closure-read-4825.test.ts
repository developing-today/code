// #4825 closure census read: pagination-exhausted, count-reconciled
// sub-issue tree reads certify; everything else suppresses.
import { describe, expect, test } from "bun:test";
import {
  productionClosureRead,
  readClosureCensus,
  type ClosureFetch,
} from "../src/cost-anomaly-closure-read.ts";
import type { CensusWindow } from "../src/cost-anomaly-census-producers.ts";

const WINDOW: CensusWindow = {
  windowKind: "week",
  windowStart: "2026-12-21T00:00:00.000Z",
  windowEnd: "2026-12-28T00:00:00.000Z",
};

type Node = { number: number; state: string; closedAt: string | null; repo?: string };

function page(nodes: Node[], total: number, hasNextPage = false, endCursor: string | null = null) {
  return {
    data: {
      repository: {
        issue: {
          subIssues: {
            totalCount: total,
            pageInfo: { hasNextPage, endCursor },
            nodes: nodes.map((n) => ({
              number: n.number,
              state: n.state,
              closedAt: n.closedAt,
              repository: { nameWithOwner: n.repo ?? "o/r" },
            })),
          },
        },
      },
    },
  };
}

/** Fetch stub keyed by `${number}:${after}`. */
function stubFetch(pages: Record<string, unknown>, status = 200): ClosureFetch {
  return async (_url, init) => {
    const body = JSON.parse(String(init.body)) as { variables: { number: number; after: string | null } };
    const key = `${body.variables.number}:${body.variables.after ?? ""}`;
    if (!(key in pages)) return new Response("missing stub", { status: 500 });
    return new Response(JSON.stringify(pages[key]), { status });
  };
}

const EPIC = { scopeKind: "epic" as const, scopeId: "o/r#1" };

describe("closure census read (#4825)", () => {
  test("recursive tree: closures inside the window count, coverage ok", async () => {
    const fetchFn = stubFetch({
      "1:": page(
        [
          { number: 2, state: "CLOSED", closedAt: "2026-12-22T10:00:00Z" },
          { number: 3, state: "OPEN", closedAt: null },
          { number: 4, state: "CLOSED", closedAt: "2026-12-01T10:00:00Z" },
        ],
        3,
      ),
      "2:": page([{ number: 5, state: "CLOSED", closedAt: "2026-12-27T23:59:59Z" }], 1),
      "3:": page([], 0),
      "4:": page([], 0),
      "5:": page([], 0),
    });
    const entries = await readClosureCensus([EPIC], WINDOW, { token: "t", fetchFn });
    expect(entries).toHaveLength(1);
    expect(entries[0]?.closedChildren).toBe(2);
    expect(entries[0]?.coverage).toEqual([
      { from: WINDOW.windowStart, to: WINDOW.windowEnd, status: "ok" },
    ]);
  });

  test("pagination is exhausted before certifying", async () => {
    const fetchFn = stubFetch({
      "1:": page([{ number: 2, state: "CLOSED", closedAt: "2026-12-22T00:00:00Z" }], 2, true, "c1"),
      "1:c1": page([{ number: 3, state: "CLOSED", closedAt: "2026-12-23T00:00:00Z" }], 2),
      "2:": page([], 0),
      "3:": page([], 0),
    });
    const entries = await readClosureCensus([EPIC], WINDOW, { token: "t", fetchFn });
    expect(entries[0]?.closedChildren).toBe(2);
    expect(entries[0]?.coverage[0]?.status).toBe("ok");
  });

  test("count mismatch suppresses instead of certifying a partial zero", async () => {
    const fetchFn = stubFetch({ "1:": page([], 5) });
    const entries = await readClosureCensus([EPIC], WINDOW, { token: "t", fetchFn });
    expect(entries[0]?.closedChildren).toBe(0);
    expect(entries[0]?.coverage[0]?.status).toBe("unknown");
  });

  test("HTTP failure suppresses; a sibling scope still certifies", async () => {
    const good = stubFetch({ "9:": page([], 0) });
    const fetchFn: ClosureFetch = async (url, init) => {
      const body = JSON.parse(String(init.body)) as { variables: { number: number } };
      if (body.variables.number === 1) return new Response("nope", { status: 502 });
      return good(url, init);
    };
    const entries = await readClosureCensus(
      [EPIC, { scopeKind: "epic", scopeId: "o/r#9" }],
      WINDOW,
      { token: "t", fetchFn },
    );
    expect(entries.map((e) => [e.scopeId, e.coverage[0]?.status])).toEqual([
      ["o/r#1", "unknown"],
      ["o/r#9", "ok"],
    ]);
  });

  test("no token, project scope, and unparseable epic scope are uncertified", async () => {
    const fetchFn = stubFetch({ "1:": page([], 0) });
    const noToken = await readClosureCensus([EPIC], WINDOW, { token: null, fetchFn });
    expect(noToken[0]?.coverage[0]?.status).toBe("unknown");
    const mixed = await readClosureCensus(
      [
        { scopeKind: "project", scopeId: "some-project" },
        { scopeKind: "epic", scopeId: "not-a-ref" },
      ],
      WINDOW,
      { token: "t", fetchFn },
    );
    expect(mixed.every((e) => e.coverage[0]?.status === "unknown")).toBe(true);
  });

  test("closed node without closedAt suppresses", async () => {
    const fetchFn = stubFetch({
      "1:": page([{ number: 2, state: "CLOSED", closedAt: null }], 1),
    });
    const entries = await readClosureCensus([EPIC], WINDOW, { token: "t", fetchFn });
    expect(entries[0]?.coverage[0]?.status).toBe("unknown");
  });

  test("production reader is undefined without a token", () => {
    expect(productionClosureRead({})).toBeUndefined();
    expect(productionClosureRead({ GITHUB_TOKEN: "  " })).toBeUndefined();
    expect(productionClosureRead({ PM_AGG_GITHUB_TOKEN: "x" })).toBeFunction();
  });
});
