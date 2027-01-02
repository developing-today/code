/**
 * Live MCP command log (#36123). Oracle: commands recorded through
 * the log read back newest-first with who/what/outcome intact;
 * malformed entries are dropped or capped, never stored raw; rows
 * past the seven-day window are pruned on write; the console read
 * answers JSON and refuses other methods.
 */
import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import {
  cleanCommandEntry,
  handleMcpCommandsRead,
  MAX_COMMANDS_PER_REQUEST,
  McpCommandLog,
} from "../src/mcp-command-log.ts";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";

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
    [{ at: NOW, who: "seat-a", method: "tools/call", tool: "fleet.status", status: 200, outcome: "done", latencyMs: 5,
       params: { name: "fleet.status", arguments: { api_key: "sk-live", verbose: true } } }],
    NOW,
  );
  const rows = await log.list(10);
  expect(rows[0].params).toBeNull();
  expect(rows[0].paramsBytes).toBeGreaterThan(0);
  const res = await handleMcpCommandsRead(
    new Request(`https://pm.security.cab/api/mcp/commands/${rows[0].seq}`), adapter);
  expect(res.status).toBe(200);
  const body = (await res.json()) as { command: { params: unknown } };
  expect(body.command.params).toMatchObject({ arguments: { api_key: "[redacted]", verbose: true } });
  expect(JSON.stringify(body)).not.toContain("sk-live");
  const missing = await handleMcpCommandsRead(
    new Request("https://pm.security.cab/api/mcp/commands/999999"), adapter);
  expect(missing.status).toBe(404);
});
