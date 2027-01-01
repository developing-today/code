import { expect, test } from "bun:test";
import { Edge } from "../edge/src/edge.ts";
import { mailNotifications, mailPath, privateMailRoute } from "../edge/src/mail-notifications.ts";
import { clearJwksCache } from "../src/auth.ts";
import { signer } from "./support.ts";

const host = "pm.security.cab";
const origin = "https://" + host;
const id = "content/raw-blake3-256." + "a".repeat(64);
const viewer = "content/raw-blake3-256." + "b".repeat(64);
const ref = "content/raw-blake3-256." + "c".repeat(64);
const page = { viewer, items: [{ id, ref, at: 123, read: false }], next: null };
const token = "private-test-reader-credential-123456";
const owner = { via: "access-test", email: "owner@example.test", sub: "tenant-key" };
const post = (body: unknown, headers: Record<string, string> = {}, url = origin + mailPath) =>
  new Request(url, {
    method: "POST",
    headers: { origin, "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });

async function denied(response: Response | null) {
  expect(response?.status).toBe(404);
  expect(response?.headers.get("cache-control")).toContain("no-store");
  expect(await response?.text()).toBe("");
}

test("only the signed PM owner reaches the catalog, without browser credentials or a forwarded identity", async () => {
  clearJwksCache();
  const auth = await signer("mail-test-key");
  const issuer = {
    name: owner.via,
    source: "access",
    issuer: "https://access.example.test",
    audience: "pm-test",
    jwksUri: "https://access.example.test/keys",
  };
  const cfg = {
    owners: [owner.email],
    certNames: ["agent"],
    issuers: [issuer],
    androidFingerprints: [],
    repo: "example/test",
    queue: "test",
    androidPackage: "test",
  };
  const seen: Request[] = [];
  const edge = new Edge({
    kv: {
      async get(k) {
        return k === "cfg" ? cfg : undefined;
      },
      async put() {},
      async delete() {},
    },
    fetchImpl: (async (url: string) => {
      if (url !== issuer.jwksUri) throw Error("unexpected destination");
      return Response.json({ keys: [auth.jwk] });
    }) as unknown as typeof fetch,
    mailNotices: {
      token,
      service: {
        async fetch(request) {
          seen.push(request);
          return Response.json(page, { headers: { "set-cookie": "private=yes", "x-extra": "hidden" } });
        },
      },
    },
  });
  const claims = {
    iss: issuer.issuer,
    aud: issuer.audience,
    exp: Date.now() / 1000 + 120,
    email: owner.email,
    sub: owner.sub,
  };
  async function send(overrides: Record<string, unknown>) {
    const request = post(
      { op: "list" },
      {
        "cf-access-jwt-assertion": await auth.sign({ ...claims, ...overrides }),
        cookie: "unrelated=value",
        authorization: "Bearer ignored",
        "x-mail-issuer": "forged",
        "x-mail-subject": "forged",
        "x-pm-review-token": "forged",
      },
    );
    return privateMailRoute(request, host, () => edge.fetch(request));
  }
  const response = await send({});
  expect(response?.status).toBe(200);
  expect(response?.headers.get("cache-control")).toContain("no-store");
  expect(response?.headers.has("set-cookie")).toBe(false);
  expect(response?.headers.has("x-extra")).toBe(false);
  expect(await response?.json()).toEqual(page);
  const sent = seen[0];
  expect(sent.url).toBe("https://mail-review.internal/private/mail-notifications");
  expect(sent.method).toBe("POST");
  expect(sent.redirect).toBe("manual");
  expect(sent.headers.get("x-mail-subject")).toBe(owner.sub);
  expect(sent.headers.get("x-mail-issuer")).toBe(owner.via);
  expect(sent.headers.get("x-pm-review-token")).toBe(token);
  for (const key of ["origin", "cookie", "authorization", "cf-access-jwt-assertion", "x-mail-email"])
    expect(sent.headers.has(key)).toBe(false);
  expect(await sent.json()).toEqual({ op: "list" });
  for (const change of [
    { email: "outsider@example.test" },
    { email_verified: false },
    { sub: null },
    { sub: "invalid subject" },
    { email: null, common_name: "agent" },
    { exp: 1 },
  ])
    await denied(await send(change));
  await denied(await edge.fetch(post({ op: "list" })));
  expect(seen.length).toBe(1);
});

test("the private routes refuse bad requests and service failures without falling through", async () => {
  let attempts = 0;
  const fail = async (): Promise<Response> => {
    attempts++;
    throw Error("private downstream error");
  };
  for (const request of [
    new Request(origin + mailPath),
    post({}, { origin: "https://other.test" }),
    post({}, {}, origin + mailPath + "?q=1"),
    post({}, {}, "https://other.test" + mailPath),
    post({}, { "content-type": "text/plain" }),
    post({}, { "content-encoding": "gzip" }),
    post({}, {}, origin + "/private/mail-panel.js"),
  ])
    await denied(await privateMailRoute(request, host, fail));
  expect(attempts).toBe(0);
  await denied(await privateMailRoute(post({ op: "list" }), host, fail));
  expect(attempts).toBe(1);
  expect(await privateMailRoute(new Request(origin + "/console/"), host, fail)).toBeNull();
  const panel = await privateMailRoute(new Request(origin + "/private/mail-panel.js"), host, fail);
  expect(panel?.status).toBe(200);
  expect(panel?.headers.get("content-type")).toContain("javascript");
  expect(attempts).toBe(1);
});

test("the relay accepts only bounded notification commands and metadata responses", async () => {
  const commands: unknown[] = [];
  let result = Response.json(page);
  const service = {
    async fetch(request: Request) {
      commands.push(await request.json());
      return result;
    },
  };
  const call = (body: unknown) => mailNotifications(post(body), { token, service }, async () => owner);
  for (const body of [
    { op: "list", extra: true },
    { op: "list", before: id },
    { op: "list", viewer: "x".repeat(1025) },
    { op: "mail-file", id },
    { op: "mark", viewer, id, read: 1 },
    { op: "mark", id, read: true },
  ])
    await denied(await call(body));
  await denied(await mailNotifications(post({ op: "list" }), undefined, async () => owner));
  await denied(
    await mailNotifications(post({ op: "list" }), { token, service }, async () => ({ ...owner, via: "loopback" })),
  );
  expect(commands).toEqual([]);
  const more = { op: "list", viewer, before: id };
  const mark = { op: "mark", viewer, id, read: true };
  expect(await (await call(more)).json()).toEqual(page);
  result = Response.json({ id, read: true });
  expect(await (await call(mark)).json()).toEqual({ id, read: true });
  expect(commands).toEqual([more, mark]);
  for (result of [
    Response.redirect("https://other.test"),
    Response.json({ error: "private" }, { status: 403 }),
    new Response("not json"),
    Response.json({ ...page, email: owner.email }),
    Response.json({ ...page, items: [{ ...page.items[0], evidence: "private" }] }),
  ])
    await denied(await call({ op: "list" }));
});
