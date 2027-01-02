import { describe, expect, test } from "bun:test";
import { MCPX_ADMIN_CATALOG } from "../src/mcpx-client-configuration.ts";
import { compileMcpxPolicy, routeMcpxAlias, visibleMcpxAliases, type Catalog } from "../src/mcpx-client-policy.ts";

const catalog: Catalog = new Map([
  [
    "github.listPulls",
    {
      scopes: ["fleet:read"],
      params: ["repo", "limit", "state"],
      required: ["repo"],
    },
  ],
  [
    "github.merge",
    {
      scopes: ["fleet:pr:merge"],
      params: ["repo", "number"],
      required: ["repo", "number"],
    },
  ],
  ["fleet.status", { scopes: ["fleet:read"], params: ["handle"], required: ["handle"] }],
]);
const read = new Set(["fleet:read"]);
const raw = {
  name: "CI reader",
  scopes: ["fleet:read"],
  aliases: [
    {
      name: "review_queue",
      tool: "github.listPulls",
      params: {
        repo: { kind: "fixed", value: "developing-today/code" },
        limit: { kind: "default", value: 5 },
        state: { kind: "one_of", values: ["open", "closed"] },
      },
    },
  ],
};
function policy() {
  const value = compileMcpxPolicy(raw, catalog);
  if (!value) throw new Error("fixture policy did not compile");
  return value;
}

describe("PM-managed MCPX client restrictions", () => {
  test("one exact alias is visible and only in the granted scope", () => {
    expect(visibleMcpxAliases(policy(), read)).toEqual(["review_queue"]);
    expect(visibleMcpxAliases(policy(), new Set(["fleet:*"]))).toEqual([]);
    for (const name of ["github.listPulls", "github.merge", "fleet.status", "review_queue.*"]) {
      expect(routeMcpxAlias(policy(), read, catalog, name, {})).toEqual({ ok: false, reason: "not_allowed" });
    }
  });

  test("fills a missing default and projects only the chosen tool arguments", () => {
    expect(routeMcpxAlias(policy(), read, catalog, "review_queue", { state: "open" })).toEqual({
      ok: true,
      tool: "github.listPulls",
      alias: "review_queue",
      args: { repo: "developing-today/code", limit: 5, state: "open" },
    });
    expect(routeMcpxAlias(policy(), read, catalog, "review_queue", { limit: 0 })).toMatchObject({
      ok: true,
      args: { limit: 0 },
    });
  });

  test("refuses changes to fixed values, hidden parameters and unlisted selections", () => {
    for (const args of [
      { repo: "developing-today/code" },
      { repo: "other/private" },
      { state: "all" },
      { state: ["open"] },
      { limit: Infinity },
      { hosted_url: "https://other.invalid" },
      JSON.parse('{"__proto__":{"repo":"other/private"}}'),
      [],
    ]) {
      expect(routeMcpxAlias(policy(), read, catalog, "review_queue", args)).toEqual({
        ok: false,
        reason: "invalid_arguments",
      });
    }
  });

  test("supports distinct aliases for the same tool without granting the raw tool", () => {
    const other = {
      ...raw.aliases[0],
      name: "closed_for_other",
      params: {
        repo: { kind: "fixed", value: "developing-today/other" },
        state: { kind: "fixed", value: "closed" },
      },
    };
    const p = compileMcpxPolicy({ ...raw, aliases: [...raw.aliases, other] }, catalog)!;
    expect(visibleMcpxAliases(p, read)).toEqual(["review_queue", "closed_for_other"]);
    expect(routeMcpxAlias(p, read, catalog, "closed_for_other", undefined)).toMatchObject({
      ok: true,
      args: { repo: "developing-today/other", state: "closed" },
    });
  });

  test("fails closed on unknown tools, extra scopes, shadow aliases and missing required setup", () => {
    for (const invalid of [
      { ...raw, all_tools: true },
      { ...raw, scopes: ["fleet:*"] },
      { ...raw, scopes: ["fleet:read", "fleet:pr:merge"] },
      { ...raw, aliases: [...raw.aliases, ...raw.aliases] },
      { ...raw, aliases: [{ ...raw.aliases[0], name: "github.merge" }] },
      { ...raw, aliases: [{ ...raw.aliases[0], tool: "unknown.tool" }] },
      { ...raw, aliases: [{ ...raw.aliases[0], params: {} }] },
      { ...raw, aliases: [{ ...raw.aliases[0], params: { ...raw.aliases[0].params, extra: { kind: "forward" } } }] },
    ])
      expect(compileMcpxPolicy(invalid, catalog)).toBeNull();
  });

  test("rechecks current catalog requirements before routing", () => {
    const scoped = new Map(catalog);
    scoped.set("github.listPulls", { scopes: ["fleet:pr:merge"], params: ["repo"], required: ["repo"] });
    expect(routeMcpxAlias(policy(), read, scoped, "review_queue", undefined)).toEqual({
      ok: false,
      reason: "not_allowed",
    });
    const expanded = new Map(catalog);
    expanded.set("github.listPulls", {
      scopes: ["fleet:read"],
      params: ["repo", "limit", "state", "owner"],
      required: ["repo", "owner"],
    });
    expect(routeMcpxAlias(policy(), read, expanded, "review_queue", undefined)).toEqual({
      ok: false,
      reason: "invalid_arguments",
    });
  });

  test("forwards bounded JSON arrays/objects and rejects excessive depth or prototype keys (oracle: forward JsonValue bounds)", () => {
    const jsonCatalog: Catalog = new Map([
      [
        "fleet.queue.enqueue",
        { scopes: ["fleet:queue"], params: ["repo", "queue", "packet"], required: ["repo", "queue", "packet"] },
      ],
      [
        "fleet.issue.create",
        { scopes: ["fleet:issue:write"], params: ["repo", "title", "labels"], required: ["repo", "title"] },
      ],
    ]);
    const p = compileMcpxPolicy(
      {
        name: "Queue & issue client",
        scopes: ["fleet:queue", "fleet:issue:write"],
        aliases: [
          {
            name: "enqueue",
            tool: "fleet.queue.enqueue",
            params: {
              repo: { kind: "fixed", value: "developing-today/code" },
              queue: { kind: "forward" },
              packet: { kind: "forward" },
            },
          },
          {
            name: "file_issue",
            tool: "fleet.issue.create",
            params: {
              repo: { kind: "fixed", value: "developing-today/code" },
              title: { kind: "forward" },
              labels: { kind: "forward" },
            },
          },
        ],
      },
      jsonCatalog,
    )!;
    expect(
      routeMcpxAlias(p, new Set(["fleet:queue", "fleet:issue:write"]), jsonCatalog, "file_issue", {
        title: "hello",
        labels: ["bug", "mcpx"],
      }),
    ).toEqual({
      ok: true,
      tool: "fleet.issue.create",
      alias: "file_issue",
      args: { repo: "developing-today/code", title: "hello", labels: ["bug", "mcpx"] },
    });
    expect(
      routeMcpxAlias(p, new Set(["fleet:queue", "fleet:issue:write"]), jsonCatalog, "enqueue", {
        queue: "code",
        packet: { kind: "task", nested: { ok: true } },
      }),
    ).toMatchObject({ ok: true, args: { repo: "developing-today/code", queue: "code" } });
    for (const badPacket of [
      { a: { b: { c: { d: { e: { f: { g: 1 } } } } } } },
      JSON.parse('{"__proto__":{"polluted":true}}'),
      JSON.parse('{"nested":{"constructor":"bad"}}'),
    ]) {
      expect(
        routeMcpxAlias(p, new Set(["fleet:queue", "fleet:issue:write"]), jsonCatalog, "enqueue", {
          queue: "code",
          packet: badPacket,
        }),
      ).toEqual({ ok: false, reason: "invalid_arguments" });
    }
  });

  test("enforces lifted admin policy limits (oracle: MCPX_POLICY_LIMITS)", () => {
    const bigCatalog: Catalog = new Map();
    const scopes: string[] = [];
    const aliases: Array<{ name: string; tool: string; params: Record<string, { kind: "forward" }> }> = [];
    const paramNames = Array.from({ length: 49 }, (_, i) => `p${i}`);
    for (let i = 0; i < 97; i++) {
      const scope = `ns${i}:read`;
      const tool = `ns${i}.read`;
      scopes.push(scope);
      bigCatalog.set(tool, { scopes: [scope], params: paramNames, required: [] });
      aliases.push({ name: `a${i}`, tool, params: {} });
    }
    expect(compileMcpxPolicy({ name: "Too many scopes", scopes, aliases }, bigCatalog)).toBeNull();
    expect(
      compileMcpxPolicy({ name: "Max scopes", scopes: scopes.slice(0, 96), aliases: aliases.slice(0, 96) }, bigCatalog),
    ).not.toBeNull();

    const aliasList513 = Array.from({ length: 513 }, (_, i) => ({
      name: `alias_${i}`,
      tool: "ns0.read",
      params: {},
    }));
    expect(
      compileMcpxPolicy({ name: "Too many aliases", scopes: ["ns0:read"], aliases: aliasList513 }, bigCatalog),
    ).toBeNull();
    expect(
      compileMcpxPolicy({ name: "Max aliases", scopes: ["ns0:read"], aliases: aliasList513.slice(0, 512) }, bigCatalog),
    ).not.toBeNull();

    const params48 = Object.fromEntries(paramNames.slice(0, 48).map((k) => [k, { kind: "forward" as const }]));
    const params49 = Object.fromEntries(paramNames.map((k) => [k, { kind: "forward" as const }]));
    expect(
      compileMcpxPolicy(
        {
          name: "Too many params",
          scopes: ["ns0:read"],
          aliases: [{ name: "a0", tool: "ns0.read", params: params49 }],
        },
        bigCatalog,
      ),
    ).toBeNull();
    const maxParamsPolicy = compileMcpxPolicy(
      { name: "Max params", scopes: ["ns0:read"], aliases: [{ name: "a0", tool: "ns0.read", params: params48 }] },
      bigCatalog,
    )!;
    expect(maxParamsPolicy).not.toBeNull();
    expect(
      routeMcpxAlias(maxParamsPolicy, new Set(["ns0:read"]), bigCatalog, "a0", { p0: "x".repeat(16384) }),
    ).toMatchObject({ ok: true });
    expect(routeMcpxAlias(maxParamsPolicy, new Set(["ns0:read"]), bigCatalog, "a0", { p0: "x".repeat(16385) })).toEqual(
      { ok: false, reason: "invalid_arguments" },
    );
    expect(
      routeMcpxAlias(maxParamsPolicy, new Set(["ns0:read"]), bigCatalog, "a0", {
        p0: { a: { b: { c: { d: { e: 1 } } } } },
      }),
    ).toMatchObject({ ok: true });
    expect(
      routeMcpxAlias(maxParamsPolicy, new Set(["ns0:read"]), bigCatalog, "a0", {
        p0: Array.from({ length: 64 }, (_, i) => i),
      }),
    ).toMatchObject({ ok: true });
    expect(
      routeMcpxAlias(maxParamsPolicy, new Set(["ns0:read"]), bigCatalog, "a0", {
        p0: Array.from({ length: 65 }, (_, i) => i),
      }),
    ).toEqual({ ok: false, reason: "invalid_arguments" });
  });

  test("expanded MCPX_ADMIN_CATALOG includes all canonical namespaces and compiles cleanly (oracle: PROJECT.md catalog)", () => {
    const expectedTools = [
      "fleet.queue.cancel",
      "fleet.secrets.list",
      "fleet.bridge.send",
      "fleet.kv.pipeline",
      "fleet.decisions.sets.list",
      "fleet.feed.get",
      "fleet.repo.labels.list",
      "git.replica.status",
      "git.replica.pulls.checks.list",
      "atlas.search",
      "atlas.cache.inspect",
      "cf.zones.list",
      "cf.dns.upsert",
      "turso.sql.query",
      "turso.sql.exec",
      "launchpad.profile.get",
      "launchpad.store.api.post",
      "id.nav",
      "id.whoami",
      "mcpx.bridge",
    ];
    for (const tool of expectedTools) {
      expect(MCPX_ADMIN_CATALOG.has(tool)).toBe(true);
    }
    const allScopes = [...new Set([...MCPX_ADMIN_CATALOG.values()].flatMap((t) => t.scopes))];
    const allAliases = [...MCPX_ADMIN_CATALOG.entries()].map(([tool, def]) => ({
      name: tool,
      tool,
      params: Object.fromEntries(def.params.map((p) => [p, { kind: "forward" as const }])),
    }));
    const compiled = compileMcpxPolicy(
      { name: "Full Admin", scopes: allScopes, aliases: allAliases },
      MCPX_ADMIN_CATALOG,
    );
    expect(compiled).not.toBeNull();
    expect(compiled!.aliases.size).toBe(MCPX_ADMIN_CATALOG.size);
    expect(compiled!.scopes.has("fleet:secrets:meta")).toBe(true);
    expect(compiled!.scopes.has("git:replica:read")).toBe(true);
    expect(compiled!.scopes.has("cf:write")).toBe(true);
    expect(compiled!.scopes.has("turso:write")).toBe(true);
    expect(compiled!.scopes.has("atlas:admin")).toBe(true);
    expect(compiled!.scopes.has("id:read")).toBe(true);
    expect(compiled!.scopes.has("launchpad:write")).toBe(true);
  });
});
