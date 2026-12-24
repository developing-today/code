// The edge's checks of the platform's Workers (#15793).
//
// Oracles: a stand-in fetcher answers as a Worker would — a version
// route naming its commit, a health answer naming its version, a 404
// where no version route exists, a throw where the binding reaches
// nothing — and the check is compared with what that answer says.
// The store is the real Edge over a map: what the stateless part
// hands it is what its health-facing read gives back, and a body
// that is not a set is refused.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Edge, type KV } from "../edge/src/edge.ts";
import {
  parseWorkerCheckSet,
  probeWorker,
  probeWorkers,
  RPC_ONLY_WORKERS,
  runCheckRound,
  selfCheck,
  WORKER_BINDINGS,
  WORKER_CHECKS_KEY,
  workerCheckTargets,
  type WorkerBinding,
  type WorkerCheckSet,
} from "../edge/src/worker-checks.ts";
import { changes, NOTHING_SEEN, type Seen } from "../src/notify.ts";
import {
  type WorkerCheckSet as ScreenCheckSet,
  withWorkerChecks,
  workerCheckSet,
  workersList,
} from "../src/platform.ts";

const AT = 1_800_000_000_000;

function answering(body: unknown, status = 200): typeof fetch {
  return (async () =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "content-type": "application/json" },
    })) as unknown as typeof fetch;
}

function byPath(routes: Record<string, { body?: unknown; status?: number; text?: string }>): typeof fetch {
  return (async (input: RequestInfo | URL) => {
    const path = new URL(typeof input === "string" ? input : input instanceof URL ? input : input.url).pathname;
    const route = routes[path];
    if (!route) return new Response("not found", { status: 404 });
    if (route.text !== undefined) return new Response(route.text, { status: route.status ?? 200 });
    return new Response(JSON.stringify(route.body ?? {}), {
      status: route.status ?? 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;
}

describe("probeWorker", () => {
  test("a /version answer naming its commit is the check", async () => {
    const check = await probeWorker({ name: "pm-service", fetcher: answering({ commit: "abc123" }) }, AT);
    expect(check).toEqual({
      name: "pm-service",
      answering: true,
      commit: "abc123",
      askedAt: AT,
      via: "/version",
      status: 200,
    });
  });

  test("a version field is the commit a VERSION-stamped Worker names", async () => {
    const check = await probeWorker(
      { name: "decision-events", fetcher: answering({ ok: true, version: "def456" }) },
      AT,
    );
    expect(check.commit).toBe("def456");
    expect(check.via).toBe("/version");
  });

  test("no /version route: the health answer is asked instead", async () => {
    const fetcher = byPath({ "/health": { body: { ok: true, version: "feed42" } } });
    const check = await probeWorker({ name: "message-bridge", fetcher }, AT);
    expect(check).toMatchObject({ answering: true, commit: "feed42", via: "/health", status: 200 });
  });

  test("a binding that reaches nothing is not answering", async () => {
    const fetcher = (async () => {
      throw new Error("no such worker");
    }) as unknown as typeof fetch;
    const check = await probeWorker({ name: "gone", fetcher }, AT);
    expect(check).toEqual({
      name: "gone",
      answering: false,
      commit: null,
      askedAt: AT,
      via: null,
      status: null,
    });
  });

  test("an answer that names no commit records none, honestly", async () => {
    const fetcher = byPath({ "/version": { text: "hello" } });
    const check = await probeWorker({ name: "plain", fetcher }, AT);
    expect(check).toMatchObject({ answering: true, commit: null, via: "/version", status: 200 });
  });
});

describe("probeWorkers and selfCheck", () => {
  test("the set is sorted by name and stamped once", async () => {
    const set = await probeWorkers(
      [
        { name: "zeta", fetcher: answering({ commit: "z1" }) },
        { name: "alpha", fetcher: answering({ commit: "a1" }) },
      ],
      AT,
    );
    expect(set.askedAt).toBe(AT);
    expect(set.checks.map((c) => c.name)).toEqual(["alpha", "zeta"]);
    expect(set.checks.every((c) => c.askedAt === AT)).toBe(true);
  });

  test("the edge's own record comes from its VERSION var", () => {
    expect(selfCheck("pm-console-edge", "cafe01", AT)).toMatchObject({
      answering: true,
      commit: "cafe01",
      via: "self",
    });
    expect(selfCheck("pm-console-edge", undefined, AT).commit).toBeNull();
  });
});

describe("the binding roster", () => {
  // Oracles: the repository itself — the platform's list of Workers
  // and the edge's own wrangler file. Every Worker the list says is
  // in service is asked on the schedule: by binding, or (the edge
  // itself) by selfCheck.
  const listed = workersList(JSON.parse(readFileSync(join(import.meta.dir, "../../platform/workers.json"), "utf8")));
  const wrangler = readFileSync(join(import.meta.dir, "../edge/wrangler.jsonc"), "utf8");

  test("every in-service Worker is on the roster, and nothing else is", () => {
    const inService = listed.workers
      .filter((w) => w.state === "in service")
      .map((w) => w.name)
      .sort();
    const boundNames = WORKER_BINDINGS.map((spec) => spec.name);
    const roster = [...boundNames, ...RPC_ONLY_WORKERS, "pm-console-edge"].sort();
    expect(roster).toEqual(inService);
    expect(new Set(roster).size).toBe(roster.length);
    expect(new Set(WORKER_BINDINGS.map((spec) => spec.binding)).size).toBe(WORKER_BINDINGS.length);
    for (const name of RPC_ONLY_WORKERS) {
      const row = listed.workers.find((w) => w.name === name);
      expect([name, row?.state, row?.address]).toEqual([name, "in service", null]);
      expect([name, wrangler.includes(`"service": "${name}"`)]).toEqual([name, false]);
    }
  });

  test("wrangler.jsonc declares the binding for every roster entry", () => {
    for (const spec of WORKER_BINDINGS) {
      const service = spec.service ?? spec.name;
      expect([spec.name, wrangler.includes(`"binding": "${spec.binding}", "service": "${service}"`)]).toEqual([
        spec.name,
        true,
      ]);
    }
  });

  test("targets are the configured bindings, in roster order, asked through the binding", async () => {
    const configured = new Set(["PKARR", "BRIDGE", "GITHUB_CI"]);
    const resolve = (binding: string): WorkerBinding | undefined =>
      configured.has(binding) ? { fetch: answering({ commit: `c-${binding}` }) } : undefined;
    const targets = workerCheckTargets(resolve);
    expect(targets.map((t) => t.name)).toEqual(["message-bridge", "github-ci", "pkarr"]);
    const check = await probeWorker(targets[0], AT);
    expect(check).toMatchObject({ name: "message-bridge", answering: true, commit: "c-BRIDGE" });
  });

  test("scheduled round records pm-service health and a failed binding with one timestamp", async () => {
    const set = await runCheckRound(
      (binding) => {
        if (binding === "PM_SERVICE") {
          return {
            fetch: byPath({ "/health": { body: { ok: true, service: "pm-service", version: "full-commit-42" } } }),
          };
        }
        if (binding === "DECISION_EVENTS") {
          return {
            fetch: async () => {
              throw new Error("binding unavailable");
            },
          };
        }
        return undefined;
      },
      "pm-console-edge",
      "edge-commit-9",
      AT,
    );

    expect(set.askedAt).toBe(AT);
    expect(set.checks).toEqual([
      { name: "decision-events", answering: false, commit: null, askedAt: AT, via: null, status: null },
      { name: "pm-console-edge", answering: true, commit: "edge-commit-9", askedAt: AT, via: "self", status: null },
      { name: "pm-service", answering: true, commit: "full-commit-42", askedAt: AT, via: "/health", status: 200 },
    ]);
  });

  test("with every binding configured the round covers the whole roster", () => {
    const targets = workerCheckTargets(() => ({ fetch: answering({}) }));
    expect(targets.map((t) => t.name)).toEqual(WORKER_BINDINGS.map((spec) => spec.name));
  });
});

describe("parseWorkerCheckSet", () => {
  const set: WorkerCheckSet = {
    askedAt: AT,
    checks: [
      { name: "pm-service", answering: true, commit: "abc123", askedAt: AT, via: "/version", status: 200 },
      { name: "gone", answering: false, commit: null, askedAt: AT, via: null, status: null },
    ],
  };

  test("a written set reads back whole", () => {
    expect(parseWorkerCheckSet(JSON.parse(JSON.stringify(set)))).toEqual(set);
  });

  test("anything else is not a set", () => {
    expect(parseWorkerCheckSet(null)).toBeNull();
    expect(parseWorkerCheckSet({})).toBeNull();
    expect(parseWorkerCheckSet({ askedAt: AT, checks: [{ name: 1 }] })).toBeNull();
    expect(parseWorkerCheckSet({ askedAt: "now", checks: [] })).toBeNull();
  });
});

describe("the Edge keeps a round", () => {
  function makeEdge() {
    const store = new Map<string, unknown>();
    const kv: KV = {
      get: async (key: string) => store.get(key),
      put: async (key: string, value: unknown) => {
        store.set(key, value);
      },
      delete: async (key: string) => {
        store.delete(key);
      },
    } as KV;
    return { edge: new Edge({ kv }), store };
  }

  const set: WorkerCheckSet = {
    askedAt: AT,
    checks: [{ name: "pm-service", answering: true, commit: "abc123", askedAt: AT, via: "/health", status: 200 }],
  };

  test("what the stateless part hands over is what is kept", async () => {
    const { edge, store } = makeEdge();
    const res = await edge.fetch(
      new Request("https://pm.internal/internal/worker-checks", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(set),
      }),
    );
    expect(res.status).toBe(200);
    expect(await edge.lastWorkerChecks()).toEqual(set);
    expect(store.get(WORKER_CHECKS_KEY)).toEqual(set);
  });

  test("a body that is not a set is refused and nothing is kept", async () => {
    const { edge } = makeEdge();
    const res = await edge.fetch(
      new Request("https://pm.internal/internal/worker-checks", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ askedAt: AT, checks: [{ name: 7 }] }),
      }),
    );
    expect(res.status).toBe(400);
    expect(await edge.lastWorkerChecks()).toBeNull();
  });
});

// --- step 3 of #13494: the screen's read of the round, and the telling
// of a Worker that stops answering. Oracles written out by hand: the
// round below is what the edge's store holds; what the screen may
// make of it, and what the owner is told, is spelled out case by case.

const ROUND = {
  askedAt: AT,
  checks: [
    { name: "mcpx", answering: true, commit: "abc1234def", askedAt: AT, via: "/version", status: 200 },
    { name: "pkarr", answering: false, commit: null, askedAt: AT, via: null, status: null },
  ],
};

test("the screen reads a round whole or not at all", () => {
  expect(workerCheckSet(ROUND)).toEqual(ROUND as ScreenCheckSet);
  for (const bad of [
    null,
    "a round",
    { askedAt: "just now", checks: [] },
    { askedAt: AT, checks: "mcpx" },
    { askedAt: AT, checks: [{ name: "mcpx", answering: "yes", commit: null, askedAt: AT, via: null, status: null }] },
    { askedAt: AT, checks: [{ name: "mcpx", answering: true, commit: 7, askedAt: AT, via: null, status: null }] },
    { askedAt: AT, checks: [{ name: "mcpx", answering: true, commit: null, askedAt: AT, via: null, status: "200" }] },
  ]) {
    expect(workerCheckSet(bad)).toBeNull();
  }
});

test("the list's rows carry the round's answer for each, and no more", () => {
  const rows = [{ name: "mcpx" }, { name: "pkarr" }, { name: "voice-line" }];
  const merged = withWorkerChecks(rows, workerCheckSet(ROUND));
  expect(merged.map((w) => [w.name, w.check?.answering ?? null])).toEqual([
    ["mcpx", true],
    ["pkarr", false],
    ["voice-line", null],
  ]);
  expect(merged[0].check?.commit).toBe("abc1234def");
  // No round: every row carries null, and the rows are otherwise as given.
  expect(withWorkerChecks(rows, null)).toEqual(rows.map((w) => ({ ...w, check: null })));
});

test("a Worker that stops answering is told of once, and again only after it answers once more", () => {
  const primed: Seen = { ...NOTHING_SEEN, primed: true };
  const tell = (seen: Seen, workers: { name: string; answering: boolean }[] | null) => changes(seen, { workers }, AT);
  let step = tell(primed, [{ name: "pkarr", answering: false }]);
  expect(step.messages).toHaveLength(1);
  expect(step.messages[0]).toMatchObject({ cls: "trouble", tag: "worker-pkarr", url: "/console/#more/platform" });
  expect(step.messages[0].body).toContain("pkarr");
  expect(step.seen.workersDown).toEqual(["pkarr"]);
  // Still down on the next round: not told again.
  step = tell(step.seen, [{ name: "pkarr", answering: false }]);
  expect(step.messages).toHaveLength(0);
  // A round that could not be read changes nothing.
  step = tell(step.seen, null);
  expect(step.messages).toHaveLength(0);
  expect(step.seen.workersDown).toEqual(["pkarr"]);
  // Answering again re-arms it, silently.
  step = tell(step.seen, [{ name: "pkarr", answering: true }]);
  expect(step.messages).toHaveLength(0);
  expect(step.seen.workersDown).toEqual([]);
  step = tell(step.seen, [{ name: "pkarr", answering: false }]);
  expect(step.messages).toHaveLength(1);
  // The first pass only takes stock: nothing is told of a Worker
  // already down when watching starts.
  const first = changes(NOTHING_SEEN, { workers: [{ name: "pkarr", answering: false }] }, AT);
  expect(first.messages).toHaveLength(0);
  expect(first.seen.workersDown).toEqual(["pkarr"]);
});
