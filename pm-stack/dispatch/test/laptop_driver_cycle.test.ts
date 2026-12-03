import { expect, test } from "bun:test";
import { runLaptopDriverProbe, type DoorFetch } from "../src/hosted_driver_cycle.ts";
process.env.DISPATCH_API_TOKEN ??= "dispatch-wake-test-token";
process.env.QUEUE_BROKER_TOKEN_FILE ??= "/nonexistent-dispatch-test/broker-token";
const { handler } = await import("../src/server.ts");

// These tests model the hosted door contract. Oracle: a laptop probe may
// write a cycle only after it wins the conditional lease, and it always
// releases that lease after the one-shot record attempt.
const BASE = "https://pm-dispatch-hosted.example";
const TOKEN = "laptop-driver-test-token";

function fakeDoor(
  routes: Record<string, (init?: RequestInit) => Response>,
  calls: Array<{ path: string; method: string; body: unknown }>,
): DoorFetch {
  return (async (input: string | URL | Request, init?: RequestInit) => {
    const url = new URL(String(input));
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : null;
    calls.push({ path: url.pathname, method, body });
    expect(url.origin).toBe(BASE);
    expect(new Headers(init?.headers).get("authorization")).toBe(`Bearer ${TOKEN}`);
    const route = routes[`${method} ${url.pathname}`];
    if (!route) throw new Error(`unexpected hosted door call: ${method} ${url.pathname}`);
    return route(init);
  }) as DoorFetch;
}

const opts = (fetcher: DoorFetch) => ({
  baseUrl: BASE,
  token: TOKEN,
  fetcher,
  now: () => new Date("2026-12-02T18:00:00.000Z"),
  cycleId: () => "laptop-probe-test-1",
});

test("pm-dispatch local route fails closed when the laptop driver token is absent", async () => {
  const previous = process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE;
  process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE = "/nonexistent-dispatch-test/laptop-driver-token";
  try {
    const response = await handler(
      new Request("http://127.0.0.1/v1/driver/cycle", {
        method: "POST",
        headers: { authorization: `Bearer ${TOKEN}`, "content-type": "application/json" },
        body: "{}",
      }),
    );
    expect(response.status).toBe(503);
    expect(await response.json()).toMatchObject({ error: "laptop driver token is not installed" });
  } finally {
    if (previous === undefined) delete process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE;
    else process.env.PM_DISPATCH_HOSTED_DRIVER_TOKEN_FILE = previous;
  }
});

test("stands down before claim when a live hosted lease exists", async () => {
  const calls: Array<{ path: string; method: string; body: unknown }> = [];
  const result = await runLaptopDriverProbe(
    opts(
      fakeDoor(
        {
          "GET /driver": () => Response.json({ holder: "hosted" }),
        },
        calls,
      ),
    ),
  );

  expect(result.status).toBe(409);
  expect(result.body).toMatchObject({ claimed: false, holder: "hosted" });
  expect(calls.map(({ method, path }) => `${method} ${path}`)).toEqual(["GET /driver"]);
});

test("records and releases a laptop cycle after it wins the shared lease", async () => {
  const calls: Array<{ path: string; method: string; body: unknown }> = [];
  const result = await runLaptopDriverProbe(
    opts(
      fakeDoor(
        {
          "GET /driver": () => Response.json({ holder: null }),
          "POST /driver/claim": () => Response.json({ claimed: true, holder: "laptop" }),
          "POST /cycles": () => Response.json({ recorded: true, cycle_id: "laptop-probe-test-1" }, { status: 201 }),
          "POST /driver/release": () => Response.json({ released: true }),
        },
        calls,
      ),
    ),
  );

  expect(result.status).toBe(201);
  expect(result.body).toMatchObject({
    driver: "laptop",
    cycle_id: "laptop-probe-test-1",
    recorded: true,
    released: true,
  });
  expect(calls.map(({ method, path }) => `${method} ${path}`)).toEqual([
    "GET /driver",
    "POST /driver/claim",
    "POST /cycles",
    "POST /driver/release",
  ]);
  expect(calls[1]?.body).toEqual({ driver: "laptop", cadence_minutes: 15 });
  expect(calls[2]?.body).toMatchObject({
    cycle_id: "laptop-probe-test-1",
    driver: "laptop",
    evaluated: null,
    dispatch_due: null,
    stale: null,
    decisions: [],
  });
});

test("releases the laptop lease when the cycle record fails", async () => {
  const calls: Array<{ path: string; method: string; body: unknown }> = [];
  const result = await runLaptopDriverProbe(
    opts(
      fakeDoor(
        {
          "GET /driver": () => Response.json({ holder: null }),
          "POST /driver/claim": () => Response.json({ claimed: true, holder: "laptop" }),
          "POST /cycles": () => Response.json({ recorded: false, error: "write failed" }, { status: 409 }),
          "POST /driver/release": () => Response.json({ released: true }),
        },
        calls,
      ),
    ),
  );

  expect(result.status).toBe(502);
  expect(result.body).toMatchObject({ recorded: false, released: true });
  expect(calls.map(({ method, path }) => `${method} ${path}`)).toEqual([
    "GET /driver",
    "POST /driver/claim",
    "POST /cycles",
    "POST /driver/release",
  ]);
});

test("reports an unconfirmed non-conflict claim as an upstream failure", async () => {
  const calls: Array<{ path: string; method: string; body: unknown }> = [];
  const result = await runLaptopDriverProbe(
    opts(
      fakeDoor(
        {
          "GET /driver": () => Response.json({ holder: null }),
          "POST /driver/claim": () => Response.json({ error: "temporary failure" }, { status: 500 }),
        },
        calls,
      ),
    ),
  );

  expect(result.status).toBe(502);
  expect(calls.map(({ method, path }) => `${method} ${path}`)).toEqual([
    "GET /driver",
    "POST /driver/claim",
  ]);
});
