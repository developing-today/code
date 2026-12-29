import { describe, expect, test } from "bun:test";
import { fetchOpenCodeProviderQuota, shouldRunOpenDesignRenewal } from "./opencode-provider-quota.ts";

describe("OpenDesign renewal fallback policy", () => {
  test("renews the managed credential only when the server quota answer is unavailable", () => {
    // Oracle: a server answer makes the server credential authoritative; only
    // a missing server route/auth/credential permits the compatibility keeper.
    expect(shouldRunOpenDesignRenewal(null)).toBe(true);
    expect(
      shouldRunOpenDesignRenewal({
        providerId: "opendesign",
        providerName: "Open Design",
        ok: true,
        configured: true,
        usage: { windows: {} },
        fetchedAt: 1,
      }),
    ).toBe(false);
  });
});

describe("fetchOpenCodeProviderQuota", () => {
  test("uses server auth and returns only the provider quota answer", async () => {
    // Oracle: the authenticated request targets the provider-only route,
    // and the returned payload equals the server's quota-only response.
    let request: Request | undefined;
    const answer = {
      data: {
        providerId: "opendesign",
        providerName: "Open Design",
        ok: true,
        configured: true,
        usage: { windows: { "5h": { usedPercent: 25 } } },
        fetchedAt: 1_800_000_000_000,
      },
    };
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420/",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async (input, init) => {
        request = new Request(input, init);
        return Response.json(answer);
      }) as typeof fetch,
    });

    expect(request?.url).toBe("http://127.0.0.1:13420/api/experimental/credential/provider/opendesign/quota");
    expect(request?.headers.get("authorization")).toBe(
      `Basic ${Buffer.from("opencode:fixture-password").toString("base64")}`,
    );
    expect(result).toEqual(answer.data);
    expect(JSON.stringify(result)).not.toContain("fixture-password");
  });

  test("keeps an unbound server route authoritative instead of using the managed store", async () => {
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async () => new Response(null, { status: 404 })) as unknown as typeof fetch,
    });
    // Oracle: an HTTP response, even 404 for an unbound server credential,
    // is authoritative; the managed-store fallback is reserved for a
    // transport failure.
    expect(result).toMatchObject({
      providerId: "opendesign",
      ok: false,
      configured: true,
      usage: null,
      error: "OpenCode provider quota returned HTTP 404",
    });
    expect(shouldRunOpenDesignRenewal(result)).toBe(false);
  });

  test("falls back only when the server request fails at the transport layer", async () => {
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async () => {
        throw new TypeError("connection refused");
      }) as unknown as typeof fetch,
    });
    expect(result).toBeNull();
    expect(shouldRunOpenDesignRenewal(result)).toBe(true);
  });

  test("keeps malformed server answers authoritative as errors", async () => {
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async () => Response.json({ data: { providerId: "other" } })) as unknown as typeof fetch,
    });
    expect(result).toMatchObject({
      providerId: "opendesign",
      ok: false,
      configured: true,
      usage: null,
      error: "OpenCode provider quota returned an invalid response",
    });
    expect(shouldRunOpenDesignRenewal(result)).toBe(false);
  });

  test("accepts the deployed schema's nullable error field", async () => {
    // Oracle: GET /openapi.json declares `error: string | null` for the
    // provider quota payload; a null error is a valid quota answer, not a
    // malformed response, so the gatherer must adopt it instead of falling
    // back to the managed-store read.
    const answer = {
      data: {
        providerId: "opendesign",
        providerName: "Open Design",
        ok: true,
        configured: true,
        usage: { windows: {} },
        fetchedAt: 1,
        error: null,
      },
    };
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async () => Response.json(answer)) as unknown as typeof fetch,
    });
    const { error: _error, ...expected } = answer.data;
    expect(result).toEqual(expected);
    expect(result?.error).toBeUndefined();
  });

  test("rejects malformed or mismatched provider responses", async () => {
    const result = await fetchOpenCodeProviderQuota({
      baseUrl: "http://127.0.0.1:13420",
      auth: { username: "opencode", password: "fixture-password" },
      providerId: "opendesign",
      fetchImpl: (async () =>
        Response.json({
          data: {
            providerId: "other",
            providerName: "Other",
            ok: true,
            configured: true,
            usage: null,
            fetchedAt: 1,
          },
        })) as unknown as typeof fetch,
    });
    expect(result).toMatchObject({
      providerId: "opendesign",
      ok: false,
      configured: true,
      usage: null,
      error: "OpenCode provider quota returned an invalid response",
    });
  });
});
