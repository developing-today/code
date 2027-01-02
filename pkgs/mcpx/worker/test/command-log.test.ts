/**
 * Live command log (#36123) + standard meta capture. Oracle: the
 * commands in a request body are named by method/tool, batches are
 * capped, outcomes follow the HTTP status and any JSON-RPC error
 * inside it, and recording hands entries to the pm-service binding
 * without ever throwing at the caller. Each entry carries its
 * JSON-RPC requestId, the redacted/capped params and response
 * result/error, and a meta block whose redaction tree names every
 * cut (nested by attribute/array index) and whose client block
 * carries the token claims — secret and bearer values never appear
 * anywhere in a recorded entry.
 */
import { describe, expect, test } from "vitest";
import {
  cappedParams,
  commandsInBody,
  MAX_COMMANDS_PER_REQUEST,
  outcomeFor,
  recordCommands,
  responsesInBody,
  rpcErrorsInBody,
  trimValue,
  type CommandLogEntry,
  type RedactionNode,
} from "../src/command-log";

const node = (value: unknown): RedactionNode => value as RedactionNode;

/** A recording env + sink; `extra` overrides env fields (KV, bearer). */
function recordingEnv(extra: Record<string, unknown> = {}) {
  const sent: CommandLogEntry[][] = [];
  const env = {
    OAUTH_KV: { get: async () => null },
    PM_MANAGED_AUTHORITY: {
      recordMcpCommands: async (entries: CommandLogEntry[]) => {
        sent.push(entries);
        return { ok: true };
      },
    },
    ...extra,
  } as never;
  return { sent, env };
}

async function record(
  rawBody: string,
  response: Response,
  extra: Record<string, unknown> = {},
  headers: Record<string, string> = {},
) {
  const { sent, env } = recordingEnv(extra);
  const request = new Request("https://mcpx.security.cab/mcp", {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: rawBody,
  });
  await recordCommands(request, rawBody, response, env, Date.now());
  expect(sent).toHaveLength(1);
  return sent[0];
}

const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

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

  test("oracle: requestId is the JSON-RPC id, null when absent", () => {
    const commands = commandsInBody(
      JSON.stringify([
        { jsonrpc: "2.0", id: "req-9", method: "ping" },
        { jsonrpc: "2.0", method: "notifications/initialized" },
      ]),
    );
    expect(commands.map((c) => c.requestId)).toEqual(["req-9", null]);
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

describe("trimValue redaction tree", () => {
  test("oracle: a string over 512 keeps 512 and the leaf names the dropped range", () => {
    const { value, redaction } = trimValue({ arguments: { longattr: "x".repeat(1234) } });
    expect(node(value).arguments).toMatchObject({ longattr: "x".repeat(512) });
    expect(redaction).toEqual({
      arguments: { longattr: { trimmed: [[512, 1234]], originalLength: 1234, kind: "string" } },
    });
  });

  test("oracle: a string of exactly 512 is kept whole with an empty tree", () => {
    const { value, redaction } = trimValue({ s: "x".repeat(512) });
    expect(value).toEqual({ s: "x".repeat(512) });
    expect(redaction).toEqual({});
  });

  test("oracle: an array over 50 keeps 50, leaf beside its index children", () => {
    const items = ["y".repeat(600), ...Array.from({ length: 59 }, (_, i) => i)];
    const { value, redaction } = trimValue({ items });
    expect(node(value).items).toHaveLength(50);
    expect(node(redaction.items)).toMatchObject({
      trimmed: [[50, 60]],
      originalLength: 60,
      kind: "array",
      "0": { trimmed: [[512, 600]], originalLength: 600, kind: "string" },
    });
  });

  test("oracle: an object over 100 keys keeps 100 and names the dropped keys range", () => {
    const wide = Object.fromEntries(Array.from({ length: 101 }, (_, i) => [`k${i}`, i]));
    const { value, redaction } = trimValue(wide);
    expect(Object.keys(value as object)).toHaveLength(100);
    expect(redaction).toMatchObject({ trimmed: [[100, 101]], originalLength: 101, kind: "object" });
  });

  test("oracle: a structure at depth >= 6 becomes [deep] with a depth leaf", () => {
    const deep = { a: { a: { a: { a: { a: { a: { a: "buried" } } } } } } };
    const { value, redaction } = trimValue(deep);
    expect(JSON.stringify(value)).toContain('"[deep]"');
    expect(JSON.stringify(value)).not.toContain("buried");
    let leaf = redaction;
    for (let i = 0; i < 6; i++) leaf = node(leaf.a);
    expect(leaf).toEqual({ trimmed: [[0, 1]], originalLength: 1, kind: "depth" });
  });

  test("oracle: a secret-named key is [redacted] with secret:true and no trim range or length", () => {
    const { value, redaction } = trimValue({
      arguments: { api_key: "never recorded", nested: [{ password: "also never" }], verbose: true },
    });
    expect(value).toEqual({
      arguments: { api_key: "[redacted]", nested: [{ password: "[redacted]" }], verbose: true },
    });
    expect(node(node(redaction.arguments).api_key)).toEqual({ kind: "secret", secret: true });
    expect(node(node(node(redaction.arguments).nested)["0"]).password).toEqual({ kind: "secret", secret: true });
    expect(JSON.stringify({ value, redaction })).not.toContain("never recorded");
    expect(JSON.stringify({ value, redaction })).not.toContain("also never");
  });

  test("oracle: the whole-value 8192 cap leaves a $ trimmed range over the preview", () => {
    const params = Object.fromEntries(Array.from({ length: 30 }, (_, i) => [`k${i}`, "z".repeat(512)]));
    const { params: stored, paramsBytes, redaction } = cappedParams(params);
    expect(paramsBytes).toBeGreaterThan(8192);
    expect(stored).toMatchObject({ truncated: true });
    expect((stored as { preview: string }).preview).toHaveLength(8192);
    expect(node(redaction["$"])).toEqual({
      trimmed: [[8192, paramsBytes]],
      originalLength: paramsBytes,
      kind: "whole",
    });
  });
});

describe("responsesInBody", () => {
  test("oracle: result and error are captured per id, redacted and trimmed like params", () => {
    const responses = responsesInBody(
      JSON.stringify([
        { jsonrpc: "2.0", id: "a", result: { token: "never recorded", blob: "q".repeat(700) } },
        { jsonrpc: "2.0", id: 2, error: { code: -32602, message: "bad" } },
        { jsonrpc: "2.0", id: 3 },
      ]),
    );
    const a = responses.get('"a"');
    expect(a?.response).toEqual({ result: { token: "[redacted]", blob: "q".repeat(512) } });
    expect(a?.redaction).toEqual({
      result: {
        token: { kind: "secret", secret: true },
        blob: { trimmed: [[512, 700]], originalLength: 700, kind: "string" },
      },
    });
    expect(a?.responseBytes).toBeGreaterThan(0);
    expect(JSON.stringify([...responses.values()])).not.toContain("never recorded");
    expect(responses.get("2")).toMatchObject({ response: { error: { code: -32602 } }, errorCode: -32602 });
    expect(responses.has("3")).toBe(false);
  });

  test("oracle: an over-cap response is preview-truncated with a $ leaf", () => {
    const result = Object.fromEntries(Array.from({ length: 30 }, (_, i) => [`k${i}`, "z".repeat(512)]));
    const captured = responsesInBody(JSON.stringify({ jsonrpc: "2.0", id: 1, result })).get("1");
    expect(captured?.responseBytes).toBeGreaterThan(8192);
    expect(node(captured?.redaction["$"])).toEqual({
      trimmed: [[8192, captured?.responseBytes]],
      originalLength: captured?.responseBytes,
      kind: "whole",
    });
  });
});

test("recordCommands hands redacted-params entries to the binding", async () => {
  const rawBody = JSON.stringify({
    jsonrpc: "2.0",
    id: 7,
    method: "tools/call",
    params: { name: "fleet.status", arguments: { secret: "never recorded", verbose: true } },
  });
  const entries = await record(
    rawBody,
    jsonResponse({ jsonrpc: "2.0", id: 7, error: { code: -32004, message: "no" } }),
  );
  expect(entries[0]).toMatchObject({
    who: "Not signed in",
    method: "tools/call",
    tool: "fleet.status",
    status: 200,
    outcome: "refused",
    requestId: 7,
    response: { error: { code: -32004, message: "no" } },
  });
  expect(JSON.stringify(entries)).not.toContain("never recorded");
  expect(entries[0].params).toMatchObject({ arguments: { secret: "[redacted]", verbose: true } });
  expect(entries[0].paramsBytes).toBeGreaterThan(0);
  expect(entries[0].meta).toMatchObject({
    requestId: 7,
    client: { authMethod: "none", clientId: null, seat: null, agentId: null, scopes: [], resource: null },
    redaction: { params: { arguments: { secret: { kind: "secret", secret: true } } }, response: {} },
    paramsBytes: entries[0].paramsBytes,
    responseRecorded: true,
  });
  expect(entries[0].meta.responseBytes).toBeGreaterThan(0);
});

test("oracle: a batch answer is matched to commands by id, not by position", async () => {
  const rawBody = JSON.stringify([
    { jsonrpc: "2.0", id: "a", method: "ping" },
    { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "fleet.status", arguments: {} } },
  ]);
  const entries = await record(
    rawBody,
    jsonResponse([
      { jsonrpc: "2.0", id: 2, result: { ok: true } },
      { jsonrpc: "2.0", id: "a", result: {} },
    ]),
  );
  expect(entries.map((e) => [e.requestId, e.response, e.meta.responseRecorded])).toEqual([
    ["a", { result: {} }, true],
    [2, { result: { ok: true } }, true],
  ]);
});

test("oracle: a streamed answer records responseRecorded false and no response", async () => {
  const rawBody = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "fleet.status" } });
  const stream = new Response('event: message\ndata: {"jsonrpc":"2.0","id":1,"result":{}}\n\n', {
    status: 200,
    headers: { "content-type": "text/event-stream" },
  });
  const entries = await record(rawBody, stream);
  expect(entries[0].response).toBeNull();
  expect(entries[0].meta).toMatchObject({ responseRecorded: false, responseBytes: 0, redaction: { response: {} } });
});

test("oracle: a JSON answer with no matching id records responseRecorded false", async () => {
  const rawBody = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "ping" });
  const entries = await record(rawBody, jsonResponse({ jsonrpc: "2.0", id: 99, result: {} }));
  expect(entries[0].response).toBeNull();
  expect(entries[0].meta.responseRecorded).toBe(false);
});

describe("client claims in meta", () => {
  const rawBody = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "ping" });
  const answer = () => jsonResponse({ jsonrpc: "2.0", id: 1, result: {} });

  test("oracle: oauth claims come from the token record, scope split, bearer never stored", async () => {
    const tokenRecord = {
      client_id: "client-123",
      seat: "drew-laptop",
      agent_id: "agt_abc123",
      scope: "mcpx fleet:read  fleet:write",
      resource: "https://mcpx.security.cab/mcp",
      family_id: "fam_1",
      expires_at: Math.floor(Date.now() / 1000) + 3600,
    };
    const entries = await record(
      rawBody,
      answer(),
      { OAUTH_KV: { get: async (key: string) => (key.startsWith("at:") ? tokenRecord : null) } },
      { authorization: "Bearer oauth-bearer-value" },
    );
    expect(entries[0].who).toBe("drew-laptop");
    expect(entries[0].meta.client).toEqual({
      authMethod: "oauth",
      clientId: "client-123",
      seat: "drew-laptop",
      agentId: "agt_abc123",
      scopes: ["mcpx", "fleet:read", "fleet:write"],
      resource: "https://mcpx.security.cab/mcp",
    });
    expect(JSON.stringify(entries)).not.toContain("oauth-bearer-value");
  });

  test("oracle: machine_bearer is named with its legacy claims, bearer never stored", async () => {
    const entries = await record(
      rawBody,
      answer(),
      { MACHINE_BEARER: "machine-bearer-value" },
      { authorization: "Bearer machine-bearer-value" },
    );
    expect(entries[0].who).toBe("Machine sign-in");
    expect(entries[0].meta.client).toEqual({
      authMethod: "machine_bearer",
      clientId: "machine-bearer",
      seat: "machine-legacy",
      agentId: "agt_machine_legacy",
      scopes: ["mcpx"],
      resource: "https://mcpx.security.cab/mcp",
    });
    expect(JSON.stringify(entries)).not.toContain("machine-bearer-value");
  });

  test("oracle: managed is named by authMethod alone, bearer never stored", async () => {
    const entries = await record(rawBody, answer(), {}, { authorization: "Bearer pmat_managedvalue" });
    expect(entries[0].who).toBe("Managed client");
    expect(entries[0].meta.client).toEqual({
      authMethod: "managed",
      clientId: null,
      seat: null,
      agentId: null,
      scopes: [],
      resource: null,
    });
    expect(JSON.stringify(entries)).not.toContain("pmat_managedvalue");
  });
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
