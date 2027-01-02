/**
 * Live command log (#36123). Oracle: the commands in a request body
 * are named by method/tool, batches are capped, outcomes follow the
 * HTTP status and any JSON-RPC error inside it, and recording hands
 * metadata-only entries to the pm-service binding without ever
 * throwing at the caller.
 */
import { describe, expect, test } from "vitest";
import {
  commandsInBody,
  MAX_COMMANDS_PER_REQUEST,
  outcomeFor,
  recordCommands,
  rpcErrorsInBody,
  type CommandLogEntry,
} from "../src/command-log";

describe("commandsInBody", () => {
  test("names a tool call by its tool", () => {
    expect(
      commandsInBody(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "fleet.status" } })),
    ).toMatchObject([{ id: 1, method: "tools/call", tool: "fleet.status", params: { name: "fleet.status" } }]);
  });

  test("reads a batch and caps it", () => {
    const batch = Array.from({ length: 30 }, (_, i) => ({ jsonrpc: "2.0", id: i, method: "ping" }));
    expect(commandsInBody(JSON.stringify(batch))).toHaveLength(MAX_COMMANDS_PER_REQUEST);
  });

  test("unparseable or method-less bodies hold no commands", () => {
    expect(commandsInBody("not json")).toEqual([]);
    expect(commandsInBody(JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} }))).toEqual([]);
  });
});

describe("outcomeFor", () => {
  test("follows the HTTP status", () => {
    expect(outcomeFor(200)).toBe("done");
    expect(outcomeFor(202)).toBe("done");
    expect(outcomeFor(401)).toBe("refused");
    expect(outcomeFor(403)).toBe("refused");
    expect(outcomeFor(502)).toBe("failed");
  });

  test("a JSON-RPC error inside a 200 still counts", () => {
    expect(outcomeFor(200, -32004)).toBe("refused");
    expect(outcomeFor(200, -32602)).toBe("failed");
  });
});

test("rpcErrorsInBody maps error codes by id", () => {
  const errors = rpcErrorsInBody(
    JSON.stringify([
      { jsonrpc: "2.0", id: 1, result: {} },
      { jsonrpc: "2.0", id: 2, error: { code: -32004, message: "no" } },
    ]),
  );
  expect(errors.get("2")).toBe(-32004);
  expect(errors.has("1")).toBe(false);
});

test("recordCommands hands redacted-params entries to the binding", async () => {
  const sent: CommandLogEntry[][] = [];
  const env = {
    OAUTH_KV: { get: async () => null },
    PM_MANAGED_AUTHORITY: {
      recordMcpCommands: async (entries: CommandLogEntry[]) => {
        sent.push(entries);
        return { ok: true };
      },
    },
  } as never;
  const rawBody = JSON.stringify({
    jsonrpc: "2.0",
    id: 7,
    method: "tools/call",
    params: { name: "fleet.status", arguments: { secret: "never recorded", verbose: true } },
  });
  const request = new Request("https://mcpx.security.cab/mcp", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: rawBody,
  });
  const response = new Response(JSON.stringify({ jsonrpc: "2.0", id: 7, error: { code: -32004, message: "no" } }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
  await recordCommands(request, rawBody, response, env, Date.now());
  expect(sent).toHaveLength(1);
  expect(sent[0][0]).toMatchObject({
    who: "Not signed in",
    method: "tools/call",
    tool: "fleet.status",
    status: 200,
    outcome: "refused",
  });
  expect(JSON.stringify(sent)).not.toContain("never recorded");
  expect(sent[0][0].params).toMatchObject({ arguments: { secret: "[redacted]", verbose: true } });
  expect(sent[0][0].paramsBytes).toBeGreaterThan(0);
});

test("recordCommands never throws when the binding fails", async () => {
  const env = {
    OAUTH_KV: { get: async () => null },
    PM_MANAGED_AUTHORITY: {
      recordMcpCommands: async () => {
        throw new Error("down");
      },
    },
  } as never;
  const rawBody = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "ping" });
  const request = new Request("https://mcpx.security.cab/mcp", {
    method: "POST",
    body: rawBody,
  });
  await expect(
    recordCommands(request, rawBody, new Response("{}", { status: 200 }), env, Date.now()),
  ).resolves.toBeUndefined();
});
