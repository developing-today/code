// A phone linked to read the summary its home-screen widget shows.
//
// Oracles: the challenge is computed here with node's own SHA-256, not by
// the code under test; the store is a real file read back by the test, so
// "never keeps a token" is checked against the bytes on disk; and the
// HTTP checks run through the same `handle` the service uses, with a
// sign-in that always refuses, so anything answered was answered without
// it.
import { describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { actions, perform } from "../src/actions.ts";
import { AuthError } from "../src/auth.ts";
import { readConfig } from "../src/config.ts";
import { challengeOf, Devices, KeyedLimiter, Limiter, summary } from "../src/devices.ts";
import { Docs } from "../src/docs.ts";
import { fileStore } from "../src/file-store.ts";
import { OpError, Ops } from "../src/ops.ts";
import { type Deps, handle } from "../src/server.ts";
import { Work } from "../src/work.ts";

const CFG = readConfig({ HOME: "/h" });
const VERIFIER = "v".repeat(43);
const OTHER = "w".repeat(43);
const hashOf = (text: string) => createHash("sha256").update(text).digest("base64url");

function store(now = { t: 1_800_000_000_000 }) {
  const dir = mkdtempSync(join(tmpdir(), "pm-devices-"));
  const file = join(dir, "devices.json");
  return {
    now,
    file,
    devices: new Devices(fileStore(file), () => now.t),
    again: () => new Devices(fileStore(file), () => now.t),
    bytes: () => readFileSync(file, "utf8"),
    done: () => rmSync(dir, { recursive: true, force: true }),
  };
}

function memoryDevices(now: () => number) {
  let contents: string | null = null;
  const kept = {
    read: async () => contents,
    write: async (value: string) => {
      contents = value;
    },
  };
  return new Devices(kept, now);
}

describe("linking a phone", () => {
  test("the challenge is the SHA-256 of the verifier", () => {
    expect(challengeOf(VERIFIER)).toBe(hashOf(VERIFIER));
    expect(challengeOf(VERIFIER)).toHaveLength(43);
  });

  test("an approved phone gets a token once, and only for its own verifier", async () => {
    const s = store();
    try {
      // Nothing approved: no verifier is worth anything.
      expect(await s.devices.link(VERIFIER)).toBeNull();
      const { expires } = await s.devices.approve({ challenge: hashOf(VERIFIER), name: "  Pocket  " });
      expect(Date.parse(expires) - s.now.t).toBe(10 * 60_000);
      // Another phone's verifier does not match the approved challenge.
      expect(await s.devices.link(OTHER)).toBeNull();
      const linked = await s.devices.link(VERIFIER);
      expect(linked?.token).toMatch(/^[A-Za-z0-9_-]{43}$/);
      // The approval is spent.
      expect(await s.devices.link(VERIFIER)).toBeNull();
      expect(await s.devices.list()).toEqual([
        { id: linked?.id as string, name: "Pocket", createdAt: new Date(s.now.t).toISOString(), seenAt: null },
      ]);
      // The token is the phone's alone: the file holds neither it nor the verifier.
      const onDisk = s.bytes();
      expect(onDisk).not.toContain(linked?.token as string);
      expect(onDisk).not.toContain(VERIFIER);
      expect(onDisk).toContain(
        createHash("sha256")
          .update(linked?.token as string)
          .digest("hex"),
      );
      // A restart reads the same store: the token still works.
      expect((await s.again().check(linked?.token))?.id).toBe(linked?.id as string);
    } finally {
      s.done();
    }
  });

  test("an approval runs out, and malformed requests are refused", async () => {
    const s = store();
    try {
      await s.devices.approve({ challenge: hashOf(VERIFIER) });
      s.now.t += 10 * 60_000 + 1;
      expect(await s.devices.link(VERIFIER)).toBeNull();
      for (const challenge of ["", "short", `${hashOf(VERIFIER)}x`, "!".repeat(43), 42, null]) {
        await expect(s.devices.approve({ challenge })).rejects.toBeInstanceOf(OpError);
      }
      for (const verifier of ["", "x".repeat(42), "x".repeat(129), "é".repeat(43), 7, null, {}]) {
        expect(await s.devices.link(verifier)).toBeNull();
      }
    } finally {
      s.done();
    }
  });

  test("a token is checked by its hash, seen times are kept, and removing a phone ends it", async () => {
    const s = store();
    try {
      await s.devices.approve({ challenge: hashOf(VERIFIER) });
      const linked = await s.devices.link(VERIFIER);
      const token = linked?.token as string;
      for (const wrong of ["", "x".repeat(43), `${token}x`, token.slice(1), 5, null]) {
        expect(await s.devices.check(wrong)).toBeNull();
      }
      expect((await s.devices.check(token))?.seenAt).toBe(new Date(s.now.t).toISOString());
      // Seen again soon after: the time is not rewritten.
      const first = s.now.t;
      s.now.t += 60_000;
      expect((await s.devices.check(token))?.seenAt).toBe(new Date(first).toISOString());
      s.now.t += 10 * 60_000;
      expect((await s.devices.check(token))?.seenAt).toBe(new Date(s.now.t).toISOString());
      await expect(s.devices.remove({ id: "nope" })).rejects.toThrow(/not linked/);
      expect(await s.devices.remove({ id: linked?.id })).toEqual({ removed: "Android phone" });
      expect(await s.devices.check(token)).toBeNull();
      expect(await s.again().check(token)).toBeNull();
    } finally {
      s.done();
    }
  });

  test("phone-link sync merges hashes and propagates owner removals without transmitting tokens", async () => {
    const owner = store();
    const other = store();
    try {
      await owner.devices.approve({ challenge: hashOf(VERIFIER), name: "Pocket" });
      const linked = await owner.devices.link(VERIFIER);
      const token = linked!.token;
      const snapshot = await owner.devices.links();
      expect(JSON.stringify(snapshot)).not.toContain(token);
      expect(snapshot.devices).toEqual([
        expect.objectContaining({ id: linked!.id, name: "Pocket", hash: expect.any(String) }),
      ]);
      await other.devices.mergeLinks(snapshot);
      expect((await other.devices.check(token))?.name).toBe("Pocket");

      await owner.devices.remove({ id: linked!.id });
      await other.devices.mergeLinks(await owner.devices.links());
      expect(await other.devices.check(token)).toBeNull();
      // A stale pre-removal report cannot resurrect an owner-removed phone.
      await other.devices.mergeLinks(snapshot);
      expect(await other.devices.check(token)).toBeNull();
    } finally {
      owner.done();
      other.done();
    }
  });

  test("property: generated link/remove histories never resurrect a removed token", async () => {
    // Deterministic LCG: generated independent endpoint clocks and delivery
    // orders make this reproducible while exploring many replication histories.
    let seed = 0x12528;
    const next = () => {
      seed = (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
      return seed;
    };

    for (let history = 0; history < 250; history++) {
      const base = 1_800_000_000_000 + history * 10_000;
      const skew = next() % (2 * 60_000 + 1);
      const hostNow = { t: base + skew };
      const edgeNow = { t: base - (120_000 - skew) };
      const host = memoryDevices(() => hostNow.t);
      const edge = memoryDevices(() => edgeNow.t);
      const verifier = String(history).padStart(3, "0").repeat(15).slice(0, 43);

      await host.approve({ challenge: hashOf(verifier), name: "Generated phone" });
      const linked = await host.link(verifier);
      expect(linked).not.toBeNull();
      const staleLink = await host.links();
      await edge.mergeLinks(staleLink);

      // The edge's removal timestamp can be earlier than the host-created
      // link timestamp by almost the full supported two-minute sync skew.
      await edge.remove({ id: (await edge.list())[0].id });
      const removal = await edge.links();
      if (next() & 1) await host.mergeLinks(staleLink);
      await host.mergeLinks(removal);
      expect((await host.links()).devices.some((device) => device.hash === staleLink.devices[0].hash)).toBe(false);

      // Replaying any previously captured link snapshot cannot restore it.
      await host.mergeLinks(staleLink);
      expect((await host.links()).devices.some((device) => device.hash === staleLink.devices[0].hash)).toBe(false);
      expect(await host.check(linked!.token)).toBeNull();
    }
  });

  test("malformed link snapshots are ignored", async () => {
    const s = store();
    try {
      await s.devices.mergeLinks({
        devices: [{ id: "bad", hash: "raw-token", name: "x", createdAt: "y", seenAt: null }],
        removed: "bad",
      });
      expect(await s.devices.links()).toEqual({ devices: [], removed: [] });
    } finally {
      s.done();
    }
  });

  test("no more than eight phones, and no more than four requests waiting", async () => {
    const s = store();
    try {
      for (let n = 0; n < 8; n++) {
        const verifier = String(n).repeat(43);
        await s.devices.approve({ challenge: hashOf(verifier) });
        expect(await s.devices.link(verifier)).not.toBeNull();
      }
      await expect(s.devices.approve({ challenge: hashOf(VERIFIER) })).rejects.toThrow(/8 phones/);
      const fresh = store();
      try {
        // Five requests approved: the oldest falls off, the newest four stand.
        const verifiers = ["a", "b", "c", "d", "e"].map((c) => c.repeat(43));
        for (const verifier of verifiers) await fresh.devices.approve({ challenge: hashOf(verifier) });
        expect(await fresh.devices.link(verifiers[0])).toBeNull();
        expect(await fresh.devices.link(verifiers[4])).not.toBeNull();
      } finally {
        fresh.done();
      }
    } finally {
      s.done();
    }
  });
});

describe("the limiter", () => {
  test("so many in a window, then none until the window turns", () => {
    const now = { t: 0 };
    const limit = new Limiter(3, 1000, () => now.t);
    expect([limit.allow(), limit.allow(), limit.allow(), limit.allow()]).toEqual([true, true, true, false]);
    now.t = 999;
    expect(limit.allow()).toBe(false);
    now.t = 1000;
    expect(limit.allow()).toBe(true);
  });
});

describe("the summary", () => {
  const sections = {
    board: {
      counts: { claimed: 4, queued: 2, blocked: 400 },
      now: [
        { title: "Fix the  broker\nreconnect", step: "Run the soak test" },
        { title: "Two", goal: "It passes" },
        { title: "Three" },
        { title: "Four" },
      ],
      next: [{ title: "N1" }, { title: "N2" }],
    },
    sessions: { moving: [{}, {}], waiting: [{}, {}] },
    census: { hands: [{}, {}, {}], reviews: [{}], other: [{}, {}, {}, {}, {}] },
    asks: [{ status: "answered" }, { status: "working" }, { status: "done" }, { status: "queued" }],
    questionCount: { total: 7, sets: 2 },
    pipeline: { unreadInstructions: 3 },
  };

  test("counts and the top lines, with the same needs sum as the app's badge", () => {
    expect(summary(sections, 1_800_000_000_000)).toEqual({
      v: 1,
      at: "2027-01-15T08:00:00.000Z",
      now: {
        count: 4,
        top: [
          { title: "Fix the broker reconnect", step: "Run the soak test" },
          { title: "Two", step: "It passes" },
          { title: "Three", step: "" },
        ],
      },
      next: { count: 2, top: ["N1", "N2"] },
      // 7 questions + (3 hands + 2 sessions waiting) + 1 review; "other" is the fleet's to decide.
      needs: { total: 13, questions: 7, hands: 5, reviews: 1 },
      // The pipeline section's count, carried through whole (#14377).
      messages: { unreadInstructions: 3 },
      asks: { answered: 1, waiting: 2 },
    });
  });

  test("sections that have never been read count as nothing, and long lines are cut", () => {
    expect(summary({}, 0)).toEqual({
      v: 1,
      at: null,
      now: { count: 0, top: [] },
      next: { count: 0, top: [] },
      needs: { total: 0, questions: 0, hands: 0, reviews: 0 },
      messages: { unreadInstructions: 0 },
      asks: { answered: 0, waiting: 0 },
    });
    const long = summary({ board: { counts: {}, now: [{ title: "x".repeat(300), step: "y".repeat(300) }] } }, 1) as {
      now: { top: { title: string; step: string }[] };
    };
    expect(long.now.top[0].title).toHaveLength(90);
    expect(long.now.top[0].title.endsWith("…")).toBe(true);
    expect(long.now.top[0].step).toHaveLength(120);
  });
});

describe("over HTTP, without the sign-in", () => {
  function setup(failing: string[] = []) {
    const s = store();
    const reads: string[] = [];
    const docs = new Docs(
      Object.fromEntries(
        [
          "board",
          "sessions",
          "census",
          "asks",
          "questionCount",
          "questions",
          "questionSets",
          "prs",
          "priorities",
          "done",
          "agents",
          "pipeline",
          "services",
          "more",
        ].map((name) => [
          name,
          {
            ttlMs: 10_000,
            load: async () => {
              reads.push(name);
              if (failing.includes(name)) throw new Error(`${name} is down`);
              return name === "board"
                ? { counts: { claimed: 2, queued: 1 }, now: [{ title: "T" }], next: [] }
                : name === "questionCount"
                  ? { total: 3 }
                  : name === "pipeline"
                    ? { unreadInstructions: 2 }
                    : [];
            },
          },
        ]),
      ),
      () => s.now.t,
    );
    const audited: Record<string, unknown>[] = [];
    const ops = new Ops(CFG, async () => ({ code: 0, stdout: "", stderr: "" }));
    const deps: Deps = {
      cfg: CFG,
      ops,
      docs,
      phones: {
        devices: s.devices,
        link: new Limiter(3, 60_000, () => s.now.t),
        refused: new Limiter(2, 60_000, () => s.now.t),
      },
      actions: actions(ops, new Work(ops), undefined, s.devices),
      // Sign-in always refuses: whatever answers below answered without it.
      identify: async () => {
        throw new AuthError(401, "sign-in required");
      },
      audit: async (e) => {
        audited.push(e);
      },
    };
    const link = (verifier: unknown, method = "POST") =>
      handle(
        new Request("https://pm.security.cab/console/device/link", {
          method,
          body: method === "POST" ? JSON.stringify({ verifier }) : undefined,
          headers: { host: "pm.security.cab", "content-type": "application/json" },
        }),
        deps,
      );
    const read = (token?: string, path = "/console/device/summary") =>
      handle(
        new Request(`https://pm.security.cab${path}`, {
          headers: { host: "pm.security.cab", ...(token === undefined ? {} : { authorization: `Bearer ${token}` }) },
        }),
        deps,
      );
    return { ...s, deps, docs, reads, audited, link, read };
  }

  test("a phone links with its verifier and then reads the summary with its token", async () => {
    const w = setup();
    try {
      expect((await w.link(VERIFIER)).status).toBe(404);
      await perform(w.deps.actions as NonNullable<Deps["actions"]>, w.docs, "device.approve", {
        challenge: hashOf(VERIFIER),
        name: "Pocket",
      });
      const res = await w.link(VERIFIER);
      expect(res.status).toBe(200);
      expect(res.headers.get("cache-control")).toBe("no-store");
      const { token, id } = (await res.json()) as { token: string; id: string };
      // The record of the link names the device and carries no token.
      expect(w.audited).toEqual([expect.objectContaining({ action: "device.link", who: `device:${id}`, ok: true })]);
      expect(JSON.stringify(w.audited)).not.toContain(token);

      const got = await w.read(token);
      expect(got.status).toBe(200);
      expect(await got.json()).toEqual({
        v: 1,
        deviceId: id,
        at: new Date(w.now.t).toISOString(),
        now: { count: 2, top: [{ title: "T", step: "" }] },
        next: { count: 1, top: [] },
        needs: { total: 3, questions: 3, hands: 0, reviews: 0 },
        messages: { unreadInstructions: 2 },
        asks: { answered: 0, waiting: 0 },
      });
      // Only the sections the summary is built from were read.
      expect([...w.reads].sort()).toEqual(["asks", "board", "census", "pipeline", "questionCount", "sessions"]);
      // Read again at once: served from memory.
      await w.read(token);
      expect(w.reads).toHaveLength(6);
      // A widget's read does not count as someone looking: the loop stays idle.
      w.now.t += 60_000;
      w.docs.tick();
      expect(w.reads).toHaveLength(6);
      // The next read, after the sections have aged, reads them again and waits for them.
      expect(((await (await w.read(token)).json()) as { at: string }).at).toBe(new Date(w.now.t).toISOString());
      expect(w.reads).toHaveLength(12);
    } finally {
      w.done();
    }
  });

  test("without a linked token nothing is said, and only these two paths skip the sign-in", async () => {
    const w = setup();
    try {
      expect((await w.read()).status).toBe(401);
      expect(await (await w.read("x".repeat(43))).json()).toEqual({
        error: "this phone is not linked",
        unlinked: true,
      });
      expect(w.reads).toEqual([]);
      // Everything beside them is behind the sign-in, which refuses here.
      for (const path of [
        "/console/device",
        "/console/device/",
        "/console/device/summary/",
        "/console/device/other",
        "/console/devices",
        "/console/api/devices",
      ]) {
        expect(await (await w.read(undefined, path)).json()).toEqual({ error: "sign-in required" });
      }
      expect(await (await w.link(VERIFIER, "GET")).json()).toEqual({ error: "sign-in required" });
      const post = await handle(
        new Request("https://pm.security.cab/console/device/summary", {
          method: "POST",
          body: "{}",
          headers: { host: "pm.security.cab" },
        }),
        w.deps,
      );
      expect(await post.json()).toEqual({ error: "sign-in required" });
    } finally {
      w.done();
    }
  });

  test("tries are limited, and wrong tokens never slow a linked phone", async () => {
    const w = setup();
    try {
      await perform(w.deps.actions as NonNullable<Deps["actions"]>, w.docs, "device.approve", {
        challenge: hashOf(VERIFIER),
      });
      const { token } = (await (await w.link(VERIFIER)).json()) as { token: string };
      // Two wrong tokens are answered; the third is turned away unread.
      expect([
        (await w.read("a".repeat(43))).status,
        (await w.read("b".repeat(43))).status,
        (await w.read("c".repeat(43))).status,
      ]).toEqual([401, 401, 429]);
      expect((await w.read(token)).status).toBe(200);
      // The link path took one try above; two more are answered, then none.
      expect([(await w.link(OTHER)).status, (await w.link(OTHER)).status, (await w.link(OTHER)).status]).toEqual([
        404, 404, 429,
      ]);
      w.now.t += 60_000;
      expect((await w.link(OTHER)).status).toBe(404);
      // A body that is too large or not JSON is refused before anything is hashed.
      const big = await handle(
        new Request("https://pm.security.cab/console/device/link", {
          method: "POST",
          body: JSON.stringify({ verifier: "x".repeat(2000) }),
          headers: { host: "pm.security.cab" },
        }),
        w.deps,
      );
      expect(big.status).toBe(413);
      const junk = await handle(
        new Request("https://pm.security.cab/console/device/link", {
          method: "POST",
          body: "not json",
          headers: { host: "pm.security.cab" },
        }),
        w.deps,
      );
      expect(junk.status).toBe(400);
    } finally {
      w.done();
    }
  });

  test("device link streams at most 1024 UTF-8 bytes and keeps its boundary behavior", async () => {
    const w = setup();
    try {
      await perform(w.deps.actions as NonNullable<Deps["actions"]>, w.docs, "device.approve", {
        challenge: hashOf(VERIFIER),
      });
      const prefix = `{"verifier":"${VERIFIER}","padding":"`;
      const suffix = `"}`;
      const exact = `${prefix}${"x".repeat(1024 - new TextEncoder().encode(prefix + suffix).byteLength)}${suffix}`;
      expect(new TextEncoder().encode(exact).byteLength).toBe(1024);
      const req = (body: ReadableStream<Uint8Array>, headers?: HeadersInit) =>
        new Request("https://pm.security.cab/console/device/link", {
          method: "POST",
          body,
          headers: { host: "pm.security.cab", ...Object.fromEntries(new Headers(headers)) },
          duplex: "half",
        } as RequestInit);
      const stream = (text: string) =>
        new ReadableStream<Uint8Array>({
          start(c) {
            c.enqueue(new TextEncoder().encode(text));
            c.close();
          },
        });

      // Exactly at the cap remains a valid link request.
      expect((await handle(req(stream(exact), { "content-length": "1024" }), w.deps)).status).toBe(200);

      let pulls = 0;
      const announced = new ReadableStream<Uint8Array>({
        pull(c) {
          pulls++;
          c.enqueue(new Uint8Array(1025));
          c.close();
        },
      });
      expect((await handle(req(announced, { "content-length": "1025" }), w.deps)).status).toBe(413);
      expect(pulls).toBe(0);

      // No content-length: multibyte text crosses the byte cap while
      // remaining below it in UTF-16 code units.
      const multibyte = `{"verifier":"${OTHER}","padding":"${"é".repeat(490)}"}`;
      expect(multibyte.length).toBeLessThan(1024);
      expect(new TextEncoder().encode(multibyte).byteLength).toBeGreaterThan(1024);
      const oversized = await handle(req(stream(multibyte)), w.deps);
      expect(oversized.status).toBe(413);
      expect(await oversized.json()).toEqual({ error: "too large" });
      w.now.t += 60_000;
      for (const body of [
        stream("not json"),
        new ReadableStream<Uint8Array>({
          start(c) {
            c.error(new Error("read failed"));
          },
        }),
      ]) {
        const malformed = await handle(req(body), w.deps);
        expect(malformed.status).toBe(400);
        expect(await malformed.json()).toEqual({ error: "body: expected a JSON object" });
      }
    } finally {
      w.done();
    }
  });

  test("before the queue has been read there is nothing to show; a missing side list does not stop the rest", async () => {
    const down = setup(["board"]);
    try {
      await perform(down.deps.actions as NonNullable<Deps["actions"]>, down.docs, "device.approve", {
        challenge: hashOf(VERIFIER),
      });
      const { token } = (await (await down.link(VERIFIER)).json()) as { token: string };
      const res = await down.read(token);
      expect(res.status).toBe(503);
      expect(await res.json()).toEqual({ error: "not ready yet" });
    } finally {
      down.done();
    }
    const partial = setup(["census", "asks"]);
    try {
      await perform(partial.deps.actions as NonNullable<Deps["actions"]>, partial.docs, "device.approve", {
        challenge: hashOf(VERIFIER),
      });
      const { token } = (await (await partial.link(VERIFIER)).json()) as { token: string };
      const res = await partial.read(token);
      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({
        at: new Date(partial.now.t).toISOString(),
        now: { count: 2 },
        needs: { total: 3, questions: 3, hands: 0 },
      });
      expect(await partial.docs.current(["board", "census", "asks", "nope"], 10)).toMatchObject({
        at: partial.now.t,
        missing: ["census", "asks", "nope"],
      });
    } finally {
      partial.done();
    }
  });

  test("with no limits set there are no open paths at all", async () => {
    const w = setup();
    try {
      const bare = { ...w.deps, phones: undefined };
      const link = await handle(
        new Request("https://pm.security.cab/console/device/link", {
          method: "POST",
          body: JSON.stringify({ verifier: VERIFIER }),
          headers: { host: "pm.security.cab" },
        }),
        bare,
      );
      expect(await link.json()).toEqual({ error: "sign-in required" });
      const read = await handle(
        new Request("https://pm.security.cab/console/device/summary", {
          headers: { host: "pm.security.cab", authorization: `Bearer ${"x".repeat(43)}` },
        }),
        bare,
      );
      expect(await read.json()).toEqual({ error: "sign-in required" });
    } finally {
      w.done();
    }
  });

  test("the owner sees linked phones by name and can remove one; removing is recorded by id", async () => {
    const w = setup();
    try {
      const table = w.deps.actions as NonNullable<Deps["actions"]>;
      await perform(table, w.docs, "device.approve", { challenge: hashOf(VERIFIER), name: "Pocket" });
      const { token, id } = (await (await w.link(VERIFIER)).json()) as { token: string; id: string };
      const asOwner = {
        ...w.deps,
        identify: async () => ({ via: "cloudflare-access", email: "owner@example.com" }),
      };
      const listed = await handle(
        new Request("https://pm.security.cab/console/api/devices", { headers: { host: "pm.security.cab" } }),
        asOwner,
      );
      const body = await listed.text();
      expect(JSON.parse(body)).toEqual([
        { id, name: "Pocket", createdAt: new Date(w.now.t).toISOString(), seenAt: null },
      ]);
      expect(body).not.toContain(token);
      expect(table["device.remove"].audit({ id, extra: "x" })).toEqual({ id });
      expect(table["device.approve"].audit({ challenge: hashOf(VERIFIER), name: "Pocket" })).toEqual({
        name: "Pocket",
      });
      await perform(table, w.docs, "device.remove", { id });
      expect((await w.read(token)).status).toBe(401);
    } finally {
      w.done();
    }
  });
});

test("a limit kept apart for each sender forgets old senders and never grows past its table", () => {
  const now = { t: 1_000_000 };
  const limit = new KeyedLimiter(3, 60_000, () => now.t, 4);
  // Under the allowance: not blocked. At it: blocked, for that key only.
  limit.count("a");
  limit.count("a");
  expect(limit.blocked("a")).toBe(false);
  limit.count("a");
  expect(limit.blocked("a")).toBe(true);
  expect(limit.blocked("b")).toBe(false);
  // The window is the key's own, from its first count.
  now.t += 59_999;
  expect(limit.blocked("a")).toBe(true);
  now.t += 1;
  expect(limit.blocked("a")).toBe(false);
  limit.count("a");
  expect(limit.blocked("a")).toBe(false);
  // A full table makes room: what has run out goes first, then the oldest.
  for (const key of ["b", "c", "d"]) {
    limit.count(key);
    limit.count(key);
    limit.count(key);
  }
  expect(["a", "b", "c", "d"].map((key) => limit.blocked(key))).toEqual([false, true, true, true]);
  limit.count("e");
  limit.count("f");
  // "a" and "b" were the oldest: forgotten, so no longer blocked; the newest are counted.
  expect(limit.blocked("b")).toBe(false);
  expect(limit.blocked("d")).toBe(true);
  limit.count("f");
  limit.count("f");
  expect(limit.blocked("f")).toBe(true);
});
