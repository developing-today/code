import { describe, expect, test } from "bun:test";
import { parseVerifierArgs, runVerifier } from "../scripts/verify-opendesign-server-quota.ts";
import { verifyOpenDesignServer } from "./opendesign-server-verification.ts";

const now = 1_800_000_000_000;
const schema = () => ({
  components: {
    schemas: {
      "Credential.SessionCookie": {
        type: "object",
        properties: { type: { enum: ["session-cookie"] }, quotaOnly: { type: "boolean" } },
      },
    },
  },
});
const credentials = () => ({
  data: [
    { id: "cred_key", integrationID: "opendesign", active: true, value: { type: "key", key: "DO_NOT_PRINT" } },
    {
      id: "cred_cookie",
      integrationID: "opendesign",
      active: false,
      value: { type: "session-cookie", quotaOnly: true, cookie: "", workspaceID: "wrk_fixture" },
    },
  ],
});
const quota = () => ({
  data: {
    providerId: "opendesign",
    providerName: "Open Design",
    ok: true,
    configured: true,
    credentialId: "cred_cookie",
    fetchedAt: now,
    error: null,
    usage: { windows: { monthly: { usedPercent: 25 } } },
  },
});
async function check(change?: (s: any, c: any, q: any) => void) {
  const s = schema(),
    c = credentials(),
    q = quota();
  change?.(s, c, q);
  const requests: Request[] = [];
  const result = await verifyOpenDesignServer({
    baseUrl: "http://localhost:13420",
    auth: { username: "opencode", password: "DO_NOT_PRINT" },
    expectedActiveCredential: "cred_key",
    now,
    fetchImpl: (async (input, init) => {
      const request = new Request(input, init);
      requests.push(request);
      return Response.json(request.url.endsWith("openapi.json") ? s : request.url.endsWith("/credential") ? c : q);
    }) as typeof fetch,
  });
  // Oracle: verification must never send any mutating HTTP method or return secrets.
  expect(requests.every((r) => r.method === "GET")).toBe(true);
  expect(JSON.stringify(result)).not.toContain("DO_NOT_PRINT");
  if (result.ok)
    expect(requests.map((r) => new URL(r.url).pathname)).toEqual([
      "/openapi.json",
      "/api/credential",
      "/api/experimental/credential/provider/opendesign/quota",
      "/api/credential",
    ]);
  return result;
}
describe("OpenDesign adoption guards", () => {
  test("accepts nullable-error current usage and rechecks active credential", async () => {
    // Oracle: deployed schema + safe binding + fresh measurement satisfy every guard.
    expect((await check()).ok).toBe(true);
  });
  const cases: [string, (s: any, c: any, q: any) => void][] = [
    [
      "quota-only-schema",
      (s) => {
        s.components.schemas["Credential.SessionCookie"].properties.quotaOnly.type = "string";
      },
    ],
    [
      "quota-only-schema",
      (s) => {
        s.unrelated = { quotaOnly: true };
        delete s.components.schemas["Credential.SessionCookie"];
      },
    ],
    [
      "active-inference",
      (_, c) => {
        c.data[0].id = "other";
      },
    ],
    [
      "active-inference",
      (_, c) => {
        c.data[0].value.type = "session-cookie";
      },
    ],
    [
      "inactive-quota-cookie",
      (_, c) => {
        c.data[1].value.quotaOnly = false;
      },
    ],
    [
      "inactive-quota-cookie",
      (_, c) => {
        c.data[1].integrationID = "other";
      },
    ],
    [
      "inactive-quota-cookie",
      (_, c) => {
        c.data[1].value.cookie = "unredacted";
      },
    ],
    [
      "credentials",
      (_, c) => {
        c.data = {};
      },
    ],
    [
      "provider-answer",
      (_, __, q) => {
        q.data.providerId = "other";
      },
    ],
    [
      "answered-credential",
      (_, __, q) => {
        q.data.credentialId = "other";
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.ok = false;
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.configured = false;
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.usage.windows = {};
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.usage.windows.monthly.usedPercent = "25";
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.fetchedAt = now - 600_001;
      },
    ],
    [
      "current-usage",
      (_, __, q) => {
        q.data.fetchedAt = now + 60_001;
      },
    ],
  ];
  for (const [index, [guard, mutate]] of cases.entries())
    test(`fails closed: ${guard} ${index}`, async () => {
      // Oracle: one broken prerequisite cannot report successful adoption.
      expect(await check(mutate)).toMatchObject({ ok: false, guard });
    });
  test("rejects absent attribution and empty, non-finite, or out-of-range measurements", async () => {
    // Oracle: missing evidence never upgrades to adoption-ready.
    expect(
      await check((_, __, q) => {
        delete q.data.credentialId;
      }),
    ).toMatchObject({ guard: "answered-credential" });
    for (const value of [null, -1, 101, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(
        await check((_, __, q) => {
          q.data.usage.windows.monthly.usedPercent = value;
        }),
      ).toMatchObject({ ok: false });
    }
  });
  test("detects active inference key changes during quota fetch", async () => {
    // Oracle: the post-answer credential snapshot must preserve the pre-recorded key.
    let reads = 0;
    const result = await verifyOpenDesignServer({
      baseUrl: "http://localhost",
      auth: { username: "u", password: "p" },
      expectedActiveCredential: "cred_key",
      now,
      fetchImpl: (async (input) => {
        const path = new URL(String(input)).pathname;
        if (path === "/openapi.json") return Response.json(schema());
        if (path.endsWith("/quota")) return Response.json(quota());
        const body = credentials();
        if (++reads === 2) body.data[0]!.id = "changed";
        return Response.json(body);
      }) as typeof fetch,
    });
    expect(result).toEqual({ ok: false, guard: "active-inference" });
  });
  test("sanitizes transport and malformed JSON failures", async () => {
    // Oracle: neither thrown diagnostics nor response bodies leave the verifier.
    for (const fetchImpl of [
      async () => {
        throw Error("DO_NOT_PRINT");
      },
      async () => new Response("DO_NOT_PRINT"),
    ]) {
      const result = await verifyOpenDesignServer({
        baseUrl: "http://localhost",
        auth: { username: "u", password: "p" },
        expectedActiveCredential: "cred_key",
        fetchImpl: Object.assign(fetchImpl, { preconnect: () => {} }),
      });
      expect(result).toEqual({ ok: false, guard: "schema-response" });
    }
  });
});
describe("strict operator arguments", () => {
  test("requires explicit expected ID; accepts both option spellings", () => {
    // Oracle: declared CLI grammar, with required safety identifier.
    expect(parseVerifierArgs(["--expected-active-credential", "cred_key"])).toEqual({
      expectedActiveCredential: "cred_key",
    });
    expect(parseVerifierArgs(["--expected-active-credential=cred_key"])).toEqual({
      expectedActiveCredential: "cred_key",
    });
    expect(parseVerifierArgs(["--help"])).toEqual({ help: true });
  });
  test("rejects undeclared argument families before any IO", async () => {
    // Oracle: malformed argv never invokes injected IO, including help mixed with bad input.
    for (const args of [
      [],
      ["--typo"],
      ["stray"],
      ["--expected-active-credential"],
      ["--expected-active-credential="],
      ["--help", "--bad"],
      ["--help", "stray"],
      ["--expected-active-credential", "--help"],
      ["--expected-active-credential=x", "--expected-active-credential=y"],
    ]) {
      let reads = 0;
      const code = await runVerifier(args, {
        readAuth: async () => {
          reads++;
          return "{}";
        },
        output: () => {},
      });
      expect(code).toBe(2);
      expect(reads).toBe(0);
    }
  });
});
