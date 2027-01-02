import { afterEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import {
  FLEET_ACTIONS_EXEC_ALLOWED_TOOLS,
  FLEET_EXEC_ALLOWED_TOOLS,
  authorizeFleetToolCall,
  fleetCapabilitiesFromToken,
  handleFleetToolCall,
  isFleetToolPermitted,
  isForbiddenFleetTool,
} from "../src/fleet-mcp";
import {
  ID_HOST_EXEC_TOOL,
  ID_NAV_SCOPE,
  ID_NAV_TOOL,
  ID_TOOL_DEFINITIONS,
  ID_TOOL_REQUIRED_SCOPES,
  callIdNav,
  handleIdToolCall,
  isIdNavConfigured,
  type IdAdapterEnv,
} from "../src/id-mcp";
import {
  blake3Hex,
  buildCanonicalLinkPack,
  computeDescriptorId,
  graphDigest,
  unpackGraphMetadata,
  type FileDescriptor,
} from "../src/id-graph-pack";
import { getOrCreateClientIdentity, verifyEd25519Signature } from "../src/id-key-vault";
import { handleManagedMcp, MANAGED_RESOURCE, type PmManagedAuthorityBinding } from "../src/managed-mcp";
import { sha256Hex, validateCapabilities, type TokenRecord } from "../src/oauth";
import { isValidCanonicalCapability } from "../src/upstream-registry";
import { MemoryKV } from "./memory-kv";
// Cross-package ground-truth oracles for BLAKE3 and id.graph-pack/v1|v2.
// @ts-expect-error ESM JS oracle in sibling package
import { blake3Hex as oracleBlake3Hex } from "../../../id-explorer/graph/blake3.mjs";
// @ts-expect-error ESM JS oracle in sibling package
import { unpack as oracleUnpack } from "../../../id-explorer/graph/pack.mjs";

const TEST_KEK_B64 = btoa(String.fromCharCode(...new Uint8Array(32).fill(9)));
const LAUNCHPAD_ORIGIN = "https://id-launchpad.developing-today.workers.dev";
const CLIENT_ID = "mcpx_11223344556677889900aabbccddeeff";
const MANAGED_TOKEN = `pmat_${"m".repeat(43)}`;

function makeToken(overrides: Partial<TokenRecord> = {}): TokenRecord {
  const now = Math.floor(Date.now() / 1000);
  return {
    client_id: CLIENT_ID,
    agent_id: "agt_test_m5b_01",
    seat: "m5b-seat",
    resource: MANAGED_RESOURCE,
    scope: "fleet:read",
    repos: ["developing-today/code"],
    installations: [],
    capabilities: [],
    family_id: "fam_m5b_01",
    issued_at: now,
    expires_at: now + 3600,
    ...overrides,
  };
}

function makeWorkerEnv(kv: MemoryKV, overrides: Partial<Env> = {}): Env {
  return {
    OAUTH_KV: kv as unknown as KVNamespace,
    ACCESS_AUD: "test-aud",
    ACCESS_TEAM_DOMAIN: "team.example.com",
    BRIDGE_BASE: "",
    ACCESS_CLIENT_ID: "",
    ACCESS_CLIENT_SECRET: "",
    MACHINE_BEARER: "machine-secret-01",
    ID_KEY_VAULT_KEK: TEST_KEK_B64,
    LAUNCHPAD_ORIGIN,
    ...overrides,
  };
}

async function seedOAuthToken(kv: MemoryKV, rawToken: string, overrides: Partial<TokenRecord>): Promise<void> {
  const hash = await sha256Hex(rawToken);
  await kv.put(`at:${hash}`, JSON.stringify(makeToken(overrides)));
}

function rpcReq(method: string, params: Record<string, unknown>, bearer: string): Request {
  return new Request(MANAGED_RESOURCE, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${bearer}`,
    },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
}

function makeFileDescriptor(label: string, text: string): { id: string; obj: FileDescriptor } {
  const bytes = new TextEncoder().encode(text);
  const hash = graphDigest(bytes);
  const obj: FileDescriptor = {
    format: "text",
    hash,
    kind: "file",
    label,
    size: bytes.byteLength,
    sources: [`id:test/${label}`],
  };
  return { id: computeDescriptorId(obj), obj };
}

/**
 * Helper mock fetch that handles Launchpad `/try/store/auth` Ed25519 challenge-response
 * with real signature verification and delegates all other requests to `onRequest`.
 */
function createLaunchpadAuthFetch(onRequest: (url: string, init: RequestInit, headers: Headers) => Promise<Response>) {
  let issuedChallenge = "";
  let issuedTicket = "";
  return vi.fn(async (url: string, init: RequestInit = {}) => {
    const headers = new Headers(init.headers);
    if (url === `${LAUNCHPAD_ORIGIN}/try/store/auth` && init.method === "POST") {
      const body = JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>;
      if (body["op"] === "key") {
        issuedTicket = "ticket-test-001";
        issuedChallenge = `ID Launchpad sign-in\n${LAUNCHPAD_ORIGIN}\nnonce-test-001`;
        return new Response(JSON.stringify({ ticket: issuedTicket, options: { challenge: issuedChallenge } }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (body["op"] === "finish") {
        const resp = body["response"] as { id: string; signature: string };
        const valid = await verifyEd25519Signature(resp.id, issuedChallenge, resp.signature);
        if (!valid || body["ticket"] !== issuedTicket) {
          return new Response(JSON.stringify({ error: "invalid signature" }), {
            status: 401,
            headers: { "content-type": "application/json" },
          });
        }
        return new Response(JSON.stringify({ ok: true, id: `u-${resp.id}` }), {
          status: 200,
          headers: {
            "content-type": "application/json",
            "set-cookie": "__Host-launchpad=session_secret_cookie_val; Path=/; HttpOnly; Secure; Max-Age=3600",
          },
        });
      }
    }
    return onRequest(url, init, headers);
  });
}

describe("H-1, H-2, H-3 hidden blockade fixes and key-vault sentinel rejection", () => {
  it("H-1: accepts host.*/pool.*/agent.* capabilities and rejects bare namespace names [oracle: upstream-registry.ts + oauth.ts]", () => {
    for (const valid of [
      "host.*",
      "host.list",
      "host.exec",
      "host.commander.call",
      "pool.*",
      "pool.list",
      "pool.member.add",
      "agent.*",
      "agent.run",
      "agent.session.messages",
    ]) {
      expect(isValidCanonicalCapability(valid), valid).toBe(true);
    }
    for (const invalid of ["host", "pool", "agent", "*", "ns:*", "host.", "pool.", "agent.", "host..exec"]) {
      expect(isValidCanonicalCapability(invalid), invalid).toBe(false);
    }
    const ok = validateCapabilities(["host.*", "pool.list", "agent.run"]);
    expect(ok).toEqual({ ok: true, capabilities: ["host.*", "pool.list", "agent.run"] });
    const bad = validateCapabilities(["host"]);
    expect(bad.ok).toBe(false);
  });

  it("H-2: fleetCapabilitiesFromToken preserves host.*/pool.*/agent.* and rejects bare prefixes/wildcards [oracle: fleet-mcp.ts]", () => {
    const token = makeToken({
      capabilities: [
        "fleet.repo.pulls.list",
        "host.*",
        "host.exec",
        "pool.list",
        "agent.run",
        "*",
        "ns:*",
        "host.",
        "pool.",
        "agent.",
        "fleet.",
        "cf.zones.list",
      ],
    });
    expect(fleetCapabilitiesFromToken(token)).toEqual([
      "fleet.repo.pulls.list",
      "host.*",
      "host.exec",
      "pool.list",
      "agent.run",
    ]);

    const hostToken = makeToken({
      scope: "hosts:exec pools:read agents:run",
      capabilities: ["host.exec", "pool.*", "agent.run"],
    });
    expect(isFleetToolPermitted(hostToken, "host.exec")).toBe(true);
    expect(isFleetToolPermitted(hostToken, "pool.list")).toBe(true);
    expect(isFleetToolPermitted(hostToken, "agent.run")).toBe(true);
    expect(isFleetToolPermitted(hostToken, "host.delete")).toBe(false);
  });

  it("H-3: allows explicit FLEET_EXEC_ALLOWED_TOOLS & canonical fleet.actions.exec.* verbs while rejecting shell/bash/eval and arbitrary exec 403 [oracle: fleet-mcp.ts + extended-mcp-tools.ts]", () => {
    expect(FLEET_EXEC_ALLOWED_TOOLS.has("host.exec")).toBe(true);
    expect(FLEET_EXEC_ALLOWED_TOOLS.has("host.commander.exec")).toBe(true);
    expect(FLEET_ACTIONS_EXEC_ALLOWED_TOOLS.size).toBe(11);

    expect(isForbiddenFleetTool("host.exec")).toBe(false);
    expect(isForbiddenFleetTool("host.commander.exec")).toBe(false);
    for (const allowedActionExec of [
      "fleet.actions.exec.open",
      "fleet.actions.exec.bind",
      "fleet.actions.exec.command",
      "fleet.actions.exec.stream",
      "fleet.actions.exec.renew",
      "fleet.actions.exec.extend_request",
      "fleet.actions.exec.extend_decide",
      "fleet.actions.exec.close",
      "fleet.actions.exec.session_create",
      "fleet.actions.exec.session_get",
      "fleet.actions.exec.session_list",
    ]) {
      expect(isForbiddenFleetTool(allowedActionExec), allowedActionExec).toBe(false);
    }

    for (const forbidden of [
      "host.shell",
      "host.bash",
      "fleet.exec",
      "fleet.shell.exec",
      "host.exec.raw",
      "fleet.actions.exec.",
      "fleet.actions.exec.a.b",
      "fleet.actions.exec.shell",
      "fleet.actions.exec.bash",
      "fleet.actions.exec.eval",
      "fleet.actions.exec.run_1",
      "fleet.cmd.run",
      "host.eval",
      "host.subprocess",
    ]) {
      expect(isForbiddenFleetTool(forbidden), forbidden).toBe(true);
      const denied = authorizeFleetToolCall(
        makeToken({ scope: "hosts:exec fleet:test", capabilities: ["host.*", "fleet.*"] }),
        forbidden,
        {},
      );
      expect(denied.ok, forbidden).toBe(false);
      if (!denied.ok) {
        expect(denied.status).toBe(403);
        expect(denied.error).toBe("forbidden_capability");
      }
    }

    // host.exec requires exact hosts:exec scope + host.exec/host.* capability.
    const okHostExec = authorizeFleetToolCall(
      makeToken({ scope: "hosts:exec", capabilities: ["host.exec"] }),
      "host.exec",
      { host: "h1", command: "uname -a" },
    );
    expect(okHostExec).toEqual({ ok: true, requiredScope: "hosts:exec", repo: undefined });

    const noScope = authorizeFleetToolCall(makeToken({ scope: "hosts:read", capabilities: ["host.*"] }), "host.exec", {
      host: "h1",
      command: "uname -a",
    });
    expect(noScope.ok).toBe(false);
    if (!noScope.ok) {
      expect(noScope.status).toBe(403);
      expect(noScope.error).toBe("insufficient_scope");
    }

    // host.commander.exec is registered and requires hosts:exec + capability.
    const okCommanderExec = authorizeFleetToolCall(
      makeToken({ scope: "hosts:exec", capabilities: ["host.commander.exec"] }),
      "host.commander.exec",
      { host: "h1", command: "uname -a" },
    );
    expect(okCommanderExec).toEqual({ ok: true, requiredScope: "hosts:exec", repo: undefined });

    const commanderNoScope = authorizeFleetToolCall(
      makeToken({ scope: "hosts:read", capabilities: ["host.*"] }),
      "host.commander.exec",
      { host: "h1", command: "uname -a" },
    );
    expect(commanderNoScope.ok).toBe(false);
    if (!commanderNoScope.ok) {
      expect(commanderNoScope.status).toBe(403);
      expect(commanderNoScope.error).toBe("insufficient_scope");
    }

    // Unregistered tools (not yet in FLEET_TOOL_REQUIRED_SCOPES) still fail closed 403.
    const unregistered = authorizeFleetToolCall(
      makeToken({ scope: "hosts:exec fleet:test", capabilities: ["host.*", "fleet.*"] }),
      "fleet.actions.exec.open",
      {},
    );
    expect(unregistered.ok).toBe(false);
    if (!unregistered.ok) expect(unregistered.status).toBe(403);
  });

  it("id-key-vault directly rejects shared 'pm-managed' sentinel clientId [oracle: id-key-vault.ts validateClientId]", async () => {
    const kv = new MemoryKV();
    for (const badId of ["pm-managed", "PM-MANAGED", " pm-managed "]) {
      await expect(
        getOrCreateClientIdentity(badId, { OAUTH_KV: kv as unknown as KVNamespace, ID_KEY_VAULT_KEK: TEST_KEK_B64 }),
      ).rejects.toMatchObject({ name: "IdKeyVaultError", code: "invalid_client_id", status: 400 });
    }
    expect(kv.keys()).toEqual([]);
  });
});

describe("P1-8: ID_NAV Service Binding preference and fallback", () => {
  const ownerGrant = { ownerVerified: true, scopes: [ID_NAV_SCOPE], capabilities: [ID_NAV_TOOL] };

  it("prefers env.ID_NAV Service Binding over ID_NAV_BASE and still sends Authorization: Bearer [oracle: pkgs/id/nav-worker/src/index.ts:68-85]", async () => {
    const bindingFetch = vi.fn(
      async (_input: RequestInfo | URL, _init?: RequestInit) =>
        new Response(JSON.stringify({ neighbors: ["obj-2"] }), {
          status: 200,
          headers: { "content-type": "application/json", "x-id-nav-snapshot": "2026-12-31T00:00:00Z" },
        }),
    );
    const httpFetch = vi.fn();
    const env = {
      ID_NAV: { fetch: bindingFetch } as unknown as Fetcher,
      ID_NAV_BASE: "https://id-nav.developing-today.workers.dev",
      ID_NAV_SERVICE_TOKEN: "svc_id_nav_binding_tok",
    };

    expect(isIdNavConfigured({ ID_NAV: env.ID_NAV, ID_NAV_SERVICE_TOKEN: env.ID_NAV_SERVICE_TOKEN })).toBe(true);
    expect(isIdNavConfigured({ ID_NAV: env.ID_NAV })).toBe(false);

    const res = await callIdNav(ownerGrant, { op: "neighbors", id: "obj-1" }, env, httpFetch);
    expect(res).toEqual({ ok: true, data: { neighbors: ["obj-2"] } });
    expect(bindingFetch).toHaveBeenCalledOnce();
    expect(httpFetch).not.toHaveBeenCalled();

    const [url, init] = bindingFetch.mock.calls[0]!;
    expect(url).toBe("https://id-nav.internal/v1/nav");
    expect(init?.redirect).toBe("manual");
    const headers = new Headers(init?.headers);
    expect(headers.get("authorization")).toBe("Bearer svc_id_nav_binding_tok");

    // Fails closed without ID_NAV_SERVICE_TOKEN even when ID_NAV binding is present.
    const unauthRes = await callIdNav(ownerGrant, { op: "neighbors", id: "obj-1" }, { ID_NAV: env.ID_NAV }, httpFetch);
    expect(unauthRes).toEqual({ ok: false, error: "id_nav_unconfigured" });
    expect(bindingFetch).toHaveBeenCalledOnce();
  });
});

describe("P1-8: Pure-TS BLAKE3 & canonical id.graph-pack/v1|v2", () => {
  it("matches official BLAKE3 empty vector and pkgs/id-explorer/graph/blake3.mjs across chunk boundaries [oracle: BLAKE3 spec + blake3.mjs]", () => {
    // Official BLAKE3-256 test vector for empty input ("")
    expect(blake3Hex(new Uint8Array(0))).toBe("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");

    for (const len of [0, 1, 3, 63, 64, 65, 1023, 1024, 1025, 2048, 2049, 5000]) {
      const buf = new Uint8Array(len);
      for (let i = 0; i < len; i += 1) buf[i] = i % 251;
      expect(blake3Hex(buf), `len=${len}`).toBe(oracleBlake3Hex(buf));
    }
  });

  it("builds byte-exact canonical v1 directed and v2 undirected link packs accepted by id-explorer unpack() [oracle: pkgs/id-explorer/graph/pack.mjs]", () => {
    const a = makeFileDescriptor("alpha.txt", "alpha content");
    const b = makeFileDescriptor("beta.txt", "beta content");

    const directed = buildCanonicalLinkPack({
      fromId: a.id,
      fromObj: a.obj,
      toId: b.id,
      toObj: b.obj,
      relation: "references",
      note: "directed link test",
      undirected: false,
    });
    expect(directed.version).toBe("v1");
    expect(new TextDecoder().decode(directed.bytes.subarray(0, 17))).toBe("id.graph-pack/v1\n");
    const unpackedDirected = oracleUnpack(directed.bytes) as { objects: Map<string, unknown> };
    expect(unpackedDirected.objects.size).toBe(3);
    expect(unpackedDirected.objects.has(directed.linkId)).toBe(true);
    expect(unpackGraphMetadata(directed.bytes).version).toBe("v1");

    // Pass larger ID first to verify canonical from <= to normalization for undirected v2 link.
    const [larger, smaller] = a.id > b.id ? [a, b] : [b, a];
    const undirected = buildCanonicalLinkPack({
      fromId: larger.id,
      fromObj: larger.obj,
      toId: smaller.id,
      toObj: smaller.obj,
      relation: "related",
      note: "",
      undirected: true,
    });
    expect(undirected.version).toBe("v2");
    expect(undirected.from).toBe(smaller.id);
    expect(undirected.to).toBe(larger.id);
    expect(new TextDecoder().decode(undirected.bytes.subarray(0, 17))).toBe("id.graph-pack/v2\n");
    const unpackedUndirected = oracleUnpack(undirected.bytes) as { objects: Map<string, Record<string, unknown>> };
    expect(unpackedUndirected.objects.get(undirected.linkId)).toEqual({
      from: smaller.id,
      kind: "link",
      note: "",
      relation: "related",
      to: larger.id,
      undirected: true,
    });
  });
});

describe("P1-8: Full 23-tool hosted id.* read/write + id.host.exec parity", () => {
  const originalFetch = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = originalFetch;
    vi.restoreAllMocks();
  });

  it("declares all 23 id.* tools and enforces exact OAuth tools/list scope & owner-grant boundaries [oracle: P1-8 23-tool matrix]", async () => {
    expect(ID_TOOL_DEFINITIONS).toHaveLength(23);
    expect(Object.keys(ID_TOOL_REQUIRED_SCOPES).sort()).toEqual(ID_TOOL_DEFINITIONS.map((t) => t.name).sort());

    const kv = new MemoryKV();
    const env = makeWorkerEnv(kv);

    // 1. id:read only -> 13 tools (no id.nav, no id:write, no id.host.exec)
    await seedOAuthToken(kv, "tok-id-read", { scope: "id:read" });
    const readList = (await (await worker.fetch(rpcReq("tools/list", {}, "tok-id-read"), env)).json()) as {
      result: { tools: Array<{ name: string }> };
    };
    const readNames = new Set(readList.result.tools.map((t) => t.name));
    expect(readNames.size).toBe(13);
    expect(readNames.has("id.whoami")).toBe(true);
    expect(readNames.has("id.graph.discovery")).toBe(true);
    expect(readNames.has("id.graph.walk")).toBe(true);
    expect(readNames.has("id.identity.verify")).toBe(true);
    expect(readNames.has("id.nav")).toBe(false);
    expect(readNames.has("id.identity.sign")).toBe(false);
    expect(readNames.has(ID_HOST_EXEC_TOOL)).toBe(false);

    // 2. id:read + id:nav:read WITHOUT id_owner_grant -> id.nav MUST NOT appear or execute
    await seedOAuthToken(kv, "tok-no-nav-grant", { scope: "id:read id:nav:read", capabilities: ["id.nav", "id.*"] });
    const noNavList = (await (await worker.fetch(rpcReq("tools/list", {}, "tok-no-nav-grant"), env)).json()) as {
      result: { tools: Array<{ name: string }> };
    };
    expect(noNavList.result.tools.some((t) => t.name === "id.nav")).toBe(false);
    const noNavCall = await worker.fetch(
      rpcReq("tools/call", { name: "id.nav", arguments: { op: "neighbors", id: "obj-1" } }, "tok-no-nav-grant"),
      env,
    );
    expect(noNavCall.status).toBe(403);

    // 3. id:read + id:write WITHOUT hosts:exec -> 21 tools (no id.host.exec, no id.nav)
    await seedOAuthToken(kv, "tok-id-rw", { scope: "id:read id:write" });
    const rwList = (await (await worker.fetch(rpcReq("tools/list", {}, "tok-id-rw"), env)).json()) as {
      result: { tools: Array<{ name: string }> };
    };
    expect(rwList.result.tools).toHaveLength(21);
    expect(rwList.result.tools.some((t) => t.name === "id.graph.link")).toBe(true);
    expect(rwList.result.tools.some((t) => t.name === ID_HOST_EXEC_TOOL)).toBe(false);

    // 4. id:read + id:write + hosts:exec -> 22 tools including id.host.exec
    await seedOAuthToken(kv, "tok-id-exec", { scope: "id:read id:write hosts:exec" });
    const execList = (await (await worker.fetch(rpcReq("tools/list", {}, "tok-id-exec"), env)).json()) as {
      result: { tools: Array<{ name: string }> };
    };
    expect(execList.result.tools.some((t) => t.name === ID_HOST_EXEC_TOOL)).toBe(true);
  });

  it("executes all 12 new id:read tools with exact upstream contracts and binary-safe id.blob.get [oracle: pkgs/id-explorer/src/{graph,store,run-evidence}.mjs]", async () => {
    const kv = new MemoryKV();
    const env: IdAdapterEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: TEST_KEK_B64,
      LAUNCHPAD_ORIGIN,
    };
    const ctx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read", "id:write"]),
    };
    const a = makeFileDescriptor("a.txt", "hello a");
    const b = makeFileDescriptor("b.txt", "hello b");
    const c = makeFileDescriptor("c.txt", "hello c");
    const rawPng = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0x00, 0xfe]);

    const seenUrls: string[] = [];
    const seenAuthCookies: string[] = [];
    const fetchMock = createLaunchpadAuthFetch(async (url, _init, headers) => {
      seenUrls.push(url);
      if (headers.get("cookie")) seenAuthCookies.push(url);
      const u = new URL(url);
      if (u.pathname === "/.well-known/id-graph") {
        return new Response(JSON.stringify({ schema: "id.graph.discovery/v1", rooms: ["general", "connections"] }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      if (u.pathname === "/try/graph/api") {
        if (u.searchParams.has("q")) {
          return new Response(JSON.stringify({ items: [{ id: a.id }], next: null }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("id")) {
          return new Response(JSON.stringify({ id: a.id, object: a.obj }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("hash")) {
          return new Response(JSON.stringify({ items: [{ id: a.id }], next: null }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("node")) {
          const node = u.searchParams.get("node");
          if (node === a.id) {
            return new Response(
              JSON.stringify({
                items: [{ id: "link-ab", object: { kind: "link", from: a.id, to: b.id, relation: "refs", note: "" } }],
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          }
          if (node === b.id) {
            return new Response(
              JSON.stringify({
                items: [{ id: "link-bc", object: { kind: "link", from: b.id, to: c.id, relation: "refs", note: "" } }],
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          }
          return new Response(JSON.stringify({ items: [] }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("feed")) {
          return new Response(JSON.stringify({ feed: u.searchParams.get("feed"), items: [] }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("actionsFor")) {
          return new Response(JSON.stringify({ items: [{ id: "act-1", verb: "post" }], next: null }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (u.searchParams.has("blob")) {
          if (u.searchParams.get("range") === "bytes=0-3") {
            return new Response(rawPng.subarray(0, 4), {
              status: 206,
              headers: {
                "content-type": "image/png",
                "content-range": `bytes 0-3/${rawPng.byteLength}`,
                etag: `"${a.obj.hash}"`,
              },
            });
          }
          return new Response(rawPng, {
            status: 200,
            headers: { "content-type": "application/octet-stream", etag: `"${a.obj.hash}"` },
          });
        }
      }
      if (u.pathname === "/try/store/api") {
        const discovery = u.searchParams.get("discovery") === "1";
        return new Response(
          JSON.stringify(discovery ? { apps: [{ id: "demo-app" }] } : { listings: [{ id: "pub-1" }] }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (u.pathname === "/try/replay-objects/v1/") {
        return new Response(JSON.stringify({ objects: [{ id: "rep-1" }], cursor: null }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      throw new Error(`Unexpected URL: ${url}`);
    });

    expect((await handleIdToolCall("id.graph.discovery", {}, env, ctx, fetchMock)).ok).toBe(true);
    expect(
      (
        await handleIdToolCall(
          "id.graph.search",
          { q: "mcpx", room: "general", limit: 10, sort: "recent", scope: "posts", excludeKinds: ["link"] },
          env,
          ctx,
          fetchMock,
        )
      ).ok,
    ).toBe(true);
    expect((await handleIdToolCall("id.graph.get", { id: a.id, details: true }, env, ctx, fetchMock)).ok).toBe(true);
    expect(
      (await handleIdToolCall("id.graph.get", { hash: a.obj.hash, limit: 5, before: 99 }, env, ctx, fetchMock)).ok,
    ).toBe(true);
    // Reject mutually exclusive id + hash
    expect((await handleIdToolCall("id.graph.get", { id: a.id, hash: a.obj.hash }, env, ctx, fetchMock)).ok).toBe(
      false,
    );

    expect(
      (
        await handleIdToolCall(
          "id.graph.node",
          { id: a.id, direction: "out", hops: 2, cursor: "c1", activity: true },
          env,
          ctx,
          fetchMock,
        )
      ).ok,
    ).toBe(true);
    expect((await handleIdToolCall("id.graph.node", { id: a.id, hops: 1, cursor: "c1" }, env, ctx, fetchMock)).ok).toBe(
      false,
    );

    expect((await handleIdToolCall("id.graph.feed", { feed: "recent", limit: 5 }, env, ctx, fetchMock)).ok).toBe(true);
    expect((await handleIdToolCall("id.graph.feed", { feed: "mine", limit: 5 }, env, ctx, fetchMock)).ok).toBe(true);
    expect(seenAuthCookies.some((u) => u.includes("feed=mine"))).toBe(true);

    expect(
      (await handleIdToolCall("id.graph.actions", { id: a.id, verb: "post", limit: 5 }, env, ctx, fetchMock)).ok,
    ).toBe(true);

    // Launchpad BFS walk (auto falls back to launchpad without id:nav:read)
    const walkLp = await handleIdToolCall(
      "id.graph.walk",
      { id: a.id, direction: "out", max_depth: 2, limit: 10 },
      env,
      ctx,
      fetchMock,
    );
    expect(walkLp.ok).toBe(true);
    if (walkLp.ok) {
      const data = walkLp.data as { backend: string; nodes: string[]; edges: unknown[]; requests_made: number };
      expect(data.backend).toBe("launchpad");
      expect(data.nodes).toEqual(expect.arrayContaining([a.id, b.id, c.id]));
      expect(data.edges.length).toBe(2);
      expect(data.requests_made).toBe(2);
    }

    // id.graph.walk backend="nav" fails closed 403 without idNavAuthorized even if id:nav:read is in grantedScopes
    const walkNavDenied = await handleIdToolCall("id.graph.walk", { id: "obj-1", backend: "nav" }, env, ctx, fetchMock);
    expect(walkNavDenied.ok).toBe(false);
    if (!walkNavDenied.ok) expect(walkNavDenied.status).toBe(403);

    const walkNavScopeOnlyDenied = await handleIdToolCall(
      "id.graph.walk",
      { id: "obj-1", backend: "nav" },
      env,
      { ...ctx, grantedScopes: new Set(["id:read", "id:nav:read"]) },
      fetchMock,
    );
    expect(walkNavScopeOnlyDenied.ok).toBe(false);
    if (!walkNavScopeOnlyDenied.ok) expect(walkNavScopeOnlyDenied.status).toBe(403);

    const walkNavUnconfigured = await handleIdToolCall(
      "id.graph.walk",
      { id: "obj-1", backend: "nav" },
      env,
      { ...ctx, grantedScopes: new Set(["id:read", "id:nav:read"]), idNavAuthorized: true },
      fetchMock,
    );
    expect(walkNavUnconfigured.ok).toBe(false);
    if (!walkNavUnconfigured.ok) {
      expect(walkNavUnconfigured.status).toBe(503);
      expect(walkNavUnconfigured.error).toBe("id_nav_unconfigured");
    }

    // id.graph.walk backend="nav" succeeds via ID_NAV binding when idNavAuthorized + id:nav:read are granted
    const navBindingFetch = vi.fn(async (_u: RequestInfo | URL, init?: RequestInit) => {
      const body = JSON.parse(String(init?.body ?? "{}")) as { op: string; id: string };
      return new Response(JSON.stringify({ neighbors: body.id === "obj-1" ? ["obj-2"] : [] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });
    const walkNavOk = await handleIdToolCall(
      "id.graph.walk",
      { id: "obj-1", backend: "auto", direction: "out", max_depth: 2 },
      { ...env, ID_NAV: { fetch: navBindingFetch } as unknown as Fetcher, ID_NAV_SERVICE_TOKEN: "svc-nav-tok" },
      { ...ctx, grantedScopes: new Set(["id:read", "id:nav:read"]), idNavAuthorized: true },
      fetchMock,
    );
    expect(walkNavOk.ok).toBe(true);
    if (walkNavOk.ok) {
      const data = walkNavOk.data as { backend: string; nodes: string[]; requests_made: number };
      expect(data.backend).toBe("nav");
      expect(data.nodes).toEqual(expect.arrayContaining(["obj-1", "obj-2"]));
      expect(navBindingFetch).toHaveBeenCalled();
    }

    // id.blob.get binary safety (non-UTF-8 PNG bytes never parsed as JSON!)
    const blobRes = await handleIdToolCall("id.blob.get", { id: a.id }, env, ctx, fetchMock);
    expect(blobRes.ok).toBe(true);
    if (blobRes.ok) {
      const data = blobRes.data as { encoding: string; base64: string; byte_length: number };
      expect(data.encoding).toBe("base64");
      expect(data.byte_length).toBe(rawPng.byteLength);
      expect(atob(data.base64).charCodeAt(0)).toBe(0x89);
    }
    const blobRange = await handleIdToolCall("id.blob.get", { id: a.id, range: "bytes=0-3" }, env, ctx, fetchMock);
    expect(blobRange.ok).toBe(true);
    if (blobRange.ok) {
      expect((blobRange.data as { status: number; byte_length: number }).status).toBe(206);
      expect((blobRange.data as { byte_length: number }).byte_length).toBe(4);
    }
    expect(
      (await handleIdToolCall("id.blob.get", { id: a.id, range: "bytes=0-1", offset: 0 }, env, ctx, fetchMock)).ok,
    ).toBe(false);

    expect((await handleIdToolCall("id.publications.list", { q: "maze", kind: "app" }, env, ctx, fetchMock)).ok).toBe(
      true,
    );
    expect((await handleIdToolCall("id.apps.catalog", { host: "launchpad", q: "maze" }, env, ctx, fetchMock)).ok).toBe(
      true,
    );
    expect(
      (await handleIdToolCall("id.replays.inventory", { cursor: "cur1", includeUntrusted: true }, env, ctx, fetchMock))
        .ok,
    ).toBe(true);
    expect(seenUrls.some((u) => u.includes("/try/store/api?discovery=1"))).toBe(true);
    expect(seenUrls.some((u) => u.includes("/try/replay-objects/v1/?cursor=cur1&includeUntrusted=1"))).toBe(true);
  });

  it("executes all 8 id:write tools with required Origin/Cookie/X-ID-Viewer/Content-Length/viewer headers and real Ed25519 sign/verify round-trip [oracle: graph.mjs + store.mjs + circles.mjs + WebCrypto Ed25519]", async () => {
    const kv = new MemoryKV();
    const env: IdAdapterEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: TEST_KEK_B64,
      LAUNCHPAD_ORIGIN,
    };
    const writeCtx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read", "id:write"]),
    };
    const readOnlyCtx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read"]),
    };

    // Every id:write tool fails closed 403 without id:write scope.
    for (const writeTool of [
      "id.identity.sign",
      "id.graph.publish",
      "id.graph.link",
      "id.blob.put",
      "id.publications.publish",
      "id.circles.create",
      "id.circles.post",
      "id.circles.membership",
    ]) {
      const denied = await handleIdToolCall(writeTool, {}, env, readOnlyCtx);
      expect(denied.ok, `${writeTool} without id:write`).toBe(false);
      if (!denied.ok) expect(denied.status).toBe(403);
    }

    // 1. id.identity.sign + id.identity.verify round-trip (real WebCrypto Ed25519, zero private key leak)
    const signRes = await handleIdToolCall("id.identity.sign", { message: "hello canonical id" }, env, writeCtx);
    expect(signRes.ok).toBe(true);
    if (!signRes.ok) throw new Error("sign failed");
    const signed = signRes.data as {
      public_id: string;
      public_hex: string;
      signature_hex: string;
      signature_b64url: string;
      algorithm: string;
    };
    expect(signed.algorithm).toBe("Ed25519");
    expect(signed.public_id).toBe(`u-${signed.public_hex}`);
    const signSerialized = JSON.stringify(signed);
    expect(signSerialized).not.toContain("wrapped_seed");
    expect(signSerialized).not.toContain("private");
    expect(signSerialized).not.toContain(TEST_KEK_B64);

    // Verify with hex, base64url, default vault public key, and tampered message
    const verifyHex = await handleIdToolCall(
      "id.identity.verify",
      { message: "hello canonical id", signature_hex: signed.signature_hex, public_id: signed.public_id },
      env,
      readOnlyCtx,
    );
    expect(verifyHex).toEqual({
      ok: true,
      data: { valid: true, public_id: signed.public_id, public_hex: signed.public_hex, algorithm: "Ed25519" },
    });
    const verifyB64 = await handleIdToolCall(
      "id.identity.verify",
      { message: "hello canonical id", signature_b64url: signed.signature_b64url },
      env,
      readOnlyCtx,
    );
    expect(verifyB64.ok && (verifyB64.data as { valid: boolean }).valid).toBe(true);
    const verifyTampered = await handleIdToolCall(
      "id.identity.verify",
      { message: "tampered message", signature_hex: signed.signature_hex, public_hex: signed.public_hex },
      env,
      readOnlyCtx,
    );
    expect(verifyTampered.ok && (verifyTampered.data as { valid: boolean }).valid).toBe(false);

    // 2-8: Launchpad write tools with strict header + body verification
    const a = makeFileDescriptor("from.txt", "source doc");
    const b = makeFileDescriptor("to.txt", "target doc");
    const uploadPartsReceived: number[] = [];
    const circleId = "11111111-2222-4333-8444-555555555555";
    const otherMember = `u-${"a".repeat(64)}`;

    const fetchMock = createLaunchpadAuthFetch(async (url, init, headers) => {
      const u = new URL(url);
      if (u.pathname === "/try/graph/api" && init.method === "GET") {
        const reqId = u.searchParams.get("id");
        if (reqId === a.id) {
          return new Response(JSON.stringify({ id: a.id, object: a.obj }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (reqId === b.id) {
          return new Response(JSON.stringify({ id: b.id, object: b.obj }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
      }
      if (init.method === "POST") {
        // Every Launchpad write MUST include Origin, Cookie, and exact Content-Length
        expect(headers.get("origin")).toBe(LAUNCHPAD_ORIGIN);
        expect(headers.get("cookie")).toContain("__Host-launchpad=");
        const rawBytes =
          init.body instanceof Uint8Array ? init.body : new TextEncoder().encode(String(init.body ?? ""));
        expect(headers.get("content-length")).toBe(String(rawBytes.byteLength));

        if (u.pathname === "/try/graph/api") {
          expect(headers.get("x-id-viewer")).toBe(signed.public_id);
          const uploadOp = u.searchParams.get("upload");
          if (uploadOp === "init") {
            const body = JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>;
            expect(typeof body["expectedHash"]).toBe("string");
            expect((body["expectedHash"] as string).startsWith("content/raw-blake3-256.")).toBe(true);
            return new Response(
              JSON.stringify({ uploadId: "upl-001", totalSize: body["totalSize"], chunkBytes: body["chunkBytes"] }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          }
          if (uploadOp === "part") {
            uploadPartsReceived.push(Number(u.searchParams.get("part")));
            return new Response(JSON.stringify({ ok: true, part: Number(u.searchParams.get("part")) }), {
              status: 200,
              headers: { "content-type": "application/json" },
            });
          }
          if (uploadOp === "complete") {
            return new Response(
              JSON.stringify({
                id: a.id,
                contentId: a.obj.hash,
                byteLength: 3000,
                chunkBytes: 1024,
                chunkCount: uploadPartsReceived.length,
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          }
          if (headers.get("content-type") === "application/octet-stream") {
            // Validate binary graph pack directly against id-explorer pack.mjs oracle!
            const unpacked = oracleUnpack(rawBytes) as { objects: Map<string, unknown> };
            expect(unpacked.objects.size).toBe(3);
            return new Response(JSON.stringify({ id: graphDigest(rawBytes) }), {
              status: 200,
              headers: { "content-type": "application/json" },
            });
          }
          const jsonBody = JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>;
          expect(jsonBody["viewer"]).toBe(signed.public_id);
          return new Response(JSON.stringify({ id: a.id, room: jsonBody["room"] }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }

        if (u.pathname === "/try/store/api") {
          const jsonBody = JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>;
          expect(jsonBody["op"]).toBe("publish");
          return new Response(JSON.stringify({ ok: true, id: "pub-new-1" }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }

        if (u.pathname === "/try/community/circles") {
          const jsonBody = JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>;
          expect(jsonBody["viewer"]).toBe(signed.public_id);
          if (jsonBody["op"] === "create") {
            return new Response(JSON.stringify({ id: circleId }), {
              status: 200,
              headers: { "content-type": "application/json" },
            });
          }
          return new Response(JSON.stringify({ ok: true, op: jsonBody["op"] }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
      }
      throw new Error(`Unexpected request: ${init.method} ${url}`);
    });

    // id.graph.publish (JSON)
    const pubJson = await handleIdToolCall(
      "id.graph.publish",
      { room: "general", text: "Hello from MCPX", details: true },
      env,
      writeCtx,
      fetchMock,
    );
    expect(pubJson.ok).toBe(true);

    // id.graph.publish (binary canonical pack_base64 + rejects malformed pack)
    const validPack = buildCanonicalLinkPack({
      fromId: a.id,
      fromObj: a.obj,
      toId: b.id,
      toObj: b.obj,
      relation: "mentions",
      note: "",
    });
    const validPackB64 = btoa(String.fromCharCode(...validPack.bytes));
    const pubPack = await handleIdToolCall(
      "id.graph.publish",
      { room: "connections", pack_base64: validPackB64 },
      env,
      writeCtx,
      fetchMock,
    );
    expect(pubPack.ok).toBe(true);
    const badPack = await handleIdToolCall(
      "id.graph.publish",
      { room: "connections", pack_base64: btoa("not-a-valid-graph-pack-header-at-all") },
      env,
      writeCtx,
      fetchMock,
    );
    expect(badPack.ok).toBe(false);
    if (!badPack.ok) expect(badPack.status).toBe(400);

    // id.graph.link (v2 undirected)
    const linkRes = await handleIdToolCall(
      "id.graph.link",
      { from: a.id, to: b.id, relation: "links_to", note: "verified pack", undirected: true },
      env,
      writeCtx,
      fetchMock,
    );
    expect(linkRes.ok).toBe(true);
    if (linkRes.ok) {
      const data = linkRes.data as { version: string; undirected: boolean; from: string; to: string };
      expect(data.version).toBe("v2");
      expect(data.undirected).toBe(true);
      expect(data.from <= data.to).toBe(true);
    }

    // id.blob.put (multi-part 3-step chunked upload: 3000 bytes / 1024 chunk_bytes = 3 parts)
    const blobPutRes = await handleIdToolCall(
      "id.blob.put",
      { text: "x".repeat(3000), label: "chunked-test.txt", chunk_bytes: 1024 },
      env,
      writeCtx,
      fetchMock,
    );
    expect(blobPutRes.ok).toBe(true);
    expect(uploadPartsReceived).toEqual([0, 1, 2]);

    // id.publications.publish
    const storePubRes = await handleIdToolCall(
      "id.publications.publish",
      { listing: { title: "Demo", kind: "app" }, filename: "demo.roc", base64: btoa("app-bytes") },
      env,
      writeCtx,
      fetchMock,
    );
    expect(storePubRes.ok).toBe(true);

    // id.circles.{create, post, membership}
    expect((await handleIdToolCall("id.circles.create", { name: "Core Team" }, env, writeCtx, fetchMock)).ok).toBe(
      true,
    );
    expect(
      (
        await handleIdToolCall(
          "id.circles.post",
          { circle: circleId, text: "Private update" },
          env,
          writeCtx,
          fetchMock,
        )
      ).ok,
    ).toBe(true);
    expect(
      (
        await handleIdToolCall(
          "id.circles.membership",
          { op: "add", circle: circleId, member: otherMember },
          env,
          writeCtx,
          fetchMock,
        )
      ).ok,
    ).toBe(true);
  });

  it("id.host.exec requires BOTH id:write AND hosts:exec, blocks shell injection, and routes to fleet-hosted host.exec [oracle: extended-mcp-tools.ts host.exec]", async () => {
    const fleetCalls: Array<{ url: string; body: Record<string, unknown>; auth: string | null }> = [];
    const fleetFetch = vi.fn(async (url: string, init: RequestInit) => {
      const headers = new Headers(init.headers);
      fleetCalls.push({
        url,
        body: JSON.parse(String(init.body ?? "{}")) as Record<string, unknown>,
        auth: headers.get("authorization"),
      });
      return new Response(JSON.stringify({ ok: true, data: { exit_code: 0, stdout: "compacted" } }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });

    const env: IdAdapterEnv = {
      FLEET_HOSTED_BASE: "https://fleet-hosted.example.test",
      FLEET_HOSTED_SERVICE_TOKEN: "svc_fleet_secret_tok",
    };

    // Missing hosts:exec -> 403
    const onlyIdWrite = await handleIdToolCall(
      ID_HOST_EXEC_TOOL,
      { subcommand: "compact", host: "amd-01" },
      env,
      { clientId: CLIENT_ID, ownerVerified: true, grantedScopes: new Set(["id:write"]) },
      fleetFetch,
    );
    expect(onlyIdWrite.ok).toBe(false);
    if (!onlyIdWrite.ok) expect(onlyIdWrite.status).toBe(403);

    // Missing id:write -> 403
    const onlyHostsExec = await handleIdToolCall(
      ID_HOST_EXEC_TOOL,
      { subcommand: "compact", host: "amd-01" },
      env,
      { clientId: CLIENT_ID, ownerVerified: true, grantedScopes: new Set(["hosts:exec"]) },
      fleetFetch,
    );
    expect(onlyHostsExec.ok).toBe(false);
    if (!onlyHostsExec.ok) expect(onlyHostsExec.status).toBe(403);

    const dualCtx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:write", "hosts:exec"]),
    };

    // Reject disallowed subcommand, raw command field, and control chars/NUL in args
    expect((await handleIdToolCall(ID_HOST_EXEC_TOOL, { subcommand: "bash" }, env, dualCtx, fleetFetch)).ok).toBe(
      false,
    );
    expect(
      (
        await handleIdToolCall(
          ID_HOST_EXEC_TOOL,
          { subcommand: "status", command: "id; rm -rf /" },
          env,
          dualCtx,
          fleetFetch,
        )
      ).ok,
    ).toBe(false);
    expect(
      (
        await handleIdToolCall(
          ID_HOST_EXEC_TOOL,
          { subcommand: "status", args: ["bad\x00arg"] },
          env,
          dualCtx,
          fleetFetch,
        )
      ).ok,
    ).toBe(false);
    expect(
      (
        await handleIdToolCall(
          ID_HOST_EXEC_TOOL,
          { subcommand: "status", args: ["line1\nrm -rf /"] },
          env,
          dualCtx,
          fleetFetch,
        )
      ).ok,
    ).toBe(false);
    expect(fleetFetch).not.toHaveBeenCalled();

    // Valid call with metacharacters -> safely POSIX single-quoted and routed to host.exec
    const okRes = await handleIdToolCall(
      ID_HOST_EXEC_TOOL,
      {
        subcommand: "backup",
        args: ["--out", "/tmp/it's; $(whoami).bak"],
        host: "amd-01",
        timeout_sec: 60,
      },
      env,
      dualCtx,
      fleetFetch,
    );
    expect(okRes.ok).toBe(true);
    expect(fleetCalls).toHaveLength(1);
    expect(fleetCalls[0]!.url).toBe("https://fleet-hosted.example.test/v1/mcp/tools/call");
    expect(fleetCalls[0]!.auth).toBe("Bearer svc_fleet_secret_tok");
    // Oracle: pkgs/fleet/hosted-worker/src/routes/mcp-tools.ts:82-103 requires name + arguments (+ tool/args/idempotency_key)
    expect(fleetCalls[0]!.body["name"]).toBe("host.exec");
    expect((fleetCalls[0]!.body["arguments"] as Record<string, unknown>)["command"]).toBe(
      "id 'backup' '--out' '/tmp/it'\\''s; $(whoami).bak'",
    );
    expect(fleetCalls[0]!.body["tool"]).toBe("host.exec");
    expect((fleetCalls[0]!.body["args"] as Record<string, unknown>)["command"]).toBe(
      "id 'backup' '--out' '/tmp/it'\\''s; $(whoami).bak'",
    );
    expect(typeof fleetCalls[0]!.body["idempotency_key"]).toBe("string");
    expect((fleetCalls[0]!.body["idempotency_key"] as string).startsWith("id-host-exec-")).toBe(true);

    // Explicit idempotency_key is preserved; invalid idempotency_key is rejected 400.
    const explicitRes = await handleIdToolCall(
      ID_HOST_EXEC_TOOL,
      { subcommand: "status", host: "amd-01", idempotency_key: "idem-custom-42" },
      env,
      dualCtx,
      fleetFetch,
    );
    expect(explicitRes.ok).toBe(true);
    expect(fleetCalls[1]!.body["idempotency_key"]).toBe("idem-custom-42");
    expect(
      (
        await handleIdToolCall(
          ID_HOST_EXEC_TOOL,
          { subcommand: "status", host: "amd-01", idempotency_key: "bad\nkey" },
          env,
          dualCtx,
          fleetFetch,
        )
      ).ok,
    ).toBe(false);

    // Managed-MCP also enforces dual scope for id.host.exec
    const authorityOnlyWrite: PmManagedAuthorityBinding = {
      exchange: async () => ({ ok: false, reason: "invalid_client" }),
      discover: async () => ({
        ok: true,
        aliases: ["id_exec"],
        tools: [{ alias: "id_exec", tool: ID_HOST_EXEC_TOOL, params: [] }],
      }),
      authorize: async () => ({
        ok: true,
        clientId: CLIENT_ID,
        alias: "id_exec",
        tool: ID_HOST_EXEC_TOOL,
        args: { subcommand: "status", host: "amd-01" },
        scopes: ["id:write"],
        capabilities: [ID_HOST_EXEC_TOOL],
      }),
    };
    const managedDenied = await handleManagedMcp(
      rpcReq("tools/call", { name: "id_exec", arguments: { subcommand: "status", host: "amd-01" } }, MANAGED_TOKEN),
      MANAGED_TOKEN,
      authorityOnlyWrite,
      env,
    );
    expect(managedDenied.status).toBe(403);
  });
});

describe("Wave 2 Rework Regression Suite (B-1..B-4, W-1, W-3, W-4, strict arg validation)", () => {
  const originalFetch = globalThis.fetch;

  afterEach(() => {
    globalThis.fetch = originalFetch;
    vi.restoreAllMocks();
  });

  it("B-1 + W-1: id.graph.walk enforces OAuth id_owner_grant + exact id.nav capability on OAuth & PM-managed paths and preserves parallel id-nav edge kinds [oracle: index.ts:736-747 + managed-mcp.ts:588-593 + navigation-wire.ts:544]", async () => {
    const kv = new MemoryKV();
    const navCalls: Array<{ url: string; body: Record<string, unknown> }> = [];
    const navBindingFetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
      navCalls.push({ url: String(input), body });
      // Wire format from pkgs/id/nav-worker/src/navigation-wire.ts:544 (uses "edge", not "relation")
      return new Response(
        JSON.stringify({
          result: "page",
          items: [
            {
              edge: "references",
              from: "node-a",
              to: "node-b",
              created_at: 1000,
              node: { id: "node-b", kind: "file", created_at: 1000 },
            },
            {
              edge: "mentions",
              from: "node-a",
              to: "node-b",
              created_at: 1001,
              node: { id: "node-b", kind: "file", created_at: 1000 },
            },
          ],
          next: null,
          truncated: null,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });

    const a = makeFileDescriptor("lp-a.txt", "launchpad a");
    const b = makeFileDescriptor("lp-b.txt", "launchpad b");
    const lpFetch = vi.fn(async (input: RequestInfo | URL) => {
      const u = new URL(String(input instanceof URL ? input.href : input));
      if (u.pathname === "/try/graph/api" && u.searchParams.get("node") === a.id) {
        return new Response(
          JSON.stringify({
            items: [{ id: "lp-edge-1", object: { kind: "link", from: a.id, to: b.id, relation: "refs", note: "" } }],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(JSON.stringify({ items: [] }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });
    globalThis.fetch = lpFetch as unknown as typeof fetch;

    const env = makeWorkerEnv(kv, {
      ID_NAV: { fetch: navBindingFetch } as unknown as Fetcher,
      ID_NAV_SERVICE_TOKEN: "svc-id-nav-wave2-secret",
    });

    // 1. OAuth token missing id_owner_grant (even with id:nav:read + capabilities: ["id.nav", "id.*"])
    await seedOAuthToken(kv, "tok-no-owner-grant", {
      scope: "id:read id:nav:read",
      capabilities: ["id.nav", "id.*"],
    });
    const noGrantNav = await worker.fetch(
      rpcReq("tools/call", { name: "id.graph.walk", arguments: { id: a.id, backend: "nav" } }, "tok-no-owner-grant"),
      env,
    );
    expect(noGrantNav.status).toBe(403);
    expect(navCalls).toHaveLength(0);

    // backend="auto" MUST fall back to Launchpad with 0 ID_NAV hits
    const noGrantAuto = await worker.fetch(
      rpcReq(
        "tools/call",
        { name: "id.graph.walk", arguments: { id: a.id, backend: "auto", max_depth: 1 } },
        "tok-no-owner-grant",
      ),
      env,
    );
    expect(noGrantAuto.status).toBe(200);
    const noGrantAutoJson = (await noGrantAuto.json()) as { result: { structuredContent: { backend: string } } };
    expect(noGrantAutoJson.result.structuredContent.backend).toBe("launchpad");
    expect(navCalls).toHaveLength(0);

    // 2. OAuth token WITH id_owner_grant: true but lacking exact "id.nav" capability (only ["id.*"] or ["id.graph.walk"])
    await seedOAuthToken(kv, "tok-wildcard-only", {
      scope: "id:read id:nav:read",
      capabilities: ["id.*"],
      id_owner_grant: true,
    });
    const wildcardDenied = await worker.fetch(
      rpcReq("tools/call", { name: "id.graph.walk", arguments: { id: "node-a", backend: "nav" } }, "tok-wildcard-only"),
      env,
    );
    expect(wildcardDenied.status).toBe(403);
    expect(navCalls).toHaveLength(0);

    await seedOAuthToken(kv, "tok-walk-only", {
      scope: "id:read id:nav:read",
      capabilities: ["id.graph.walk"],
      id_owner_grant: true,
    });
    const walkOnlyDenied = await worker.fetch(
      rpcReq("tools/call", { name: "id.graph.walk", arguments: { id: "node-a", backend: "nav" } }, "tok-walk-only"),
      env,
    );
    expect(walkOnlyDenied.status).toBe(403);
    expect(navCalls).toHaveLength(0);

    // 3. Direct handleIdToolCall("id.nav") without idNavAuthorized fails closed 403
    const directNavDenied = await handleIdToolCall(ID_NAV_TOOL, { op: "neighbors", id: "node-a" }, env, {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set([ID_NAV_SCOPE]),
    });
    expect(directNavDenied.ok).toBe(false);
    if (!directNavDenied.ok) expect(directNavDenied.status).toBe(403);
    expect(navCalls).toHaveLength(0);

    // 4. PM-managed token with scopes ["id:read", "id:nav:read"] + capabilities ["id.graph.walk"] (or ["id.*"]) fails 403 on backend="nav"
    for (const caps of [["id.graph.walk"], ["id.*"]]) {
      const authority: PmManagedAuthorityBinding = {
        exchange: async () => ({ ok: false, reason: "invalid_client" }),
        discover: async () => ({
          ok: true,
          aliases: ["walk"],
          tools: [{ alias: "walk", tool: "id.graph.walk", params: [] }],
        }),
        authorize: async () => ({
          ok: true,
          clientId: CLIENT_ID,
          alias: "walk",
          tool: "id.graph.walk",
          args: { id: "node-a", backend: "nav" },
          scopes: ["id:read", "id:nav:read"],
          capabilities: caps,
        }),
      };
      const managedNavDenied = await handleManagedMcp(
        rpcReq("tools/call", { name: "walk", arguments: { id: "node-a", backend: "nav" } }, MANAGED_TOKEN),
        MANAGED_TOKEN,
        authority,
        env,
      );
      expect(managedNavDenied.status, `caps=${JSON.stringify(caps)}`).toBe(403);
    }
    expect(navCalls).toHaveLength(0);

    // 5. OAuth token missing hosts:exec fails closed 403 on id.host.exec via dispatchOAuthAdapterCall evaluateMcpxAuthz
    await seedOAuthToken(kv, "tok-id-write-no-exec", {
      scope: "id:write",
      capabilities: [ID_HOST_EXEC_TOOL],
    });
    const hostExecNoScope = await worker.fetch(
      rpcReq("tools/call", { name: ID_HOST_EXEC_TOOL, arguments: { subcommand: "status" } }, "tok-id-write-no-exec"),
      env,
    );
    expect(hostExecNoScope.status).toBe(403);
    const hostExecNoScopeJson = (await hostExecNoScope.json()) as { error: { data: { error: string } } };
    expect(hostExecNoScopeJson.error.data.error).toBe("insufficient_scope");

    // 6. Authorized OAuth token with id_owner_grant: true + exact "id.nav" succeeds AND preserves parallel "edge" kinds (W-1)
    await seedOAuthToken(kv, "tok-nav-authorized", {
      scope: "id:read id:nav:read",
      capabilities: ["id.nav", "id.graph.walk"],
      id_owner_grant: true,
    });
    const authWalkRes = await worker.fetch(
      rpcReq(
        "tools/call",
        { name: "id.graph.walk", arguments: { id: "node-a", backend: "nav", direction: "out", max_depth: 1 } },
        "tok-nav-authorized",
      ),
      env,
    );
    expect(authWalkRes.status).toBe(200);
    const authWalkJson = (await authWalkRes.json()) as {
      result: { structuredContent: { backend: string; nodes: string[]; edges: Array<{ edge: string }> } };
    };
    expect(authWalkJson.result.structuredContent.backend).toBe("nav");
    expect(authWalkJson.result.structuredContent.nodes).toEqual(expect.arrayContaining(["node-a", "node-b"]));
    expect(authWalkJson.result.structuredContent.edges).toHaveLength(2);
    expect(authWalkJson.result.structuredContent.edges.map((e) => e.edge).sort()).toEqual(["mentions", "references"]);
    expect(navCalls).toHaveLength(1);
  });

  it("B-2: id.circles.post uses UUIDv4 nonce/replyTo/quote/image, 8192-byte cap, and rejects invalid runtime types on circles.post & graph.publish [oracle: pkgs/id-explorer/src/circles.mjs:18-19,181-196]", async () => {
    const kv = new MemoryKV();
    const env: IdAdapterEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: TEST_KEK_B64,
      LAUNCHPAD_ORIGIN,
    };
    const writeCtx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read", "id:write"]),
    };
    const UUID_V4_ORACLE = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/u;
    const circleId = "11111111-2222-4333-8444-5555555555ab";
    const parentMsgId = "aaaaaaaa-bbbb-4ccc-9ddd-eeeeeeeeeeee";
    const quoteMsgId = "22222222-3333-4444-a555-666666666666";
    const imageId = "77777777-8888-4999-baaa-bbbbbbbbbbbb";
    const blake3Id = `content/raw-blake3-256.${"a".repeat(64)}`;

    const postedBodies: Array<Record<string, unknown>> = [];
    const fetchMock = createLaunchpadAuthFetch(async (_url, init) => {
      const rawBytes = init.body instanceof Uint8Array ? init.body : new TextEncoder().encode(String(init.body ?? ""));
      postedBodies.push(JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>);
      return new Response(JSON.stringify({ id: "99999999-aaaa-4bbb-8ccc-dddddddddddd" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });

    // Omitted nonce generates strict lowercase UUIDv4; UUIDv4 replyTo/quote/image are accepted
    const okRes = await handleIdToolCall(
      "id.circles.post",
      {
        circle: circleId,
        text: "Reply with quote and image",
        replyTo: parentMsgId,
        quote: quoteMsgId,
        image: imageId,
        target: "discussion:1",
        category: "general",
      },
      env,
      writeCtx,
      fetchMock,
    );
    expect(okRes.ok).toBe(true);
    expect(postedBodies).toHaveLength(1);
    expect(typeof postedBodies[0]!["nonce"]).toBe("string");
    expect(UUID_V4_ORACLE.test(postedBodies[0]!["nonce"] as string)).toBe(true);
    expect(postedBodies[0]!["replyTo"]).toBe(parentMsgId);
    expect(postedBodies[0]!["quote"]).toBe(quoteMsgId);
    expect(postedBodies[0]!["image"]).toBe(imageId);

    // Reject BLAKE3 IDs, non-v4/uppercase UUIDs, >8192-byte text, and wrong runtime types
    const invalidCircleCases: Array<Record<string, unknown>> = [
      { circle: "11111111-2222-1333-8444-555555555555", text: "v1 uuid" },
      { circle: circleId.toUpperCase(), text: "uppercase uuid" },
      { circle: circleId, text: "bad nonce", nonce: "4U7ZhkgDsuzqAnehwdqJfY2N" },
      { circle: circleId, text: "blake3 reply", replyTo: blake3Id },
      { circle: circleId, text: "blake3 quote", quote: blake3Id },
      { circle: circleId, text: "blake3 image", image: blake3Id },
      { circle: circleId, text: "x".repeat(8193) },
      { circle: circleId, text: "bad target type", target: 123 },
      { circle: circleId, text: "bad category type", category: true },
    ];
    for (const badArgs of invalidCircleCases) {
      const res = await handleIdToolCall("id.circles.post", badArgs, env, writeCtx, fetchMock);
      expect(res.ok, JSON.stringify(badArgs)).toBe(false);
      if (!res.ok) {
        expect(res.status).toBe(400);
        expect(res.error).toBe("invalid_args");
      }
    }

    // id.circles.membership rejects uppercase / non-v4 circle UUID
    const badMembership = await handleIdToolCall(
      "id.circles.membership",
      { op: "add", circle: circleId.toUpperCase(), member: `u-${"a".repeat(64)}` },
      env,
      writeCtx,
      fetchMock,
    );
    expect(badMembership.ok).toBe(false);
    if (!badMembership.ok) expect(badMembership.status).toBe(400);

    // id.graph.publish rejects wrong runtime types for target/category/details instead of silently dropping them
    for (const badPub of [
      { room: "general", text: "hi", target: 123 },
      { room: "general", text: "hi", category: ["ops"] },
      { room: "general", text: "hi", details: "yes" },
    ]) {
      const res = await handleIdToolCall("id.graph.publish", badPub, env, writeCtx, fetchMock);
      expect(res.ok, JSON.stringify(badPub)).toBe(false);
      if (!res.ok) {
        expect(res.status).toBe(400);
        expect(res.error).toBe("invalid_args");
      }
    }
    expect(postedBodies).toHaveLength(1);
  });

  it("B-3: handleFleetToolCall forwards name + arguments alongside tool + args for extended host.exec calls [oracle: pkgs/fleet/hosted-worker/src/routes/mcp-tools.ts:82-103]", async () => {
    const fleetBodies: Array<Record<string, unknown>> = [];
    const fleetBinding: Fetcher = {
      fetch: vi.fn(async (_input: RequestInfo | URL, init?: RequestInit) => {
        fleetBodies.push(JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>);
        return new Response(JSON.stringify({ ok: true, data: { exit_code: 0, stdout: "ok" } }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }),
    } as unknown as Fetcher;

    const outcome = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 7,
        method: "tools/call",
        params: { name: "host.exec", arguments: { host: "amd-01", command: "uname -a" } },
      },
      new Request(MANAGED_RESOURCE, { method: "POST" }),
      { FLEET_HOSTED: fleetBinding, FLEET_HOSTED_SERVICE_TOKEN: "svc-fleet-tok-b3" },
      makeToken({ scope: "hosts:exec", capabilities: ["host.exec"] }),
      false,
    );
    expect(outcome.status).toBe(200);
    expect(fleetBodies).toHaveLength(1);
    expect(fleetBodies[0]!["name"]).toBe("host.exec");
    expect(fleetBodies[0]!["arguments"]).toEqual({ host: "amd-01", command: "uname -a" });
    expect(fleetBodies[0]!["tool"]).toBe("host.exec");
    expect(fleetBodies[0]!["args"]).toEqual({ host: "amd-01", command: "uname -a" });
  });

  it("B-4: scrubs ID_NAV_SERVICE_TOKEN, FLEET_HOSTED_SERVICE_TOKEN, ID_KEY_VAULT_KEK, bearer, and session cookies in id-mcp.ts & managed-mcp.ts error paths [oracle: upstream-registry.ts scrubSecrets + index.ts:490]", async () => {
    const kv = new MemoryKV();
    const NAV_SECRET = "NAV_SECRET_TOKEN_987654321";
    const FLEET_SECRET = "FLEET_SECRET_TOKEN_123456789";
    const env: IdAdapterEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: TEST_KEK_B64,
      LAUNCHPAD_ORIGIN,
      ID_NAV_SERVICE_TOKEN: NAV_SECRET,
      FLEET_HOSTED_SERVICE_TOKEN: FLEET_SECRET,
      FLEET_HOSTED_BASE: "https://fleet-hosted.example.test",
    };
    const writeCtx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read", "id:write", "hosts:exec"]),
    };

    const leakyFetch = createLaunchpadAuthFetch(async () => {
      return new Response(
        JSON.stringify({
          error: `leaked ${NAV_SECRET} and ${FLEET_SECRET} and ${TEST_KEK_B64} and __Host-launchpad=session_secret_cookie_val`,
        }),
        { status: 500, headers: { "content-type": "application/json" } },
      );
    });

    const pubErr = await handleIdToolCall(
      "id.graph.publish",
      { room: "general", text: "trigger error" },
      env,
      writeCtx,
      leakyFetch,
    );
    expect(pubErr.ok).toBe(false);
    if (!pubErr.ok) {
      expect(pubErr.message).not.toContain(NAV_SECRET);
      expect(pubErr.message).not.toContain(FLEET_SECRET);
      expect(pubErr.message).not.toContain(TEST_KEK_B64);
      expect(pubErr.message).not.toContain("session_secret_cookie_val");
    }

    const blobErrFetch = vi.fn(async () => {
      throw new Error(`socket broke with ${NAV_SECRET} ${FLEET_SECRET} ${TEST_KEK_B64}`);
    });
    const blobErr = await handleIdToolCall(
      "id.blob.get",
      { id: makeFileDescriptor("err.txt", "err").id },
      env,
      writeCtx,
      blobErrFetch,
    );
    expect(blobErr.ok).toBe(false);
    if (!blobErr.ok) {
      expect(blobErr.message).not.toContain(NAV_SECRET);
      expect(blobErr.message).not.toContain(FLEET_SECRET);
      expect(blobErr.message).not.toContain(TEST_KEK_B64);
    }

    // managed-mcp.ts scrubs env secrets AND raw pmat_* bearer token from adapter error messages
    const authority: PmManagedAuthorityBinding = {
      exchange: async () => ({ ok: false, reason: "invalid_client" }),
      discover: async () => ({
        ok: true,
        aliases: ["id_disc"],
        tools: [{ alias: "id_disc", tool: "id.graph.discovery", params: [] }],
      }),
      authorize: async () => ({
        ok: true,
        clientId: CLIENT_ID,
        alias: "id_disc",
        tool: "id.graph.discovery",
        args: {},
        scopes: ["id:read"],
        capabilities: ["id.graph.discovery"],
      }),
    };
    const managedRes = await handleManagedMcp(
      rpcReq("tools/call", { name: "id_disc", arguments: {} }, MANAGED_TOKEN),
      MANAGED_TOKEN,
      authority,
      env,
      {
        idCall: async () => ({
          ok: false,
          status: 502,
          error: "id_unavailable",
          message: `echoed ${NAV_SECRET} ${FLEET_SECRET} ${TEST_KEK_B64} ${MANAGED_TOKEN}`,
        }),
      },
    );
    expect(managedRes.status).toBe(502);
    const managedBodyText = await managedRes.text();
    expect(managedBodyText).not.toContain(NAV_SECRET);
    expect(managedBodyText).not.toContain(FLEET_SECRET);
    expect(managedBodyText).not.toContain(TEST_KEK_B64);
    expect(managedBodyText).not.toContain(MANAGED_TOKEN);
    expect(managedBodyText).toContain("[REDACTED]");
  });

  it("W-3 + W-4: id.blob.get accepts HTTP 200 with null body as 0-byte blob and id.blob.put omits expectedHash when parts > 64 [oracle: pkgs/id-explorer/src/graph.mjs:2989]", async () => {
    const kv = new MemoryKV();
    const env: IdAdapterEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: TEST_KEK_B64,
      LAUNCHPAD_ORIGIN,
    };
    const ctx = {
      clientId: CLIENT_ID,
      ownerVerified: true,
      grantedScopes: new Set(["id:read", "id:write"]),
    };
    const a = makeFileDescriptor("empty.bin", "");

    // W-4: HTTP 200 with null body returns ok: true, byte_length: 0
    const nullBodyFetch = vi.fn(async () => {
      return new Response(null, {
        status: 200,
        headers: { "content-length": "0", "content-type": "application/octet-stream" },
      });
    });
    const emptyBlob = await handleIdToolCall("id.blob.get", { id: a.id }, env, ctx, nullBodyFetch);
    expect(emptyBlob.ok).toBe(true);
    if (emptyBlob.ok) {
      expect((emptyBlob.data as { byte_length: number; base64: string }).byte_length).toBe(0);
      expect((emptyBlob.data as { base64: string }).base64).toBe("");
    }

    // W-3: >64 parts omits expectedHash in upload=init; <=64 parts includes expectedHash
    const initBodies: Array<Record<string, unknown>> = [];
    const uploadFetch = createLaunchpadAuthFetch(async (url, init) => {
      const u = new URL(url);
      const uploadOp = u.searchParams.get("upload");
      if (uploadOp === "init") {
        const rawBytes =
          init.body instanceof Uint8Array ? init.body : new TextEncoder().encode(String(init.body ?? ""));
        const parsed = JSON.parse(new TextDecoder().decode(rawBytes)) as Record<string, unknown>;
        initBodies.push(parsed);
        return new Response(
          JSON.stringify({
            uploadId: `upl-${initBodies.length}`,
            totalSize: parsed["totalSize"],
            chunkBytes: parsed["chunkBytes"],
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (uploadOp === "part") {
        return new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
      return new Response(JSON.stringify({ id: a.id, ok: true }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    });

    // 65 KiB / 1024 = 65 parts > 64 -> expectedHash MUST be omitted
    const put65 = await handleIdToolCall(
      "id.blob.put",
      { text: "a".repeat(65 * 1024), chunk_bytes: 1024 },
      env,
      ctx,
      uploadFetch,
    );
    expect(put65.ok).toBe(true);
    expect("expectedHash" in initBodies[0]!).toBe(false);

    // 64 KiB / 1024 = 64 parts <= 64 -> expectedHash MUST be included
    const put64 = await handleIdToolCall(
      "id.blob.put",
      { text: "a".repeat(64 * 1024), chunk_bytes: 1024 },
      env,
      ctx,
      uploadFetch,
    );
    expect(put64.ok).toBe(true);
    expect(typeof initBodies[1]!["expectedHash"]).toBe("string");
  });
});
