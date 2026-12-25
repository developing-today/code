import assert from "node:assert/strict";
import { test } from "node:test";
import { MemoryStore } from "../src/messages.js";
import { OWNER_COOKIE, seal } from "../src/oauth.js";
import { DEFAULT_CONSOLE_URL, route } from "../src/routes.js";

const TOKEN = "o".repeat(20) + "0123456789abcdefXYZ_-";
const GPT = "g".repeat(20) + "0123456789abcdefXYZ_-";
const env = { ACCESS_TOKEN: TOKEN, CHATGPT_TOKEN: GPT };
const ORIGIN = "https://bridge.example";
const REDIRECT = "https://claude.ai/api/mcp/auth_callback";
const MAX_OAUTH_BODY = 16 * 1024;

const b64u = (buf) => Buffer.from(buf).toString("base64url");
const VERIFIER = "v".repeat(30) + "-._~0123456789abcdef";
const CHALLENGE = b64u(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(VERIFIER)));

function harness(e = env) {
  const store = new MemoryStore(() => "2026-11-20T00:00:00.000Z");
  const call = (path, init) => route(new Request(ORIGIN + path, init), e, () => store);
  return { store, call };
}

const form = (data) => ({
  method: "POST",
  headers: { "content-type": "application/x-www-form-urlencoded", origin: ORIGIN },
  body: new URLSearchParams(data).toString(),
});

function watchedBody(chunks) {
  let pulled = 0;
  let cancelled = false;
  const body = new ReadableStream(
    {
      pull(controller) {
        if (pulled < chunks.length) controller.enqueue(chunks[pulled++]);
        else controller.close();
      },
      cancel() {
        cancelled = true;
      },
    },
    { highWaterMark: 0 },
  );
  return { body, get pulled() { return pulled; }, get cancelled() { return cancelled; } };
}

async function registerClient(call, extra = {}) {
  const res = await call("/register", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ client_name: "Claude", redirect_uris: [REDIRECT], ...extra }),
  });
  assert.equal(res.status, 201);
  return res.json();
}

const authorizeQuery = (clientId, extra = {}) =>
  "/authorize?" +
  new URLSearchParams({
    response_type: "code",
    client_id: clientId,
    redirect_uri: REDIRECT,
    code_challenge: CHALLENGE,
    code_challenge_method: "S256",
    state: "st-1",
    ...extra,
  });

const hiddenReq = (html) => html.match(/name="req" value="([^"]+)"/)[1].replace(/&amp;/g, "&");

/** Runs register -> authorize (with owner cookie or pasted secret) -> token. */
async function signIn(call, { secret, cookie } = {}) {
  const client = await registerClient(call, { token_endpoint_auth_method: "none" });
  const page = await call(authorizeQuery(client.client_id), cookie ? { headers: { cookie } } : undefined);
  assert.equal(page.status, 200);
  const req = hiddenReq(await page.text());
  const post = form({ req, action: "allow", ...(secret ? { secret } : {}) });
  if (cookie) post.headers.cookie = cookie;
  const approved = await call("/authorize", post);
  assert.equal(approved.status, 302);
  const back = new URL(approved.headers.get("location"));
  assert.equal(back.origin + back.pathname, REDIRECT);
  assert.equal(back.searchParams.get("state"), "st-1");
  assert.equal(back.searchParams.get("iss"), ORIGIN);
  const tok = await call(
    "/token",
    form({
      grant_type: "authorization_code",
      code: back.searchParams.get("code"),
      redirect_uri: REDIRECT,
      client_id: client.client_id,
      code_verifier: VERIFIER,
    }),
  );
  assert.equal(tok.status, 200);
  return { client, tokens: await tok.json(), approved };
}

const mcp = (call, path, accessToken, method, params) =>
  call(path, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      ...(accessToken ? { authorization: `Bearer ${accessToken}` } : {}),
    },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });

test("the bare address asks for OAuth and advertises its metadata", async () => {
  const { call } = harness();
  for (const path of ["/", "/mcp"]) {
    const res = await mcp(call, path, null, "initialize", {});
    assert.equal(res.status, 401, path);
    const suffix = path === "/mcp" ? "/mcp" : "";
    assert.equal(
      res.headers.get("www-authenticate"),
      `Bearer resource_metadata="${ORIGIN}/.well-known/oauth-protected-resource${suffix}"`,
    );
  }
  const prm = await (await call("/.well-known/oauth-protected-resource")).json();
  assert.equal(prm.resource, ORIGIN);
  assert.deepEqual(prm.authorization_servers, [ORIGIN]);
  assert.equal((await (await call("/.well-known/oauth-protected-resource/mcp")).json()).resource, `${ORIGIN}/mcp`);
  for (const p of ["/.well-known/oauth-authorization-server", "/.well-known/openid-configuration"]) {
    const as = await (await call(p)).json();
    assert.equal(as.issuer, ORIGIN);
    assert.equal(as.registration_endpoint, `${ORIGIN}/register`);
    assert.deepEqual(as.code_challenge_methods_supported, ["S256"]);
  }
  // No access token configured: nothing of this exists.
  const off = harness({});
  assert.equal((await off.call("/")).status, 404);
  assert.equal((await off.call("/.well-known/oauth-protected-resource")).status, 404);
  assert.equal((await off.call("/register", { method: "POST", body: "{}" })).status, 404);
});

test("registration rejects declared oversized bodies before reading their stream", async () => {
  const { call, store } = harness();
  const source = watchedBody([new Uint8Array([123])]);
  const res = await call("/register", {
    method: "POST",
    headers: { "content-type": "application/json", "content-length": String(MAX_OAUTH_BODY + 1) },
    body: source.body,
    duplex: "half",
  });
  assert.equal(res.status, 400);
  assert.equal((await res.json()).error_description, "request too large");
  assert.equal(source.pulled, 0, "Content-Length rejects before stream reads");
  assert.equal(source.cancelled, true, "the oversized source is cancelled");
  assert.equal(store.clients.size, 0, "no client is registered");
});

test("registration cancels chunked input as soon as streamed bytes exceed the limit", async () => {
  const { call, store } = harness();
  const source = watchedBody([
    new Uint8Array(MAX_OAUTH_BODY / 2),
    new Uint8Array(MAX_OAUTH_BODY / 2 + 1),
    new Uint8Array([123]),
  ]);
  const res = await call("/register", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: source.body,
    duplex: "half",
  });
  assert.equal(res.status, 400);
  assert.equal((await res.json()).error_description, "request too large");
  assert.equal(source.pulled, 2, "the body is rejected before reading another chunk");
  assert.equal(source.cancelled, true, "the oversized source is cancelled");
  assert.equal(store.clients.size, 0, "no client is registered");
});

test("registration applies its limit to encoded bytes in multibyte JSON", async () => {
  const { call, store } = harness();
  const body = JSON.stringify({ client_name: "é".repeat(8200), redirect_uris: [REDIRECT] });
  assert.ok(body.length < MAX_OAUTH_BODY, "UTF-16 code units fit under the old check");
  assert.ok(new TextEncoder().encode(body).byteLength > MAX_OAUTH_BODY, "UTF-8 bytes exceed the limit");
  const res = await call("/register", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body,
  });
  assert.equal(res.status, 400);
  assert.equal((await res.json()).error_description, "request too large");
  assert.equal(store.clients.size, 0, "no client is registered");
});

test("pasting the owner link approves, sets the owner cookie, and the token runs MCP on Claude's channel", async () => {
  const { call, store } = harness();
  const { tokens, approved } = await signIn(call, { secret: `https://bridge.security.cab/p/${TOKEN}?x=1` });
  assert.match(approved.headers.get("set-cookie"), new RegExp(`^${OWNER_COOKIE}=[^;]+; Path=/; .*Secure; HttpOnly; SameSite=Lax`));
  assert.equal(tokens.token_type, "Bearer");
  assert.ok(tokens.refresh_token);
  assert.doesNotMatch(JSON.stringify(tokens), new RegExp(TOKEN));

  for (const path of ["/", "/mcp"]) {
    const init = await mcp(call, path, tokens.access_token, "initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "t", version: "1" },
    });
    assert.equal(init.status, 200, path);
    assert.match((await init.json()).result.instructions, /Claude/);
  }
  const sent = await mcp(call, "/", tokens.access_token, "tools/call", {
    name: "send_message",
    arguments: { body: "hello over oauth" },
  });
  assert.equal(sent.status, 200);
  const { messages } = await store.list({ direction: "all" });
  assert.equal(messages.at(-1).body, "hello over oauth");
  assert.equal(messages.at(-1).channel, "claude");

  // Browser-based clients can read authenticated answers.
  assert.equal(sent.headers.get("access-control-allow-origin"), "*");
  // GET on the authorized address is the usual 405 (no server stream).
  assert.equal((await call("/", { headers: { authorization: `Bearer ${tokens.access_token}` } })).status, 405);
  // A forged or wrong-key token is refused.
  const bad = await mcp(call, "/", `${tokens.access_token}x`, "ping", {});
  assert.equal(bad.status, 401);
  assert.match(bad.headers.get("www-authenticate"), /error="invalid_token"/);
  const otherKey = harness({ ACCESS_TOKEN: `${TOKEN}rotated` });
  assert.equal((await mcp(otherKey.call, "/", tokens.access_token, "ping", {})).status, 401, "rotating the token revokes");
});

test("a browser that opened the owner link approves with one tap", async () => {
  const { call } = harness();
  // Since #14378 the owner link is a redirect to the console, not a
  // page — but opening it still sets the cookie this flow relies on.
  const page = await call(`/p/${TOKEN}`);
  assert.equal(page.status, 303);
  assert.equal(page.headers.get("location"), DEFAULT_CONSOLE_URL);
  const cookie = page.headers.get("set-cookie").split(";")[0];
  const firstPage = await call(authorizeQuery((await registerClient(call)).client_id), { headers: { cookie } });
  const html = await firstPage.text();
  assert.match(html, /signed in as the bridge's owner/);
  assert.doesNotMatch(html, /name="secret"/);
  assert.match(firstPage.headers.get("content-security-policy"), /form-action 'self' https:\/\/claude\.ai/);
  const { tokens } = await signIn(call, { cookie });
  assert.equal((await mcp(call, "/", tokens.access_token, "ping", {})).status, 200);
  // A cookie signed for another typ doesn't count.
  const fake = `${OWNER_COOKIE}=${await seal(env, { typ: "at", ch: "claude", exp: 9e9 })}`;
  const noTap = await (await call(authorizeQuery((await registerClient(call)).client_id), { headers: { cookie: fake } })).text();
  assert.match(noTap, /name="secret"/);
});

test("the ChatGPT token approves ChatGPT's channel only", async () => {
  const { call } = harness();
  const { tokens, approved } = await signIn(call, { secret: GPT });
  assert.equal(approved.headers.get("set-cookie"), null);
  const init = await mcp(call, "/", tokens.access_token, "initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "t", version: "1" },
  });
  assert.match((await init.json()).result.instructions, /ChatGPT/);
  // It still opens nothing but MCP.
  assert.equal((await call(`/p/${GPT}`)).status, 404);
});

test("refresh tokens rotate and stay bound to their client", async () => {
  const { call } = harness();
  const { client, tokens } = await signIn(call, { secret: TOKEN });
  const refreshed = await call("/token", form({ grant_type: "refresh_token", refresh_token: tokens.refresh_token, client_id: client.client_id }));
  assert.equal(refreshed.status, 200);
  const next = await refreshed.json();
  assert.equal((await mcp(call, "/", next.access_token, "ping", {})).status, 200);
  const other = await registerClient(call, { token_endpoint_auth_method: "none", client_name: "other" });
  const stolen = await call("/token", form({ grant_type: "refresh_token", refresh_token: tokens.refresh_token, client_id: other.client_id }));
  assert.equal(stolen.status, 400);
  assert.equal((await stolen.json()).error, "invalid_grant");
  // Rotation: the used refresh token is dead, and replaying it revokes
  // the whole family, the newest refresh token included.
  const replay = await call("/token", form({ grant_type: "refresh_token", refresh_token: tokens.refresh_token, client_id: client.client_id }));
  assert.match((await replay.json()).error_description, /already used/);
  const afterReplay = await call("/token", form({ grant_type: "refresh_token", refresh_token: next.refresh_token, client_id: client.client_id }));
  assert.equal(afterReplay.status, 400, "replay revokes the family");
  // An access token is not a refresh token.
  const swapped = await call("/token", form({ grant_type: "refresh_token", refresh_token: tokens.access_token, client_id: client.client_id }));
  assert.equal(swapped.status, 400);
});

test("approval refuses wrong secrets, foreign origins, bad PKCE and unregistered redirects", async () => {
  const { call } = harness();
  const client = await registerClient(call, { token_endpoint_auth_method: "none" });
  const req = hiddenReq(await (await call(authorizeQuery(client.client_id))).text());

  const wrong = await call("/authorize", form({ req, action: "allow", secret: "not-the-token" }));
  assert.equal(wrong.status, 401);
  assert.match(await wrong.text(), /isn&#39;t this bridge/);
  const noProof = await call("/authorize", form({ req, action: "allow" }));
  assert.equal(noProof.status, 401);

  const crossSite = form({ req, action: "allow", secret: TOKEN });
  crossSite.headers.origin = "https://evil.example";
  assert.equal((await call("/authorize", crossSite)).status, 403);

  const denied = await call("/authorize", form({ req, action: "deny" }));
  assert.equal(denied.status, 302);
  assert.equal(new URL(denied.headers.get("location")).searchParams.get("error"), "access_denied");

  // Redirect not registered: an error page, never a redirect.
  const elsewhere = await call(authorizeQuery(client.client_id, { redirect_uri: "https://evil.example/cb" }));
  assert.equal(elsewhere.status, 400);
  assert.equal(elsewhere.headers.get("location"), null);
  // A made-up client id.
  assert.equal((await call(authorizeQuery("forged.client"))).status, 400);
  // PKCE is required, S256 only.
  const plain = await call(authorizeQuery(client.client_id, { code_challenge_method: "plain" }));
  assert.equal(new URL(plain.headers.get("location")).searchParams.get("error"), "invalid_request");

  // Wrong verifier: the code is useless.
  const ok = await call("/authorize", form({ req, action: "allow", secret: TOKEN }));
  const code = new URL(ok.headers.get("location")).searchParams.get("code");
  const badVerifier = await call(
    "/token",
    form({ grant_type: "authorization_code", code, redirect_uri: REDIRECT, client_id: client.client_id, code_verifier: "w".repeat(50) }),
  );
  assert.equal((await badVerifier.json()).error, "invalid_grant");
  // Another client can't redeem it.
  const other = await registerClient(call, { token_endpoint_auth_method: "none", client_name: "other" });
  const theft = await call(
    "/token",
    form({ grant_type: "authorization_code", code, redirect_uri: REDIRECT, client_id: other.client_id, code_verifier: VERIFIER }),
  );
  assert.equal((await theft.json()).error, "invalid_grant");
  // Codes are single-use.
  const first = await call(
    "/token",
    form({ grant_type: "authorization_code", code, redirect_uri: REDIRECT, client_id: client.client_id, code_verifier: VERIFIER }),
  );
  assert.equal(first.status, 200);
  const second = await call(
    "/token",
    form({ grant_type: "authorization_code", code, redirect_uri: REDIRECT, client_id: client.client_id, code_verifier: VERIFIER }),
  );
  assert.match((await second.json()).error_description, /already used/);

  // Registration only takes https (or localhost) redirects.
  const http = await call("/register", {
    method: "POST",
    body: JSON.stringify({ redirect_uris: ["http://evil.example/cb"] }),
  });
  assert.equal(http.status, 400);
});

test("confidential clients must present their secret", async () => {
  const { call } = harness();
  const client = await registerClient(call); // no method given: client_secret_post, basic accepted too
  assert.equal(client.token_endpoint_auth_method, "client_secret_post");
  assert.ok(client.client_secret);
  const twin = await registerClient(call);
  assert.notEqual(twin.client_id, client.client_id, "identical metadata still gets its own client");
  assert.notEqual(twin.client_secret, client.client_secret);
  const newCode = async () => {
    const req = hiddenReq(await (await call(authorizeQuery(client.client_id))).text());
    const ok = await call("/authorize", form({ req, action: "allow", secret: TOKEN }));
    return new URL(ok.headers.get("location")).searchParams.get("code");
  };
  const body = { grant_type: "authorization_code", code: await newCode(), redirect_uri: REDIRECT, code_verifier: VERIFIER };
  const noSecret = await call("/token", form({ ...body, client_id: client.client_id }));
  assert.equal(noSecret.status, 401);
  const basic = Buffer.from(`${encodeURIComponent(client.client_id)}:${encodeURIComponent(client.client_secret)}`).toString("base64");
  const withBasic = await call("/token", { ...form(body), headers: { ...form(body).headers, authorization: `Basic ${basic}` } });
  assert.equal(withBasic.status, 200);
  const withPost = await call(
    "/token",
    form({ ...body, code: await newCode(), client_id: client.client_id, client_secret: client.client_secret }),
  );
  assert.equal(withPost.status, 200);
});

test("client ids are short, stored, and sign-ins leave a secret-free trail for the owner", async () => {
  const { call } = harness();
  const { client, tokens } = await signIn(call, { secret: `${ORIGIN}/p/${TOKEN}` });
  assert.match(client.client_id, /^mbc_[A-Za-z0-9_-]{22}$/);
  assert.ok(tokens.access_token.length < 200, "tokens stay compact");
  // A made-up or old-style (signed blob) client id is unknown.
  for (const id of ["mbc_" + "A".repeat(22), "eyJ0eXAiOiJjbGllbnQifQ.abc"]) {
    const page = await call(authorizeQuery(id));
    assert.equal(page.status, 400);
    assert.match(await page.text(), /unknown app/);
  }
  const res = await call(`/api/${TOKEN}/oauth-events`);
  assert.equal(res.status, 200);
  const { events } = await res.json();
  const kinds = events.map((e) => e.kind);
  for (const k of ["registered", "approval_shown", "approved", "token_issued", "authorize_refused"]) assert.ok(kinds.includes(k), k);
  const reg = events.find((e) => e.kind === "registered");
  assert.equal(reg.method, "none");
  assert.deepEqual(reg.redirects, [REDIRECT]);
  const dump = JSON.stringify(events);
  for (const secret of [TOKEN, client.client_id, tokens.access_token, tokens.refresh_token]) assert.ok(!dump.includes(secret));
  // Only the owner sees it.
  assert.equal((await call(`/api/${GPT}/oauth-events`)).status, 404);
});

test("a full registry makes room from stale never-used registrations, never from used clients", async () => {
  const { call, store } = harness();
  const register = () => call("/register", { method: "POST", body: JSON.stringify({ redirect_uris: [REDIRECT] }) });
  const now = Math.floor(Date.now() / 1000);
  const id = (i) => `mbc_${String(i).padStart(22, "0")}`;
  const meta = { r: [REDIRECT], m: "none", n: "" };
  // 500 fresh registrations (inside the grace period): a flood can't evict them yet.
  for (let i = 0; i < 500; i++) await store.oauthClientAdd(id(i), meta, now - 60);
  assert.equal((await register()).status, 429);
  // Once they are past the grace period, the oldest one makes room.
  store.clients.clear();
  for (let i = 0; i < 500; i++) await store.oauthClientAdd(id(i), meta, now - 700 - (500 - i));
  assert.equal((await register()).status, 201);
  assert.equal(store.clients.size, 500);
  assert.equal(await store.oauthClientGet(id(0)), null, "the oldest never-used one went");
  // Used clients are never evicted, and outlive a refresh token's idle year.
  store.clients.clear();
  for (let i = 0; i < 500; i++) {
    await store.oauthClientAdd(id(i), meta, now - 900);
    store.clients.get(id(i)).used = now - 300 * 86400;
  }
  assert.equal((await register()).status, 429);
  assert.equal(store.clients.size, 500);
  store.clients.get(id(7)).used = now - 367 * 86400;
  assert.equal((await register()).status, 201);
  assert.equal(await store.oauthClientGet(id(7)), null, "a client idle past every refresh token goes");
});

test("one address can't flood registrations, and others still register", async () => {
  const { call } = harness();
  const from = (ip) =>
    call("/register", {
      method: "POST",
      headers: { "content-type": "application/json", "cf-connecting-ip": ip },
      body: JSON.stringify({ redirect_uris: [REDIRECT] }),
    });
  for (let i = 0; i < 10; i++) assert.equal((await from("203.0.113.9")).status, 201);
  const flooded = await from("203.0.113.9");
  assert.equal(flooded.status, 429);
  assert.match((await flooded.json()).error_description, /this address/);
  assert.equal((await from("198.51.100.4")).status, 201, "another source still onboards");
});

test("the approval form works when the browser sends Origin: null", async () => {
  const { call } = harness();
  const client = await registerClient(call, { token_endpoint_auth_method: "none" });
  const page = await call(authorizeQuery(client.client_id));
  assert.equal(page.headers.get("referrer-policy"), "same-origin");
  const req = hiddenReq(await page.text());
  const post = (headers) =>
    call("/authorize", { ...form({ req, action: "allow", secret: TOKEN }), headers: { "content-type": "application/x-www-form-urlencoded", ...headers } });
  assert.equal((await post({ origin: "null", "sec-fetch-site": "same-origin" })).status, 302);
  assert.equal((await post({ "sec-fetch-site": "same-origin" })).status, 302);
  assert.equal((await post({ origin: "null" })).status, 403);
  assert.equal((await post({ origin: "null", "sec-fetch-site": "cross-site" })).status, 403);
  assert.equal((await post({ origin: "https://evil.example", "sec-fetch-site": "same-origin" })).status, 403);
});

test("rotating the ChatGPT token revokes ChatGPT grants, not Claude's", async () => {
  const { call, store } = harness();
  const gpt = await signIn(call, { secret: GPT });
  const claude = await signIn(call, { secret: TOKEN });
  const rotated = { ...env, CHATGPT_TOKEN: "h".repeat(20) + "0123456789abcdefXYZ_-" };
  const call2 = (path, init) => route(new Request(ORIGIN + path, init), rotated, () => store);
  assert.equal((await mcp(call2, "/", gpt.tokens.access_token, "ping")).status, 401);
  const refresh = await call2("/token", form({ grant_type: "refresh_token", refresh_token: gpt.tokens.refresh_token, client_id: gpt.client.client_id }));
  assert.equal(refresh.status, 400);
  assert.equal((await mcp(call2, "/", claude.tokens.access_token, "ping")).status, 200);
  // Unset entirely: ChatGPT grants stop too.
  const { CHATGPT_TOKEN, ...none } = env;
  const call3 = (path, init) => route(new Request(ORIGIN + path, init), none, () => store);
  assert.equal((await mcp(call3, "/", gpt.tokens.access_token, "ping")).status, 401);
});

test("a failed token request doesn't mark a client used", async () => {
  const { call, store } = harness();
  const client = await registerClient(call);
  const bad = await call("/token", form({ grant_type: "refresh_token", refresh_token: "x", client_id: client.client_id }));
  assert.equal(bad.status, 401);
  assert.equal(store.clients.get(client.client_id).used, null);
  const { client: used } = await signIn(call, { secret: TOKEN });
  assert.notEqual(store.clients.get(used.client_id).used, null);
});
