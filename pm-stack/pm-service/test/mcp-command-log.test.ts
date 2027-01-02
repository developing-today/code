/**
 * Live MCP command log (#36123). Oracle: commands recorded through
 * the log read back newest-first with who/what/outcome intact;
 * malformed entries are dropped or capped, never stored raw; rows
 * past the seven-day window are pruned on write; the console read
 * answers JSON and refuses other methods. Params and response are
 * re-trimmed and re-redacted server-side with the cuts recorded in
 * meta, client claims are sanitized and capped, the list stays
 * lean, and rows recorded before meta was kept still read back.
 */
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import {
  cleanCommandEntry,
  cleanParams,
  cleanResponse,
  handleMcpCommandsRead,
  MAX_COMMANDS_PER_REQUEST,
  McpCommandLog,
} from "../src/mcp-command-log.ts";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";
// The console's detail sections, checked here because this slice
// owns both sides of the detail contract.
// @ts-ignore -- plain JS module, no type declarations
import { commandDetailSections } from "../../console/public/app.js";

function setup() {
  const db = new Database(":memory:");
  const adapter = {
    prepare(sql: string) {
      const run = (values: (string | number | null)[]) => {
        db.query(sql).run(...values);
        return { success: true };
      };
      return {
        bind(...values: (string | number | null)[]) {
          return {
            async all<T>() {
              return { success: true, results: db.query(sql).all(...values) as T[] };
            },
            async run() {
              return run(values);
            },
          };
        },
        async all<T>() {
          return { success: true, results: db.query(sql).all() as T[] };
        },
        async run() {
          return run([]);
        },
      };
    },
  } as unknown as BrowserOAuthD1Database;
  return { db, adapter, log: new McpCommandLog(adapter) };
}

const NOW = 1_800_000_000_000;

test("recorded commands read back newest first", async () => {
  const { log } = setup();
  const recorded = await log.record(
    [
      { at: NOW - 2_000, who: "seat-a", method: "initialize", tool: null, status: 200, outcome: "done", latencyMs: 12 },
      {
        at: NOW - 1_000,
        who: "seat-a",
        method: "tools/call",
        tool: "fleet.status",
        status: 200,
        outcome: "done",
        latencyMs: 40,
      },
      {
        at: NOW,
        who: "Not signed in",
        method: "tools/call",
        tool: "fleet.status",
        status: 401,
        outcome: "refused",
        latencyMs: 3,
      },
    ],
    NOW,
  );
  expect(recorded).toBe(3);
  const rows = await log.list(100);
  expect(rows.map((row) => row.tool ?? row.method)).toEqual(["fleet.status", "fleet.status", "initialize"]);
  expect(rows[0]).toMatchObject({ who: "Not signed in", outcome: "refused", status: 401 });
  expect(rows[1]).toMatchObject({ who: "seat-a", outcome: "done", latencyMs: 40 });
  const older = await log.list(100, rows[0].seq);
  expect(older).toHaveLength(2);
});

test("malformed entries are dropped and fields are capped", async () => {
  const { log } = setup();
  const recorded = await log.record(
    [
      null,
      "tools/call",
      { method: "" },
      {
        at: NOW,
        who: "x".repeat(500),
        method: "tools/call",
        tool: "t".repeat(500),
        status: 9999,
        outcome: "bogus",
        latencyMs: -5,
      },
      ...Array.from({ length: 30 }, () => ({ at: NOW, who: "seat", method: "ping", status: 200 })),
    ],
    NOW,
  );
  // The cap is on entries taken from one request, malformed or not:
  // 20 taken, 3 dropped, 17 kept.
  expect(recorded).toBe(MAX_COMMANDS_PER_REQUEST - 3);
  const rows = await log.list(200);
  const capped = rows.find((row) => row.method === "tools/call");
  expect(capped?.who).toHaveLength(120);
  expect(capped?.tool).toHaveLength(160);
  expect(capped?.status).toBe(599);
  expect(capped?.outcome).toBe("failed");
  expect(capped?.latencyMs).toBe(0);
});

test("rows past seven days are pruned on write", async () => {
  const { log } = setup();
  await log.record(
    [{ at: NOW - 8 * 24 * 60 * 60 * 1000, who: "old", method: "ping", status: 200 }],
    NOW - 8 * 24 * 60 * 60 * 1000,
  );
  await log.record([{ at: NOW, who: "new", method: "ping", status: 200 }], NOW);
  const rows = await log.list(100);
  expect(rows.map((row) => row.who)).toEqual(["new"]);
});

test("cleanCommandEntry derives outcome from status when absent", () => {
  expect(cleanCommandEntry({ method: "ping", status: 200 }, NOW)?.outcome).toBe("done");
  expect(cleanCommandEntry({ method: "ping", status: 403 }, NOW)?.outcome).toBe("refused");
  expect(cleanCommandEntry({ method: "ping", status: 502 }, NOW)?.outcome).toBe("failed");
  expect(cleanCommandEntry({ status: 200 }, NOW)).toBeNull();
});

test("the console read answers newest first and refuses writes", async () => {
  const { adapter, log } = setup();
  await log.record([{ at: NOW, who: "seat-a", method: "tools/list", status: 200 }], NOW);
  const res = await handleMcpCommandsRead(new Request("https://pm.security.cab/api/mcp/commands"), adapter);
  expect(res.status).toBe(200);
  const body = (await res.json()) as { commands: { method: string }[] };
  expect(body.commands[0].method).toBe("tools/list");
  const write = await handleMcpCommandsRead(
    new Request("https://pm.security.cab/api/mcp/commands", { method: "POST" }),
    adapter,
  );
  expect(write.status).toBe(405);
  const unbound = await handleMcpCommandsRead(new Request("https://pm.security.cab/api/mcp/commands"), undefined);
  expect(unbound.status).toBe(503);
});

test("params are stored redacted and read back by detail, not list (#37134)", async () => {
  const { adapter, log } = setup();
  await log.record(
    [
      {
        at: NOW,
        who: "seat-a",
        method: "tools/call",
        tool: "fleet.status",
        status: 200,
        outcome: "done",
        latencyMs: 5,
        params: { name: "fleet.status", arguments: { api_key: "sk-live", verbose: true } },
      },
    ],
    NOW,
  );
  const rows = await log.list(10);
  // The list is lean: no params, response, or meta payloads.
  expect(rows[0]).not.toHaveProperty("params");
  expect(rows[0]).not.toHaveProperty("response");
  expect(rows[0]).not.toHaveProperty("meta");
  expect(rows[0].paramsBytes).toBeGreaterThan(0);
  const res = await handleMcpCommandsRead(
    new Request(`https://pm.security.cab/api/mcp/commands/${rows[0].seq}`),
    adapter,
  );
  expect(res.status).toBe(200);
  const body = (await res.json()) as { command: { params: unknown } };
  expect(body.command.params).toMatchObject({ arguments: { api_key: "[redacted]", verbose: true } });
  expect(JSON.stringify(body)).not.toContain("sk-live");
  const missing = await handleMcpCommandsRead(new Request("https://pm.security.cab/api/mcp/commands/999999"), adapter);
  expect(missing.status).toBe(404);
});

test("detail carries request id, response, and sanitized client claims", async () => {
  const { log } = setup();
  await log.record(
    [
      {
        at: NOW,
        who: "seat-a",
        method: "tools/call",
        tool: "fleet.status",
        status: 200,
        outcome: "done",
        latencyMs: 5,
        requestId: "req-123",
        params: { name: "fleet.status", arguments: { verbose: true } },
        response: { content: [{ type: "text", text: "ok" }], access_token: "tok-live" },
        meta: {
          requestId: "req-ignored-in-favour-of-top-level",
          client: {
            authMethod: "oauth",
            clientId: "mcpx_" + "a".repeat(500),
            seat: "seat-a",
            agentId: "agent-1",
            scopes: ["fleet:read", "fleet:read", 42, "", ...Array.from({ length: 80 }, (_, i) => `scope:${i}`)],
            resource: "https://mcpx.security.cab/mcp?token=tok-live#frag",
          },
        },
      },
    ],
    NOW,
  );
  const rows = await log.list(10);
  expect(rows[0].responseBytes).toBeGreaterThan(0);
  const detail = await log.detail(rows[0].seq);
  expect(detail?.requestId).toBe("req-123");
  expect(detail?.response).toMatchObject({ access_token: "[redacted]" });
  expect(JSON.stringify(detail)).not.toContain("tok-live");
  expect(detail?.meta?.requestId).toBe("req-123");
  expect(detail?.meta?.client.authMethod).toBe("oauth");
  expect(detail?.meta?.client.clientId).toHaveLength(160);
  expect(detail?.meta?.client.seat).toBe("seat-a");
  expect(detail?.meta?.client.agentId).toBe("agent-1");
  expect(detail?.meta?.client.scopes).toHaveLength(64);
  expect(detail?.meta?.client.scopes[0]).toBe("fleet:read");
  expect(detail?.meta?.client.resource).toBe("https://mcpx.security.cab/mcp");
  expect(detail?.meta?.redaction.response.access_token).toEqual({ secret: true });
  expect(detail?.meta?.paramsBytes).toBe(detail?.paramsBytes);
  expect(detail?.meta?.responseBytes).toBe(detail?.responseBytes);
  expect(detail?.meta?.responseRecorded).toBe(true);
});

test("params and response are re-trimmed here, with every cut recorded", () => {
  const deep = { a: { b: { c: { d: { e: { f: { g: "too deep" } } } } } } };
  const entry = cleanCommandEntry(
    {
      method: "tools/call",
      status: 200,
      params: {
        note: "x".repeat(600),
        items: Array.from({ length: 60 }, (_, i) => i),
        wide: Object.fromEntries(Array.from({ length: 101 }, (_, i) => [`k${i}`, i])),
        nested: { password: "hunter2" },
        deep,
      },
      response: { text: "y".repeat(900) },
    },
    NOW,
  );
  const params = entry?.params as Record<string, unknown>;
  expect(params.note).toHaveLength(512);
  expect(params.items).toHaveLength(50);
  expect(Object.keys(params.wide as object)).toHaveLength(100);
  expect(params.nested).toEqual({ password: "[redacted]" });
  expect(JSON.stringify(params)).not.toContain("hunter2");
  expect(JSON.stringify(params)).toContain('"[deep]"');
  const notes = entry?.meta.redaction.params ?? {};
  expect(notes.note).toEqual({ trimmed: [[512, 600]], originalLength: 600 });
  expect(notes.items).toEqual({ trimmed: [[50, 60]], originalLength: 60 });
  expect(notes.wide).toEqual({ trimmed: [[100, 101]], originalLength: 101 });
  expect(notes.nested.password).toEqual({ secret: true });
  expect(JSON.stringify(notes)).toContain('"depth":true');
  expect((entry?.response as { text: string }).text).toHaveLength(512);
  expect(entry?.meta.redaction.response.text).toEqual({
    trimmed: [[512, 900]],
    originalLength: 900,
  });
});

test("the 8192 cap cuts the whole payload and records the range at $", () => {
  const big = { items: Array.from({ length: 50 }, () => "x".repeat(512)) };
  const cleaned = cleanParams(big);
  expect(cleaned.paramsBytes).toBeGreaterThan(8192);
  const params = cleaned.params as { truncated: boolean; preview: string };
  expect(params.truncated).toBe(true);
  expect(params.preview).toHaveLength(8192);
  expect(cleaned.redaction.$).toEqual({
    trimmed: [[8192, cleaned.paramsBytes]],
    originalLength: cleaned.paramsBytes,
  });
  const response = cleanResponse(big);
  expect(response.responseRecorded).toBe(true);
  expect(response.redaction.$?.originalLength).toBe(response.responseBytes);
});

test("caller redaction for already-trimmed values survives, sanitized", () => {
  const entry = cleanCommandEntry(
    {
      method: "tools/call",
      status: 200,
      // Already cut to 512 by the caller; only its note knows the
      // original length. Junk notes and claims are dropped/capped.
      params: { note: "x".repeat(512), api_key: "sk-live" },
      meta: {
        client: { authMethod: "m".repeat(500), scopes: "not-a-list" },
        redaction: {
          params: {
            "$.note": { trimmed: [[512, 900]], originalLength: 900, extra: "dropped" },
            "not-a-path": { secret: true },
            "$.huge": { trimmed: [[0, 10 ** 15]], originalLength: 10 ** 15 },
            "$.junk": { trimmed: "nope", secret: "yes" },
          },
        },
      },
    },
    NOW,
  );
  const notes = entry?.meta.redaction.params ?? {};
  expect(notes.note).toEqual({ trimmed: [[512, 900]], originalLength: 900 });
  expect(notes["not-a-path"]?.trimmed).toBeUndefined();
  expect(notes.junk).toBeUndefined();
  expect(notes.huge.originalLength).toBe(1_000_000_000);
  // This pass still redacts what the caller left in, note or not.
  expect(notes.api_key).toEqual({ secret: true });
  expect(JSON.stringify(entry)).not.toContain("sk-live");
  expect(entry?.meta.client.authMethod).toHaveLength(64);
  expect(entry?.meta.client.scopes).toEqual([]);
});

test("a caller-capped preview is kept, scrubbed, and sized from its note", () => {
  const preview = JSON.stringify({ access_token: "tok-live", pad: "x".repeat(9000) }).slice(0, 8192);
  const cleaned = cleanResponse(
    { truncated: true, preview },
    { $: { trimmed: [[8192, 20000]], originalLength: 20000 } },
    20000,
  );
  const response = cleaned.response as { truncated: boolean; preview: string };
  expect(response.truncated).toBe(true);
  expect(response.preview.length).toBeLessThanOrEqual(8192);
  expect(response.preview).not.toContain("tok-live");
  expect(response.preview).toContain("[redacted]");
  expect(cleaned.responseBytes).toBe(20000);
  expect(cleaned.redaction.$).toEqual({ trimmed: [[8192, 20000]], originalLength: 20000 });
});

test("an absent response is not recorded; a JSON null response is", async () => {
  const { log } = setup();
  await log.record(
    [
      { at: NOW, who: "seat-a", method: "notifications/initialized", status: 200 },
      { at: NOW, who: "seat-a", method: "ping", status: 200, response: null },
    ],
    NOW,
  );
  const rows = await log.list(10);
  const absent = await log.detail(rows[1].seq);
  expect(absent?.response).toBeNull();
  expect(absent?.responseBytes).toBe(0);
  expect(absent?.meta?.responseRecorded).toBe(false);
  const recordedNull = await log.detail(rows[0].seq);
  expect(recordedNull?.response).toBeNull();
  expect(recordedNull?.responseBytes).toBe(4);
  expect(recordedNull?.meta?.responseRecorded).toBe(true);
});

test("rows recorded before meta was kept migrate and read back without it", async () => {
  const { db, log } = setup();
  // The table as it shipped before response/meta columns existed.
  db.query(
    `CREATE TABLE pm_mcp_command_log (
       seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, who TEXT NOT NULL,
       method TEXT NOT NULL, tool TEXT, status INTEGER NOT NULL, outcome TEXT NOT NULL,
       latency_ms INTEGER NOT NULL, params_json TEXT, params_bytes INTEGER NOT NULL DEFAULT 0)`,
  ).run();
  db.query(
    "INSERT INTO pm_mcp_command_log (at, who, method, tool, status, outcome, latency_ms, params_json, params_bytes) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
  ).run(NOW, "seat-old", "tools/call", "fleet.status", 200, "done", 7, JSON.stringify({ name: "fleet.status" }), 24);
  const rows = await log.list(10);
  expect(rows).toHaveLength(1);
  expect(rows[0].responseBytes).toBe(0);
  const detail = await log.detail(rows[0].seq);
  expect(detail?.params).toEqual({ name: "fleet.status" });
  expect(detail?.response).toBeNull();
  expect(detail?.requestId).toBeNull();
  expect(detail?.meta).toBeNull();
  // And new rows land in the migrated table beside the old one.
  await log.record([{ at: NOW, who: "seat-new", method: "ping", status: 200, response: {} }], NOW);
  const after = await log.list(10);
  expect(after.map((row) => row.who)).toEqual(["seat-new", "seat-old"]);
  expect((await log.detail(after[0].seq))?.meta?.responseRecorded).toBe(true);
});

test("the console detail sections name all four parts, old events included", async () => {
  const { log } = setup();
  await log.record(
    [
      {
        at: NOW,
        who: "seat-a",
        method: "tools/call",
        tool: "fleet.status",
        status: 200,
        requestId: "req-9",
        params: { verbose: true },
        response: { ok: true },
        meta: { client: { authMethod: "oauth", clientId: "mcpx_abc", scopes: ["fleet:read"] } },
      },
    ],
    NOW,
  );
  const rows = await log.list(10);
  const sections = commandDetailSections(await log.detail(rows[0].seq));
  expect(sections.map((section: { title: string }) => section.title)).toEqual([
    "Client claims",
    "Parameters",
    "Response",
    "Redaction & trim meta",
  ]);
  expect(sections[0].body).toContain('"clientId": "mcpx_abc"');
  expect(sections[1].body).toContain('"verbose": true');
  expect(sections[2].body).toContain('"ok": true');
  expect(sections[3].body).toContain('"responseRecorded": true');
  const old = commandDetailSections({ params: { name: "fleet.status" }, response: null, meta: null });
  expect(old[0].body).toContain("before client details were kept");
  expect(old[1].body).toContain('"name": "fleet.status"');
  expect(old[2].body).toContain("before responses were kept");
  expect(old[3].body).toContain("before redaction and trim details were kept");
});
