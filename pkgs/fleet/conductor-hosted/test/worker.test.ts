// Worker surface tests for fleet-conductor-hosted (#16851).
// Oracle: the control plane's contract — /health reports store
// reachability, the authenticated doors fail closed until callers
// are provisioned, the lease moves only under the handover rule
// (no pre-emption, holder-only release, cycles recorded only for
// the lease holder), and the cron is the hosted control-plane tick: it
// claims, records one cycle, releases after persistence so an agent can
// claim between ticks, and stands down when another driver holds a live
// lease.
import { describe, expect, test } from "bun:test";
import { handleFetch, handleScheduled, type Env } from "../src/index.ts";
import { sha256Hex } from "../src/auth.ts";
import { FakeD1 } from "./fake-d1.ts";

const FUTURE = "2999-01-01T00:00:00.000Z";
const PAST = "2000-01-01T00:00:00.000Z";

async function envWithCaller(db: FakeD1 | undefined, token: string): Promise<Env> {
  const sha = await sha256Hex(token);
  return {
    DB: db,
    VERSION: "test-version",
    CALLER_TOKEN_SHA256: { [sha]: { label: "test", routes: ["driver:read"], active: true } },
  };
}

describe("health and version", () => {
  test("health is ok when the store answers", async () => {
    const res = await handleFetch(new Request("https://x/health"), { DB: new FakeD1(null) });
    expect(res.status).toBe(200);
    const body = (await res.json()) as { ok: boolean; service: string; store: { reachable: boolean } };
    expect(body.ok).toBe(true);
    expect(body.service).toBe("fleet-conductor-hosted");
    expect(body.store.reachable).toBe(true);
  });

  test("health is 503 when the store binding is absent", async () => {
    const res = await handleFetch(new Request("https://x/health"), {});
    expect(res.status).toBe(503);
  });

  test("version reports the stamped VERSION var", async () => {
    const res = await handleFetch(new Request("https://x/version"), { VERSION: "abc123" });
    const body = (await res.json()) as { version: string };
    expect(body.version).toBe("abc123");
  });
});

describe("driver door", () => {
  test("fails closed with 503 when no caller table is provisioned", async () => {
    const res = await handleFetch(new Request("https://x/driver"), { DB: new FakeD1(null) });
    expect(res.status).toBe(503);
  });

  test("rejects an unknown token with 401", async () => {
    const env = await envWithCaller(new FakeD1(null), "right-token");
    const res = await handleFetch(
      new Request("https://x/driver", { headers: { Authorization: "Bearer wrong-token" } }),
      env,
    );
    expect(res.status).toBe(401);
  });

  test("returns the lease row and the current holder for a valid caller", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: FUTURE });
    const env = await envWithCaller(db, "right-token");
    const res = await handleFetch(
      new Request("https://x/driver", { headers: { Authorization: "Bearer right-token" } }),
      env,
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { holder: string | null; driver: { driver: string } };
    expect(body.driver.driver).toBe("laptop");
    expect(body.holder).toBe("laptop");
  });

  test("a lapsed lease names nobody as holder", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: PAST });
    const env = await envWithCaller(db, "right-token");
    const res = await handleFetch(
      new Request("https://x/driver", { headers: { Authorization: "Bearer right-token" } }),
      env,
    );
    const body = (await res.json()) as { holder: string | null };
    expect(body.holder).toBeNull();
  });
});

describe("cron hosted driver cycle", () => {
  test("a held tick claims the lease, records one cycle, and heartbeats", async () => {
    const db = new FakeD1({ id: 1, driver: "hosted", lease_until: FUTURE });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });
    expect(db.cycles.length).toBe(1);
    expect(db.cycles[0].driver).toBe("hosted");
    expect(db.cursors.get("last_hosted_cycle")).toBe(db.cycles[0].cycle_id);
    expect(db.meta.size).toBe(1);
    const hb = db.meta.get("last_cron");
    expect(hb).toBeDefined();
    const value = JSON.parse(hb!.value) as { cron: string; driver: string | null };
    expect(value.cron).toBe("*/15 * * * *");
    expect(value.driver).toBe("hosted");
  });

  test("an unclaimed store is claimed for the hosted tick and released after completion", async () => {
    const db = new FakeD1({ id: 1, driver: null, lease_until: null });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });
    expect(db.cycles.length).toBe(1);
    expect(db.driverRow?.driver).toBeNull();
    expect(db.driverRow?.lease_until).toBeNull();
  });

  test("a completed control-plane tick releases the lease for an agent driver", async () => {
    const db = new FakeD1({ id: 1, driver: null, lease_until: null });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });

    expect(db.cycles).toHaveLength(1);
    expect(db.cursors.get("last_hosted_cycle")).toBe(db.cycles[0].cycle_id);
    expect(db.driverRow?.driver).toBeNull();

    const env = await envWithAllRoutes(db, "tok");
    const claim = await handleFetch(postJson("https://x/driver/claim", "tok", { driver: "laptop" }), env);
    expect(claim.status).toBe(200);
    expect(db.driverRow?.driver).toBe("laptop");
  });

  test("a tick under another driver's live lease stands down: no claim, no cycle", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: FUTURE });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });
    expect(db.driverRow?.driver).toBe("laptop");
    expect(db.cycles.length).toBe(0);
    const hb = db.meta.get("last_cron");
    const value = JSON.parse(hb!.value) as { driver: string | null };
    expect(value.driver).toBe("laptop");
  });

  test("a lapsed lease is taken over for one hosted tick then released", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: PAST });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });
    expect(db.cycles.length).toBe(1);
    expect(db.cycles[0].driver).toBe("hosted");
    expect(db.driverRow?.driver).toBeNull();
  });
});

async function envWithAllRoutes(db: FakeD1 | undefined, token: string): Promise<Env> {
  const sha = await sha256Hex(token);
  return {
    DB: db,
    VERSION: "test-version",
    CALLER_TOKEN_SHA256: {
      [sha]: { label: "test", routes: ["driver:read", "driver:write", "cycles:read", "cycles:write"], active: true },
    },
  };
}

function authed(url: string, token: string, init: RequestInit = {}): Request {
  return new Request(url, { ...init, headers: { Authorization: `Bearer ${token}`, ...(init.headers ?? {}) } });
}

function postJson(url: string, token: string, body: unknown): Request {
  return authed(url, token, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

describe("driver claim and release door", () => {
  test("claim takes an unclaimed lease and names the claimant holder", async () => {
    const db = new FakeD1({ id: 1, driver: null, lease_until: null });
    const env = await envWithAllRoutes(db, "tok");
    const res = await handleFetch(postJson("https://x/driver/claim", "tok", { driver: "laptop" }), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { claimed: boolean; holder: string | null };
    expect(body.claimed).toBe(true);
    expect(body.holder).toBe("laptop");
  });

  test("claim never pre-empts another driver's live lease", async () => {
    const db = new FakeD1({ id: 1, driver: "hosted", lease_until: FUTURE });
    const env = await envWithAllRoutes(db, "tok");
    const res = await handleFetch(postJson("https://x/driver/claim", "tok", { driver: "laptop" }), env);
    expect(res.status).toBe(409);
    const body = (await res.json()) as { claimed: boolean; holder: string | null };
    expect(body.claimed).toBe(false);
    expect(body.holder).toBe("hosted");
    expect(db.driverRow?.driver).toBe("hosted");
  });

  test("claim succeeds on a lapsed lease (takeover only on expiry)", async () => {
    const db = new FakeD1({ id: 1, driver: "hosted", lease_until: PAST });
    const env = await envWithAllRoutes(db, "tok");
    const res = await handleFetch(postJson("https://x/driver/claim", "tok", { driver: "laptop" }), env);
    expect(res.status).toBe(200);
    expect(db.driverRow?.driver).toBe("laptop");
  });

  test("release works only for the holder", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: FUTURE });
    const env = await envWithAllRoutes(db, "tok");
    const wrong = await handleFetch(postJson("https://x/driver/release", "tok", { driver: "hosted" }), env);
    expect(wrong.status).toBe(409);
    expect(db.driverRow?.driver).toBe("laptop");
    const right = await handleFetch(postJson("https://x/driver/release", "tok", { driver: "laptop" }), env);
    expect(right.status).toBe(200);
    expect(db.driverRow?.driver).toBeNull();
    expect(db.driverRow?.lease_until).toBeNull();
  });

  test("a read-scoped token cannot claim (route scope is enforced)", async () => {
    const db = new FakeD1({ id: 1, driver: null, lease_until: null });
    const env = await envWithCaller(db, "tok");
    const res = await handleFetch(postJson("https://x/driver/claim", "tok", { driver: "laptop" }), env);
    expect(res.status).toBe(401);
    expect(db.driverRow?.driver).toBeNull();
  });
});

describe("cycle record door", () => {
  test("the lease holder records a cycle and reads it back", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: FUTURE });
    const env = await envWithAllRoutes(db, "tok");
    const rec = await handleFetch(
      postJson("https://x/cycles", "tok", {
        cycle_id: "laptop-1",
        driver: "laptop",
        started_at: "2026-12-01T10:00:00.000Z",
        finished_at: "2026-12-01T10:01:00.000Z",
        swept: 12,
        dispatched: 2,
        nudged: 1,
        notes: "drill",
      }),
      env,
    );
    expect(rec.status).toBe(201);
    const list = await handleFetch(authed("https://x/cycles", "tok"), env);
    expect(list.status).toBe(200);
    const body = (await list.json()) as { cycles: { cycle_id: string; swept: number }[] };
    expect(body.cycles.length).toBe(1);
    expect(body.cycles[0].cycle_id).toBe("laptop-1");
    expect(body.cycles[0].swept).toBe(12);
  });

  test("a non-holder cannot record a cycle under its name", async () => {
    const db = new FakeD1({ id: 1, driver: "hosted", lease_until: FUTURE });
    const env = await envWithAllRoutes(db, "tok");
    const rec = await handleFetch(
      postJson("https://x/cycles", "tok", {
        cycle_id: "laptop-1",
        driver: "laptop",
        started_at: "2026-12-01T10:00:00.000Z",
      }),
      env,
    );
    expect(rec.status).toBe(409);
    expect(db.cycles.length).toBe(0);
  });

  test("a duplicate cycle_id is refused, never overwritten", async () => {
    const db = new FakeD1({ id: 1, driver: "laptop", lease_until: FUTURE });
    const env = await envWithAllRoutes(db, "tok");
    const payload = { cycle_id: "laptop-1", driver: "laptop", started_at: "2026-12-01T10:00:00.000Z" };
    expect((await handleFetch(postJson("https://x/cycles", "tok", payload), env)).status).toBe(201);
    expect((await handleFetch(postJson("https://x/cycles", "tok", payload), env)).status).toBe(409);
    expect(db.cycles.length).toBe(1);
  });

  test("the cycles door fails closed when unprovisioned", async () => {
    const res = await handleFetch(new Request("https://x/cycles"), { DB: new FakeD1(null) });
    expect(res.status).toBe(503);
  });
});
