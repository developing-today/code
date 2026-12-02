import { afterEach, beforeEach, describe, expect, test } from "bun:test";

// Oracle: a live hosted lease is never pre-empted by the laptop driver.
// The local pm-dispatch process must read the hosted holder and stand down
// before any claim, cycle write, or release call.
process.env.DISPATCH_API_TOKEN ??= "dispatch-wake-test-token";
process.env.QUEUE_BROKER_TOKEN_FILE ??= "/nonexistent-dispatch-test/broker-token";
const { handler } = await import("../src/server.ts");

const DOOR = "https://pm-dispatch-hosted.developing-today.workers.dev";
const realFetch = globalThis.fetch;
let doorCalls: Array<{ path: string; method: string }> = [];

beforeEach(() => {
  doorCalls = [];
  globalThis.fetch = (async (input: unknown, init?: RequestInit) => {
    const url = new URL(String(input));
    if (url.origin !== DOOR) throw new Error(`unexpected network request in test: ${url.origin}`);
    doorCalls.push({ path: url.pathname, method: init?.method ?? "GET" });
    if (url.pathname === "/driver" && !init?.method) {
      return Response.json({ holder: "hosted", driver: { driver: "hosted" } });
    }
    throw new Error(`hosted lease probe should stand down before ${init?.method ?? "GET"} ${url.pathname}`);
  }) as typeof fetch;
});

afterEach(() => {
  globalThis.fetch = realFetch;
});

describe("POST /v1/driver/cycle (#16850 laptop handover)", () => {
  test("stands down under a live hosted lease before claim or cycle writes", async () => {
    const response = await handler(
      new Request("http://127.0.0.1/v1/driver/cycle", {
        method: "POST",
        headers: { authorization: "Bearer dispatch-wake-test-token" },
      }),
    );

    expect(response.status).toBe(409);
    expect(await response.json()).toMatchObject({ claimed: false, holder: "hosted" });
    expect(doorCalls).toEqual([{ path: "/driver", method: "GET" }]);
  });
});
