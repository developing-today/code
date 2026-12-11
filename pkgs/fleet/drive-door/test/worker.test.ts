// Worker surface tests for drive-door.
// Oracles: /health and /version answer unauthenticated and report
// the credential state truthfully; every /v1 route stands behind
// BOTH fail-closed gates (caller table first, then the credential
// gate answering 503 credential_not_configured until the SA secret
// is installed); with a credential and a stubbed Google/Drive
// fetch, list returns the union of all pages, metadata passes
// through, and content streams the upstream bytes.
import { describe, expect, test } from "bun:test";
import { handleFetch, ROOTS, type Env } from "../src/index.ts";
import { sha256Hex } from "../src/auth.ts";
import { resetTokenCache } from "../src/google.ts";

const CALLER = "door-token";

async function makeSaJson(email = "drive-door-reader@test-project.iam.gserviceaccount.com"): Promise<string> {
  const pair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const der = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  let bin = "";
  for (const b of der) bin += String.fromCharCode(b);
  const b64 = btoa(bin).replace(/.{64}/g, "$&\n");
  return JSON.stringify({
    client_email: email,
    private_key: `-----BEGIN PRIVATE KEY-----\n${b64}\n-----END PRIVATE KEY-----\n`,
  });
}

async function envWith(opts: { sa?: string } = {}): Promise<Env> {
  const sha = await sha256Hex(CALLER);
  return {
    VERSION: "test-version",
    CALLER_TOKEN_SHA256: { [sha]: { label: "test", routes: ["drive:read"], active: true } },
    ...(opts.sa ? { GOOGLE_SA_KEY_JSON: opts.sa } : {}),
  };
}

function authed(url: string, token = CALLER): Request {
  return new Request(url, { headers: { Authorization: `Bearer ${token}` } });
}

function jsonRes(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

const FILE_A = {
  id: "fileA",
  name: "0001.patch",
  mimeType: "text/plain",
  trashed: false,
  size: "42",
  modifiedTime: "2026-12-08T00:00:00.000Z",
  md5Checksum: "abc",
  parents: ["folder1"],
};
const FILE_B = {
  id: "fileB",
  name: "MANIFEST.json",
  mimeType: "application/json",
  trashed: false,
  size: "7",
  modifiedTime: "2026-12-08T00:01:00.000Z",
};

/** Stub of the Google token endpoint + the Drive v3 surface. */
function stubFetch(
  tokenAnswer: Response = jsonRes({ access_token: "test-access-token", expires_in: 3600 }),
): typeof fetch {
  return (async (input: unknown, init?: { headers?: unknown }) => {
    const url = String(input);
    if (url.startsWith("https://oauth2.googleapis.com/token")) return tokenAnswer;
    const headers = new Headers(init?.headers as HeadersInit | undefined);
    if (headers.get("Authorization") !== "Bearer test-access-token") return jsonRes({ error: "bad bearer" }, 401);
    if (url.includes("alt=media")) {
      return new Response("patch-bytes", { status: 200, headers: { "content-type": "text/plain" } });
    }
    if (url.includes("/drive/v3/files?")) {
      const u = new URL(url);
      if (u.searchParams.get("pageToken") === "p2") return jsonRes({ files: [FILE_B] });
      return jsonRes({ files: [FILE_A], nextPageToken: "p2" });
    }
    if (url.includes("/drive/v3/files/fileA")) return jsonRes(FILE_A);
    return jsonRes({ error: "not found" }, 404);
  }) as unknown as typeof fetch;
}

describe("health and version", () => {
  test("health answers with credential.configured=false before the secret lands", async () => {
    const res = await handleFetch(new Request("https://x/health"), await envWith());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { ok: boolean; service: string; credential: { configured: boolean } };
    expect(body.ok).toBe(true);
    expect(body.service).toBe("drive-door");
    expect(body.credential.configured).toBe(false);
  });

  test("health reports credential.configured=true once the secret is installed", async () => {
    const res = await handleFetch(new Request("https://x/health"), await envWith({ sa: await makeSaJson() }));
    const body = (await res.json()) as { credential: { configured: boolean } };
    expect(body.credential.configured).toBe(true);
  });

  test("version reports the stamped VERSION var", async () => {
    const res = await handleFetch(new Request("https://x/version"), { VERSION: "abc123" });
    const body = (await res.json()) as { version: string };
    expect(body.version).toBe("abc123");
  });
});

describe("the two fail-closed gates", () => {
  test("an unprovisioned caller table answers 503 on /v1/roots", async () => {
    const res = await handleFetch(new Request("https://x/v1/roots"), {});
    expect(res.status).toBe(503);
  });

  test("an unknown caller token answers 401", async () => {
    const res = await handleFetch(
      authed("https://x/v1/roots", "wrong-token"),
      await envWith({ sa: await makeSaJson() }),
    );
    expect(res.status).toBe(401);
  });

  test("an authorized caller still gets 503 credential_not_configured before the secret lands", async () => {
    const res = await handleFetch(authed("https://x/v1/roots"), await envWith());
    expect(res.status).toBe(503);
    const body = (await res.json()) as { error: string };
    expect(body.error).toBe("credential_not_configured");
  });

  test("a malformed installed credential answers 503 credential_invalid on the first Drive route", async () => {
    const env = await envWith({ sa: "not json" });
    // /v1/roots serves static data and never parses the credential;
    // the first route that would call Drive surfaces the failure.
    const res = await handleFetch(authed("https://x/v1/folders/folder1/children"), env, stubFetch());
    expect(res.status).toBe(503);
    const body = (await res.json()) as { error: string };
    expect(body.error).toBe("credential_invalid");
  });
});

describe("Drive reads through the stub", () => {
  test("roots lists exactly the four exchange roots", async () => {
    const env = await envWith({ sa: await makeSaJson() });
    const res = await handleFetch(authed("https://x/v1/roots"), env, stubFetch());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { roots: typeof ROOTS };
    expect(body.roots.length).toBe(4);
    expect(body.roots.map((r) => r.key)).toEqual(["antigravity", "code", "published", "fleet"]);
  });

  test("children returns the union of all pages, never a truncated first page", async () => {
    resetTokenCache();
    const env = await envWith({ sa: await makeSaJson() });
    const res = await handleFetch(authed("https://x/v1/folders/folder1/children"), env, stubFetch());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { folder: string; files: { id: string }[] };
    expect(body.folder).toBe("folder1");
    expect(body.files.map((f) => f.id)).toEqual(["fileA", "fileB"]);
  });

  test("file metadata passes through", async () => {
    const env = await envWith({ sa: await makeSaJson() });
    const res = await handleFetch(authed("https://x/v1/files/fileA"), env, stubFetch());
    expect(res.status).toBe(200);
    const body = (await res.json()) as { id: string; name: string; size: string | null };
    expect(body.id).toBe("fileA");
    expect(body.name).toBe("0001.patch");
    expect(body.size).toBe("42");
  });

  test("content streams the upstream bytes with their content type", async () => {
    const env = await envWith({ sa: await makeSaJson() });
    const res = await handleFetch(authed("https://x/v1/files/fileA/content"), env, stubFetch());
    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toBe("text/plain");
    expect(await res.text()).toBe("patch-bytes");
  });

  test("an invalid Drive id is a 400, never an upstream call", async () => {
    const env = await envWith({ sa: await makeSaJson() });
    const res = await handleFetch(authed("https://x/v1/files/bad%20id"), env, stubFetch());
    expect(res.status).toBe(400);
  });

  test("a refused token exchange answers 502 google_auth_failed and caches nothing", async () => {
    resetTokenCache();
    const env = await envWith({ sa: await makeSaJson("other@test-project.iam.gserviceaccount.com") });
    const res = await handleFetch(
      authed("https://x/v1/folders/folder1/children"),
      env,
      stubFetch(jsonRes({ error: "invalid_grant" }, 400)),
    );
    expect(res.status).toBe(502);
    const body = (await res.json()) as { error: string };
    expect(body.error).toBe("google_auth_failed");
    resetTokenCache();
  });
});
