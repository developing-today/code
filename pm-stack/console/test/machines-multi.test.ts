// Slice 1 of #13492: a second machine enrolls under its own key with
// owner approval, reports under that key, and can be removed. Legacy
// single-key reports keep working.
// Oracle: the Machines answer lists each enrolled machine by the name it
// reported, a removed key's reports are refused, and the first machine's
// reports still succeed.
import { describe, expect, test } from "bun:test";
import { Edge, type KV } from "../edge/src/edge.ts";
import { readConfig } from "../src/config.ts";
import { clearJwksCache } from "../src/auth.ts";
import type { EdgeConfig } from "../src/edge-proto.ts";
import { keyId, newKeyPair, sign } from "../src/edge-proto.ts";
import { asThePlatformFetch, signer } from "./support.ts";
import { EdgeLink } from "../src/sync.ts";
import { memoryStore } from "../src/store.ts";
import { MAX_MACHINES } from "../src/edge-proto.ts";

const HOST = "pm.example";
const OWNER = "owner@example.com";
const ISSUER = {
  name: "cloudflare-access",
  issuer: "https://team.cloudflareaccess.com",
  jwksUri: "https://team.cloudflareaccess.com/cdn-cgi/access/certs",
  audience: "aud-1",
  source: "access" as const,
};
const START = Date.parse("2026-11-22T12:00:00Z");

function makeKv() {
  const stored = new Map<string, unknown>();
  const kv: KV = {
    get: async (key) => structuredClone(stored.get(key)),
    put: async (key, value) => {
      stored.set(key, structuredClone(value));
    },
    delete: async (key) => {
      stored.delete(key);
    },
  };
  return { kv, stored };
}

async function setup(ownTree?: string) {
  clearJwksCache();
  const now = { t: START };
  const clock = () => now.t;
  const access = await signer("k1");
  const outward = async (url: string | URL | Request) => {
    const u = String(url);
    if (u === ISSUER.jwksUri) return { ok: true, status: 200, json: async () => ({ keys: [access.jwk] }) };
    throw new Error(`unexpected fetch ${u}`);
  };
  const { kv } = makeKv();
  const freshEdge = () =>
    new Edge({ kv, now: clock, fetchImpl: asThePlatformFetch(outward) as never, ...(ownTree ? { ownTree } : {}) });
  let edge = freshEdge();
  const cfg = readConfig({ HOME: "/h", PM_CONSOLE_OWNER_EMAILS: OWNER });
  cfg.issuers = [ISSUER];
  const edgeConfig: EdgeConfig = {
    owners: [OWNER],
    certNames: [],
    issuers: [ISSUER],
    repo: cfg.repo,
    queue: cfg.queue,
    androidPackage: cfg.androidPackage,
    androidFingerprints: [],
    androidApp: false,
    queueDbUrl: cfg.queueDbUrl,
    queueTokenName: cfg.queueTokenName,
    promptLabel: cfg.promptLabel,
    needsRepos: cfg.needsRepos,
  };
  const token = (claims: Record<string, unknown> = {}) =>
    access.sign({
      iss: ISSUER.issuer,
      aud: [ISSUER.audience],
      exp: now.t / 1000 + 600,
      iat: now.t / 1000 - 5,
      sub: "u1",
      email: OWNER,
      ...claims,
    });
  const browse = (path: string, init: { method?: string; body?: unknown; token?: string | null } = {}) =>
    edge.fetch(
      new Request(`https://${HOST}${path}`, {
        method: init.method ?? (init.body === undefined ? "GET" : "POST"),
        body: init.body === undefined ? undefined : JSON.stringify(init.body),
        headers: {
          ...(init.token === null ? {} : { "cf-access-jwt-assertion": init.token ?? "t" }),
          ...(init.body === undefined && init.method !== "DELETE"
            ? {}
            : { "content-type": "application/json", "x-pm-console": "1" }),
        },
      }),
    );
  const ownerBrowse = async (path: string, init: { method?: string; body?: unknown } = {}) =>
    browse(path, { ...init, token: await token() });
  return {
    get edge() {
      return edge;
    },
    restart: () => {
      edge = freshEdge();
    },
    kv,
    now,
    clock,
    edgeConfig,
    browse,
    ownerBrowse,
    token,
  };
}

async function syncAs(
  s: Awaited<ReturnType<typeof setup>>,
  pair: { publicJwk: { kty: "EC"; crv: "P-256"; x: string; y: string }; privateJwk: JsonWebKey },
  name: string,
  at: number,
  options: {
    actions?: string[];
    legacy?: boolean;
    acks?: { id: string; ok: boolean }[];
    tree?: string;
    sections?: { name: string; at: number; hash: string; data: unknown }[];
    reportSections?: string[];
  } = {},
) {
  const kid = await keyId(pair.publicJwk);
  const body = new TextEncoder().encode(
    JSON.stringify({
      v: 1,
      at,
      ...(options.tree ? { tree: options.tree } : {}),
      ...(options.legacy
        ? {}
        : {
            machine: {
              name,
              actions: options.actions ?? ["task.move"],
              sections: options.reportSections ?? ["board"],
            },
          }),
      config: s.edgeConfig,
      sections: options.sections ?? [],
      have: Object.fromEntries((options.sections ?? []).map((x) => [x.name, { hash: x.hash, at: x.at }])),
      acks: options.acks ?? [],
      phones: { devices: [], removed: [] },
    }),
  );
  return {
    kid,
    res: await s.edge.fetch(
      new Request(`https://${HOST}/console/edge/sync`, {
        method: "POST",
        headers: { "x-pm-key": kid, "x-pm-signature": await sign(pair.privateJwk, body) },
        body,
      }),
    ),
  };
}

describe("key-bound multi-machine routing (#13492 slice 2)", () => {
  test("distinct capabilities, duplicate names, restart, wrong-key ack and legacy reports", async () => {
    // Oracle: the selected signing key alone receives and settles work;
    // no directive may relay a second machine's action to the first tunnel.
    const s = await setup();
    const first = await newKeyPair();
    const second = await newKeyPair();
    const firstKid = await keyId(first.publicJwk);
    const secondKid = await keyId(second.publicJwk);
    await s.edge.fetch(
      new Request("https://pm.internal/internal/key", {
        method: "POST",
        body: JSON.stringify({ key: first.publicJwk }),
      }),
    );
    // The first report supplies Access/owner configuration before an
    // authenticated owner can mint the second machine's enrollment code.
    s.now.t += 1000;
    expect((await syncAs(s, first, "same-name", s.now.t)).res.status).toBe(200);
    const { code } = (await (await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} })).json()) as {
      code: string;
    };
    expect(
      (
        await s.edge.fetch(
          new Request(`https://${HOST}/console/edge/enroll`, {
            method: "POST",
            body: JSON.stringify({ key: second.publicJwk, code }),
          }),
        )
      ).status,
    ).toBe(200);
    const sync = async (
      pair: typeof first,
      actions: string[],
      extra: { legacy?: boolean; acks?: { id: string; ok: boolean }[] } = {},
    ) => {
      s.now.t += 1000;
      return (await syncAs(s, pair, "same-name", s.now.t, { actions, ...extra })).res;
    };
    await sync(first, ["task.move"]);
    await sync(second, ["issue.comment"]);
    const act = (id: string, kind: string, args: unknown) =>
      s.ownerBrowse("/console/api/act", { body: { id, kind, args } });
    const relayed = await act("00000000-0000-4000-8000-000000000001", "task.move", { task: 21016, to: "first" });
    expect(relayed.headers.get("x-pm-next")).toBe("relay");
    expect(await relayed.json()).toMatchObject({ forKid: firstKid });
    const held = await act("00000000-0000-4000-8000-000000000002", "issue.comment", {
      issue: 301,
      text: "second only",
    });
    expect(held.headers.get("x-pm-next")).toBeNull();
    expect(await held.json()).toMatchObject({ held: true });
    s.restart();
    const wrong = await sync(first, ["task.move", "issue.comment"], {
      acks: [{ id: "00000000-0000-4000-8000-000000000002", ok: true }],
    });
    expect(await wrong.json()).toMatchObject({ commands: [] });
    const machines = (await (await s.ownerBrowse("/console/api/machines")).json()) as {
      held: { id: string; forKid: string }[];
    };
    expect(machines.held).toContainEqual(
      expect.objectContaining({ id: "00000000-0000-4000-8000-000000000002", forKid: secondKid }),
    );
    // Capability changes on the other key and identical names do not steal it.
    const delivered = await sync(second, ["issue.comment"]);
    expect(await delivered.json()).toMatchObject({
      commands: [{ id: "00000000-0000-4000-8000-000000000002", forKid: secondKid }],
    });
    // A retry with the same action id cannot relay to the first machine,
    // even after that machine starts advertising the same capability.
    const retry = await act("00000000-0000-4000-8000-000000000002", "issue.comment", {
      issue: 301,
      text: "second only",
    });
    expect(retry.headers.get("x-pm-next")).toBeNull();
    expect(await retry.json()).toMatchObject({ held: true });
    expect(await (await sync(first, ["task.move", "issue.comment"])).json()).toMatchObject({ commands: [] });
    s.restart();
    // Same signed key can acknowledge even with an older, nameless report.
    await sync(second, [], { legacy: true, acks: [{ id: "00000000-0000-4000-8000-000000000002", ok: true }] });
    expect(((await (await s.ownerBrowse("/console/api/machines")).json()) as { held: unknown[] }).held).toEqual([]);
    const settledRetry = await act("00000000-0000-4000-8000-000000000002", "issue.comment", {
      issue: 301,
      text: "second only",
    });
    expect(settledRetry.headers.get("x-pm-next")).toBeNull();
    expect(await settledRetry.json()).toMatchObject({ ok: true, again: true });
    await sync(second, ["issue.comment"]);
    const none = await act("none-act", "pr.merge", { pr: 7 });
    expect(none.status).toBe(503);
    expect(none.headers.get("x-pm-next")).toBeNull();
    expect(await none.json()).toMatchObject({ noneCapable: true });
    // Subject order crosses key boundaries: a newer action assigned to
    // the first machine cannot pass older work waiting for the second.
    await sync(first, ["task.move"]);
    const olderId = "00000000-0000-4000-8000-000000000004";
    const newerId = "00000000-0000-4000-8000-000000000005";
    expect(await (await act(olderId, "issue.comment", { issue: 302, text: "older" })).json()).toMatchObject({
      held: true,
    });
    await sync(first, ["task.move", "issue.comment"]);
    expect(await (await act(newerId, "issue.comment", { issue: 302, text: "newer" })).json()).toMatchObject({
      held: true,
    });
    expect(await (await sync(first, ["task.move", "issue.comment"])).json()).toMatchObject({ commands: [] });
    expect(await (await sync(second, ["issue.comment"])).json()).toMatchObject({ commands: [{ id: olderId }] });
    await sync(second, ["issue.comment"], { acks: [{ id: olderId, ok: true }] });
    // Retrying completed work while a newer subject action waits must
    // return its terminal answer, never enqueue it behind that action.
    expect(await (await act(olderId, "issue.comment", { issue: 302, text: "older" })).json()).toMatchObject({
      ok: true,
      again: true,
    });
    expect(await (await sync(first, ["task.move", "issue.comment"])).json()).toMatchObject({
      commands: [{ id: newerId }],
    });
    await sync(first, ["task.move"], { acks: [{ id: newerId, ok: true }] });
    // A second machine's fresh report does not revive a stale first tunnel.
    s.now.t += 121000;
    await sync(second, ["issue.comment"]);
    const stale = await act("00000000-0000-4000-8000-000000000003", "task.move", { task: 21017, to: "first" });
    expect(stale.headers.get("x-pm-next")).toBeNull();
    expect(await stale.json()).toMatchObject({ held: true });
    expect(await (await sync(second, ["issue.comment"])).json()).toMatchObject({ commands: [] });
    expect(await (await sync(first, ["task.move"])).json()).toMatchObject({
      commands: [{ id: "00000000-0000-4000-8000-000000000003", forKid: firstKid }],
    });
  });
});

describe("sessions across machines (#13491)", () => {
  test("the core document carries every reporting machine's sessions, each tagged with its machine", async () => {
    // Oracle: #13491 — sessions are known only to the machine running
    // them; with more than one machine the screen shows them by
    // machine. Before this slice the edge kept one shared sessions
    // copy, so the last machine to report replaced the others'.
    const s = await setup();
    const first = await newKeyPair();
    const second = await newKeyPair();
    const secondKid = await keyId(second.publicJwk);
    await s.edge.fetch(
      new Request("https://pm.internal/internal/key", {
        method: "POST",
        body: JSON.stringify({ key: first.publicJwk }),
      }),
    );
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);
    const { code } = (await (await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} })).json()) as {
      code: string;
    };
    expect(
      (
        await s.edge.fetch(
          new Request(`https://${HOST}/console/edge/enroll`, {
            method: "POST",
            body: JSON.stringify({ key: second.publicJwk, code }),
          }),
        )
      ).status,
    ).toBe(200);

    const moving = (id: string, last: string) => ({
      id,
      title: `session ${id}`,
      agent: "xaltha",
      model: "m",
      where: "code/pm-stack",
      last,
      tools: 0,
      messages: 1,
    });
    const report = async (pair: typeof first, name: string, hash: string, data: unknown) => {
      s.now.t += 1000;
      const res = (
        await syncAs(s, pair, name, s.now.t, {
          reportSections: ["board", "sessions"],
          sections: [{ name: "sessions", at: s.now.t, hash, data }],
        })
      ).res;
      expect(res.status).toBe(200);
    };
    // The laptop reports first, the desktop second: the desktop's
    // report must not replace the laptop's sessions.
    await report(first, "laptop", "hash-laptop-1", {
      moving: [moving("s-laptop", "2026-11-22T11:59:00Z")],
      waiting: [{ id: "w-laptop", title: "needs the owner", ref: "issue/1", why: "a decision" }],
    });
    await report(second, "desktop", "hash-desktop-1", {
      moving: [moving("s-desktop", "2026-11-22T11:58:00Z")],
      waiting: [],
    });

    const core = async () =>
      (await (await s.ownerBrowse("/console/api/doc/core")).json()) as {
        sessions: {
          moving: { id: string; machine?: string }[];
          waiting: { id: string; machine?: string }[];
          machines?: { name: string; moving: number; waiting: number }[];
        } | null;
      };
    const sessions = (await core()).sessions;
    expect(sessions).not.toBeNull();
    // Both machines' moving sessions, newest activity first, each
    // saying which machine it runs on.
    expect(sessions!.moving.map((m) => [m.id, m.machine])).toEqual([
      ["s-laptop", "laptop"],
      ["s-desktop", "desktop"],
    ]);
    expect(sessions!.waiting.map((m) => [m.id, m.machine])).toEqual([["w-laptop", "laptop"]]);
    expect(sessions!.machines).toEqual([
      { name: "desktop", moving: 1, waiting: 0 },
      { name: "laptop", moving: 1, waiting: 1 },
    ]);
    // The merged answer is kept across the edge's own restarts: the
    // per-machine copies are in storage, not in this object's memory.
    s.restart();
    expect((await core()).sessions!.moving.map((m) => m.id).sort()).toEqual(["s-desktop", "s-laptop"]);
    // A removed machine's sessions leave with it: they were that
    // machine's live state, not the app's shared state.
    const removeRes = await s.ownerBrowse(`/console/api/machines/${secondKid}`, { method: "DELETE" });
    expect(removeRes.status).toBe(200);
    const after = (await core()).sessions!;
    // One machine again: its copy is served exactly as it reported it,
    // with no by-machine shape — that appears only while a second
    // machine's sessions are joined.
    expect(after.moving.map((m) => m.id)).toEqual(["s-laptop"]);
    expect(after.moving[0].machine).toBeUndefined();
    expect(after.waiting.map((m) => m.id)).toEqual(["w-laptop"]);
    expect(after.machines).toBeUndefined();
  });
});

describe("second machine enrollment (#13492 slice 1)", () => {
  test("owner-approved enroll, per-key reports, removal, legacy compat", async () => {
    const s = await setup();
    // First machine enrolls the legacy way (through the tunnel).
    const first = await newKeyPair();
    const firstKid = await keyId(first.publicJwk);
    const keyed = await s.edge.fetch(
      new Request("https://pm.internal/internal/key", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ key: first.publicJwk }),
      }),
    );
    expect(await keyed.json()).toEqual({ ok: true });
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);

    // Owner mints an enrollment code for the second machine.
    s.now.t += 1000;
    const codeRes = await s.ownerBrowse("/console/api/machines/enroll-code", { method: "POST", body: {} });
    expect(codeRes.status).toBe(200);
    const { code } = (await codeRes.json()) as { code: string };
    expect(typeof code).toBe("string");

    // Second machine enrolls with the code and its own public key.
    const second = await newKeyPair();
    const enrollRes = await s.edge.fetch(
      new Request(`https://${HOST}/console/edge/enroll`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ key: second.publicJwk, code }),
      }),
    );
    expect(enrollRes.status).toBe(200);

    // Both report under their own keys; the Machines screen names both.
    s.now.t += 1000;
    expect((await syncAs(s, second, "desktop", s.now.t)).res.status).toBe(200);
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);
    const machines = (await (await s.ownerBrowse("/console/api/machines")).json()) as {
      machines: { name: string }[];
    };
    expect(machines.machines.map((m) => m.name).sort()).toEqual(["desktop", "laptop"]);

    // Removal revokes: the removed key's reports are refused, the first still works.
    const secondKid = await keyId(second.publicJwk);
    const removeRes = await s.ownerBrowse(`/console/api/machines/${secondKid}`, { method: "DELETE" });
    expect(removeRes.status).toBe(200);
    s.now.t += 1000;
    // Removed: gone (410 names the removal; it is not a bad signature).
    expect((await syncAs(s, second, "desktop", s.now.t)).res.status).toBe(410);
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);
    const after = (await (await s.ownerBrowse("/console/api/machines")).json()) as {
      machines: { name: string }[];
    };
    expect(after.machines.map((m) => m.name)).toEqual(["laptop"]);
    expect(firstKid).not.toBe(secondKid);
  });
});

describe("enrolled machine on other code than the Worker's (#13833)", () => {
  test("the Machines answer says how long an enrolled machine has diverged, once it has lasted", async () => {
    // Oracle: #13833 — the divergence saying is per machine: an
    // enrolled machine that runs other console code than the Worker's
    // is named with its duration; the first machine, which reported
    // no tree, is never named.
    const s = await setup("b".repeat(40));
    const first = await newKeyPair();
    const second = await newKeyPair();
    const secondKid = await keyId(second.publicJwk);
    await s.edge.fetch(
      new Request("https://pm.internal/internal/key", {
        method: "POST",
        body: JSON.stringify({ key: first.publicJwk }),
      }),
    );
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);
    const { code } = (await (await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} })).json()) as {
      code: string;
    };
    expect(
      (
        await s.edge.fetch(
          new Request(`https://${HOST}/console/edge/enroll`, {
            method: "POST",
            body: JSON.stringify({ key: second.publicJwk, code }),
          }),
        )
      ).status,
    ).toBe(200);
    // The enrolled machine reports a tree that is not the Worker's.
    s.now.t += 1000;
    const began = s.now.t;
    expect((await syncAs(s, second, "desktop", s.now.t, { tree: "c".repeat(40) })).res.status).toBe(200);
    const machines = async () =>
      (await (await s.ownerBrowse("/console/api/machines")).json()) as {
        machines: { kid?: string; treeDivergedFor?: number }[];
      };
    // Only just begun: nothing is said yet.
    expect((await machines()).machines.find((m) => m.kid === secondKid)?.treeDivergedFor).toBeUndefined();
    s.now.t += 6 * 60_000;
    const said = (await machines()).machines;
    expect(said.find((m) => m.kid === secondKid)?.treeDivergedFor).toBe(s.now.t - began);
    expect(said.find((m) => m.kid !== secondKid)?.treeDivergedFor).toBeUndefined();
    // Kept across the edge's own restarts.
    s.restart();
    expect((await machines()).machines.find((m) => m.kid === secondKid)?.treeDivergedFor).toBe(s.now.t - began);
  });
});

describe("a machine started with the owner's code (#13492 slice 3)", () => {
  // Oracle: the console on the second machine, given the code the owner
  // minted, enrolls its own key before its first report; the report is
  // then taken and the Machines answer names it. A code that ran out is
  // refused once and not offered again.
  const linkFor = (s: Awaited<ReturnType<typeof setup>>, code: string | null, logs: string[]) => {
    const calls: string[] = [];
    const link = new EdgeLink({
      url: `https://${HOST}`,
      keys: memoryStore(),
      done: memoryStore(),
      enrollCode: code,
      machine: () => ({ name: "desktop", actions: ["pr.merge"] }),
      docs: {
        snapshot: () => [],
        names: () => [],
        recentActs: () => [],
        keepAlive: () => {},
        current: async () => [],
        watched: () => false,
      } as never,
      phones: { links: async () => ({}) as never, mergeLinks: async () => {} },
      config: async () => s.edgeConfig,
      run: async () => {},
      fetchImpl: (async (url: string, init: RequestInit) => {
        calls.push(new URL(url).pathname);
        return s.edge.fetch(new Request(url, init));
      }) as never,
      now: s.clock,
      log: (line) => logs.push(line),
    });
    return { link, calls };
  };

  // The edge knows its owner from the first machine's report: before
  // it, nothing is answered for the owner, minting a code included.
  const withFirst = async (s: Awaited<ReturnType<typeof setup>>) => {
    const first = await newKeyPair();
    await s.edge.fetch(
      new Request("https://pm.internal/internal/key", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ key: first.publicJwk }),
      }),
    );
    s.now.t += 1000;
    expect((await syncAs(s, first, "laptop", s.now.t)).res.status).toBe(200);
    return first;
  };

  test("enrolls with the code, then reports under its own key", async () => {
    const s = await setup();
    await withFirst(s);
    const minted = await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} });
    const { code } = (await minted.json()) as { code: string };
    const logs: string[] = [];
    const { link, calls } = linkFor(s, code.toLowerCase(), logs);
    s.now.t += 1000;
    expect(await link.once()).not.toBeNull();
    expect(calls).toEqual(["/console/edge/enroll", "/console/edge/sync"]);
    expect(logs.some((l) => l.startsWith("enrolled with the edge"))).toBe(true);
    // Used once: the next report goes alone.
    s.now.t += 1000;
    expect(await link.once()).not.toBeNull();
    expect(calls.slice(2)).toEqual(["/console/edge/sync"]);
    const answer = (await (await s.ownerBrowse("/console/api/machines")).json()) as {
      machines: { name: string; enrolled?: boolean }[];
    };
    expect(answer.machines.map((m) => [m.name, m.enrolled === true])).toEqual([
      ["laptop", false],
      ["desktop", true],
    ]);
  });

  test("a code that ran out is refused once, and the report is turned away", async () => {
    const s = await setup();
    await withFirst(s);
    const minted = await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} });
    const { code } = (await minted.json()) as { code: string };
    s.now.t += 16 * 60_000;
    const logs: string[] = [];
    const { link, calls } = linkFor(s, code, logs);
    expect(await link.enroll()).toBe("refused");
    expect(await link.enroll()).toBeNull();
    expect(await link.once()).toBeNull();
    expect(calls).toEqual(["/console/edge/enroll", "/console/edge/sync"]);
    expect(logs.some((l) => l.includes("mint another on the Machines screen"))).toBe(true);
  });

  test("no code: nothing is enrolled", async () => {
    const s = await setup();
    const { link, calls } = linkFor(s, null, []);
    expect(await link.enroll()).toBeNull();
    expect(calls).toEqual([]);
  });

  test("past the limit of machines a code is refused and kept for later", async () => {
    const s = await setup();
    await withFirst(s);
    const enrollOne = async (code: string) => {
      const pair = await newKeyPair();
      return s.edge.fetch(
        new Request(`https://${HOST}/console/edge/enroll`, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ key: pair.publicJwk, code }),
        }),
      );
    };
    const mint = async () =>
      ((await (await s.ownerBrowse("/console/api/machines/enroll-code", { body: {} })).json()) as { code: string })
        .code;
    for (let i = 0; i < MAX_MACHINES; i++) expect((await enrollOne(await mint())).status).toBe(200);
    const extra = await mint();
    const refused = await enrollOne(extra);
    expect(refused.status).toBe(409);
    // Removing one makes room, and the same code still works.
    const listed = (await (await s.ownerBrowse("/console/api/machines")).json()) as {
      machines: { kid: string; enrolled?: boolean }[];
    };
    const enrolled = listed.machines.filter((m) => m.enrolled === true);
    expect(enrolled.length).toBe(MAX_MACHINES);
    expect((await s.ownerBrowse(`/console/api/machines/${enrolled[0].kid}`, { method: "DELETE" })).status).toBe(200);
    expect((await enrollOne(extra)).status).toBe(200);
  });
});

describe("PM_CONSOLE_ENROLL_CODE (#13492)", () => {
  test("is read as the screen shows it, and needs the edge it enrolls with", () => {
    const base = { HOME: "/h", PM_CONSOLE_OWNER_EMAILS: OWNER, PM_CONSOLE_EDGE_URL: `https://${HOST}` };
    expect(readConfig(base).edgeEnrollCode).toBeNull();
    expect(readConfig({ ...base, PM_CONSOLE_ENROLL_CODE: "abcd-2345 " }).edgeEnrollCode).toBe("ABCD2345");
    expect(() => readConfig({ ...base, PM_CONSOLE_ENROLL_CODE: "not a code!" })).toThrow(/PM_CONSOLE_ENROLL_CODE/);
    expect(() =>
      readConfig({ HOME: "/h", PM_CONSOLE_OWNER_EMAILS: OWNER, PM_CONSOLE_ENROLL_CODE: "ABCD2345" }),
    ).toThrow(/PM_CONSOLE_EDGE_URL/);
  });
});
