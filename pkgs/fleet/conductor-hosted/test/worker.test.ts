// Worker surface tests for fleet-conductor-hosted (#16851 scaffold).
// Oracle: the scaffold's contract — /health reports store
// reachability, /driver fails closed until callers are provisioned
// and then returns the lease row with the handover rule's holder,
// and the cron handler writes a heartbeat and nothing else.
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

describe("cron heartbeat", () => {
  test("writes one heartbeat naming the observed holder, and no other meta", async () => {
    const db = new FakeD1({ id: 1, driver: "hosted", lease_until: FUTURE });
    await handleScheduled({ cron: "*/15 * * * *" }, { DB: db });
    expect(db.meta.size).toBe(1);
    const hb = db.meta.get("last_cron");
    expect(hb).toBeDefined();
    const value = JSON.parse(hb!.value) as { cron: string; driver: string | null };
    expect(value.cron).toBe("*/15 * * * *");
    expect(value.driver).toBe("hosted");
  });
});
