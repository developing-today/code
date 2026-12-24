// Oracle: a recording GitHub stand-in and a fixed clock; no real credentials/network.
import { describe, expect, test } from "bun:test";
import { generateKeyPairSync } from "node:crypto";
import { githubAppInstallationToken } from "../edge/src/github-app-auth.ts";

const pem = () =>
  generateKeyPairSync("rsa", { modulusLength: 2048 }).privateKey.export({ type: "pkcs8", format: "pem" }).toString();
const key = pem();
function harness() {
  let time = Date.parse("2026-12-11T00:00:00Z");
  let calls = 0;
  let failure = false;
  let body: unknown;
  const fetchImpl = (async () => {
    calls++;
    await Promise.resolve();
    return new Response(
      JSON.stringify(
        body === undefined ? { token: `token-${calls}`, expires_at: new Date(time + 3600_000).toISOString() } : body,
      ),
      { status: failure ? 403 : 201 },
    );
  }) as unknown as typeof fetch;
  return {
    token: (privateKey = key, appId = "123") =>
      githubAppInstallationToken(appId, privateKey, "456", fetchImpl, () => time),
    calls: () => calls,
    advance: (ms: number) => {
      time += ms;
    },
    fail: () => {
      failure = true;
    },
    reply: (value: unknown) => {
      body = value;
    },
  };
}

describe("GitHub App token cache invariants", () => {
  test("separate clients do not reuse each other's credentials", async () => {
    const a = harness();
    const b = harness();
    await a.token();
    await b.token();
    expect(a.calls()).toBe(1);
    expect(b.calls()).toBe(1);
  });

  test("changing the key cannot reuse a token minted with the previous key", async () => {
    const h = harness();
    await h.token();
    await expect(h.token("invalid rotated key")).rejects.toThrow();
    expect(h.calls()).toBe(1);
  });

  test("concurrent requests coalesce and refresh at exactly the one-minute margin", async () => {
    const h = harness();
    expect(await Promise.all(Array.from({ length: 8 }, () => h.token()))).toEqual(Array(8).fill("token-1"));
    expect(h.calls()).toBe(1);
    h.advance(3539_999);
    expect(await h.token()).toBe("token-1");
    expect(h.calls()).toBe(1);
    h.advance(1);
    expect(await h.token()).toBe("token-2");
    expect(h.calls()).toBe(2);
  });

  test("expired credentials are not returned after a failed refresh", async () => {
    const h = harness();
    await h.token();
    h.advance(3600_000);
    h.fail();
    await expect(h.token()).rejects.toThrow("github_app_token_failed_403");
    await expect(h.token()).rejects.toThrow("github_app_token_failed_403");
    expect(h.calls()).toBe(3);
  });

  test("all malformed response shapes are rejected and never cached", async () => {
    const h = harness();
    for (const value of [
      null,
      [],
      {},
      { token: 12 },
      { token: "" },
      { token: "x", expires_at: "wrong" },
      { token: "x", expires_at: "2026-12-11T00:01:00Z" },
    ]) {
      h.reply(value);
      await expect(h.token()).rejects.toThrow("github_app_token_response_invalid");
    }
    expect(h.calls()).toBe(7);
  });

  test("invalid App IDs are rejected before token minting", async () => {
    const h = harness();
    await expect(h.token(key, "0")).rejects.toThrow("github_app_id_invalid");
    expect(h.calls()).toBe(0);
  });
});
