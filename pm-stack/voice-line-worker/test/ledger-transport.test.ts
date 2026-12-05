import { afterEach, expect, mock, test } from "bun:test";
import { createLedger } from "../src/ledger";

// Oracle: the existing HTTP pipeline's execute/close body is the reference
// for RPC encoding; the backend-selection model never falls back from D1.
const originalFetch = globalThis.fetch;
afterEach(() => { globalThis.fetch = originalFetch; });

function answer(rows: unknown[][] = []) {
  return { results: [
    { type: "ok", response: { type: "execute", result: { cols: [], rows } } },
    { type: "ok", response: { type: "close" } },
  ] };
}

function fixture() {
  const http = mock(async () => Response.json(answer()));
  globalThis.fetch = http as unknown as typeof fetch;
  const pipeline = mock(async (_db: string, _body: unknown) => answer());
  return {
    http, pipeline,
    env: { TURSO_URL: "https://ledger.invalid/", TURSO_TOKEN: "test-token", D1GW: { pipeline } },
  };
}

test("oracle: absent/explicit Turso backend keeps HTTP URL, auth and body, ignoring RPC", async () => {
  for (const backend of [undefined, "turso"]) {
    const { env, http, pipeline } = fixture();
    await createLedger({ ...env, LEDGER_BACKEND: backend }).putSnapshot("queue_state", { queued: 2 }, "now");
    expect(http).toHaveBeenCalledTimes(1);
    expect(pipeline).not.toHaveBeenCalled();
    const [url, init] = http.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe("https://ledger.invalid/v2/pipeline");
    expect(init.headers).toEqual({ Authorization: "Bearer test-token", "Content-Type": "application/json" });
    expect(JSON.parse(init.body as string)).toEqual({ requests: [
      { type: "execute", stmt: { sql: "INSERT INTO status_snapshots (kind, payload, at) VALUES (?, ?, ?)", args: [
        { type: "text", value: "queue_state" }, { type: "text", value: '{"queued":2}' }, { type: "text", value: "now" },
      ] } }, { type: "close" },
    ] });
  }
});

test("oracle: RPC snapshot encoding equals HTTP for generated payloads, with a fixed database", async () => {
  for (let n = 0; n < 32; n++) {
    const { env, http, pipeline } = fixture();
    const payload = { queued: n, label: `quote\" unicode λ ${n}\n` };
    await createLedger(env).putSnapshot("queue_state", payload, `${n}`);
    const init = (http.mock.calls[0] as unknown as [string, RequestInit])[1];
    await createLedger({ ...env, LEDGER_BACKEND: "d1-gateway" }).putSnapshot("queue_state", payload, `${n}`);
    expect(pipeline).toHaveBeenCalledWith("voice-line-ledger", JSON.parse(init.body as string));
    expect(http).toHaveBeenCalledTimes(1);
  }
});

test("oracle: RPC decodes the existing bare-array snapshot row shape", async () => {
  const { env, pipeline, http } = fixture();
  pipeline.mockImplementation(async () => answer([[
    { type: "text", value: '{"queued":7,"claimed":2,"parked":0,"blocked":1}' },
    { type: "text", value: "2026-12-05T00:00:00Z" },
  ]]));
  expect(await createLedger({ ...env, LEDGER_BACKEND: "d1-gateway" }).latestQueueSnapshot()).toEqual({
    queued: 7, claimed: 2, parked: 0, blocked: 1, at: "2026-12-05T00:00:00Z",
  });
  expect(http).not.toHaveBeenCalled();
});

test("oracle: selected gateway requires a callable binding; unknown backends never silently use Turso", () => {
  const { env, http } = fixture();
  for (const D1GW of [undefined, {}, { pipeline: "not callable" }]) {
    expect(() => createLedger({ ...env, LEDGER_BACKEND: "d1-gateway", D1GW } as never)).toThrow("D1GW");
  }
  for (const backend of ["", "D1", "unknown"]) {
    expect(() => createLedger({ ...env, LEDGER_BACKEND: backend })).toThrow("LEDGER_BACKEND");
  }
  expect(http).not.toHaveBeenCalled();
});

test("oracle: RPC rejection propagates without HTTP fallback", async () => {
  const { env, pipeline, http } = fixture();
  pipeline.mockImplementation(async () => { throw new Error("RPC unavailable"); });
  await expect(createLedger({ ...env, LEDGER_BACKEND: "d1-gateway" }).execute("SELECT 1")).rejects.toThrow("RPC unavailable");
  expect(http).not.toHaveBeenCalled();
});

test("oracle: gateway SQL errors and partial result lists cannot report a successful write", async () => {
  const { env, pipeline, http } = fixture();
  const responses = [
    { results: [{ type: "error", error: { message: "SQL failed" } }] },
    { results: [] },
    { results: [{ type: "ok", response: { type: "close" } }] },
  ];
  for (const response of responses) {
    pipeline.mockImplementation(async () => response as never);
    await expect(createLedger({ ...env, LEDGER_BACKEND: "d1-gateway" }).execute("INSERT INTO sessions VALUES (?)")).rejects.toThrow();
  }
  expect(http).not.toHaveBeenCalled();
});
