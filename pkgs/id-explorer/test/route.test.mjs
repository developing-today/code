import { test } from "node:test";
import assert from "node:assert/strict";
import { starterResponse, linkStarter } from "../src/starter.ts";

test("flight simulation, historical recorder and offline download keep separate policies",async()=>{
  const get=path=>starterResponse(new Request("https://example.org/try/"+path),{fetch:()=>new Response("ok")});
  const policy=res=>res.headers.get("content-security-policy");
  assert.match(policy(await get("flight/")),/worker-src 'self'/);
  assert.match(policy(await get("flight/recordings/")),/frame-ancestors 'self'/);
  assert.equal((await get("flight/thread.mjs")).headers.get("content-type"),"text/javascript");
  const offline=await get("flight.download");
  assert.equal(offline.headers.get("content-disposition"),'attachment; filename="ID-Flight.html"');
  assert.equal(offline.headers.get("content-type"),"application/octet-stream");
});

// Oracle: the Worker-to-assets contract, including no credential forwarding.
test("only a read of the bare asset path reaches the asset binding", async () => {
  const calls = [];
  const binding = { fetch(req) { calls.push(req); return new Response("ok"); } };
  for (const method of ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]) {
    const response = await starterResponse(new Request("https://example.org/try/app.mjs?q=x", {
      method, headers: { authorization: "ignored", cookie: "ignored" },
    }), binding);
    if (method === "GET" || method === "HEAD") {
      const req = calls.pop();
      assert.equal(req.url, "https://example.org/try/app.mjs");
      assert.equal(req.method, method);
      assert.deepEqual([...req.headers], []);
      assert.match(response.headers.get("cache-control"), /no-store/);
      assert.match(response.headers.get("content-security-policy"), /form-action 'none'/);
    } else assert.equal(response.status, 405);
    assert.equal(calls.length, 0);
  }
});
test("canonical folders resolve relative links and leave other routes alone", async () => {
  for (const path of ["/try", "/try/flight", "/try/peers", "/try/graph", "/try/store"]) {
    const url = "https://example.org" + path;
    assert.equal((await starterResponse(new Request(url))).headers.get("location"), url + "/");
  }
  const html = new Response("", { headers: { "Content-Type": "text/html" } });
  for (const path of ["/files", "/ws/tags", "/apps/graph"]) {
    assert.equal(linkStarter(new Request("https://example.org" + path), html), html);
  }
});

test("oracle: one starter link in each hosted navigation, including phone and no-JS", t => {
  const links = [];
  class Rewriter {
    on(selector, handler) {
      handler.element({ prepend(value, options) {
        assert.equal(options.html, true);
        assert.match(value, /href="\/try\/"/);
        assert.ok(value.includes('href="/try/store/"'));
        links.push(selector);
      } });
      return this;
    }
    transform(response) { return response; }
  }
  const old = globalThis.HTMLRewriter;
  t.after(() => { globalThis.HTMLRewriter = old; });
  globalThis.HTMLRewriter = Rewriter;
  const html = new Response("", { headers: { "content-type": "text/html; charset=UTF-8" } });
  linkStarter(new Request("https://example.org/"), html);
  assert.deepEqual(links, ["nav#apps-launcher", "nav#mobile-page-nav", "nav#zero-js-nav"]);
});

test("offline edition downloads as HTML without executing in the workspace", async () => {
  const res = await starterResponse(new Request("https://example.org/try/everyday.download"),
    { fetch: () => new Response("example") });
  assert.equal(res.headers.get("content-disposition"), 'attachment; filename="ID-Everyday.html"');
  assert.equal(res.headers.get("content-type"), "application/octet-stream");
});

test("oracle: store links retain the alias and embedded apps are restricted to this origin", async () => {
  const base = "https://example.org/try/store";
  const url = new URL(base);
  url.searchParams.set("alias","Chess / 棋");
  const canonical = await starterResponse(new Request(url));
  assert.equal(canonical.headers.get("location"),base + "/" + url.search);
  for (const path of ["/try/store/","/try/graph/","/try/flight/","/try/live/races/","/try/peers/","/try/tables/","/try/"]) {
    const response = await starterResponse(new Request(new URL(path,base)),{fetch:()=>new Response("app")});
    const csp = response.headers.get("content-security-policy");
    assert.match(csp,path === "/try/store/" ? /frame-ancestors 'none'/ : /frame-ancestors 'self'/);
  }
});

test("trusted race HTML embeds same-origin without broadening the sandbox", async () => {
  const get = path => starterResponse(new Request("https://example.org" + path), {
    fetch: () => new Response("race", { headers: { "content-type": "text/html" } }),
  });
  for (const game of ["summit-circuit", "windward", "powder-gates", "skyline-roll"]) {
    for (const path of ["/try/live/races/", "/try/live/races/index.html"]) {
      const response = await get(`${path}?game=${game}`);
      const csp = response.headers.get("content-security-policy").split("; ");
      assert.ok(csp.includes("frame-ancestors 'self'"), `${path} ${game}: ${csp}`);
      assert.ok(csp.includes("frame-src 'none'"));
      assert.ok(csp.includes("connect-src 'self'"));
      assert.equal(response.headers.get("cache-control"), "private, no-store");
    }
  }
  for (const path of ["/try/store/", "/try/live/races/race.mjs", "/try/live/races/other.html"]) {
    const csp = (await get(path)).headers.get("content-security-policy").split("; ");
    assert.ok(csp.includes("frame-ancestors 'none'"), path);
  }
});

test("Table Workshop is sent as an attachment only",async()=>{
  const response = await starterResponse(new Request("https://example.org/try/tables.download"),
    {fetch:()=>new Response("tables")});
  assert.equal(response.headers.get("content-disposition"), 'attachment; filename="ID-Tables.html"');
  assert.equal(response.headers.get("content-type"),"application/octet-stream");
});

test("oracle: Midway is a downloadable HTML file, never a same-origin executable",async()=>{
  const res = await starterResponse(new Request("https://example.org/try/midway.download"),
    {fetch:()=>new Response("arcade")});
  assert.equal(res.headers.get("content-disposition"), 'attachment; filename="ID-Midway.html"');
  assert.equal(res.headers.get("content-type"),"application/octet-stream");
});

test("oracle: /try/system/ routes canonicalize trailing slashes, allow same-origin cabinet framing, and rewrite SPA routes to /try/system/index.html", async () => {
  for (const path of ["/try/system", "/try/system/wasm4", "/try/system/wasm4/cart/beacon"]) {
    const url = "https://example.org" + path;
    const redirect = await starterResponse(new Request(url), { fetch: () => new Response("unused") });
    assert.equal(redirect.status, 308);
    assert.equal(redirect.headers.get("location"), url + "/");
  }

  const fetched = [];
  const binding = {
    fetch(req) {
      fetched.push(new URL(req.url).pathname);
      return new Response("<!doctype html>", { headers: { "content-type": "text/html" } });
    },
  };
  for (const route of ["/try/system/wasm4/", "/try/system/chip8/cart/1dcell/?sha256=b0603161&return=super&cabinet=1"]) {
    const res = await starterResponse(new Request("https://example.org" + route), binding);
    assert.equal(fetched.pop(), "/try/system/index.html");
    const csp = res.headers.get("content-security-policy");
    assert.match(csp, /frame-ancestors 'self'/);
    assert.match(csp, /script-src 'self' 'wasm-unsafe-eval'/);
    assert.match(csp, /style-src 'self'/);
  }

  const mjsRes = await starterResponse(new Request("https://example.org/try/system/system.mjs"), {
    fetch(req) {
      fetched.push(new URL(req.url).pathname);
      return new Response("export {};");
    },
  });
  assert.equal(fetched.pop(), "/try/system/system.mjs");
  assert.equal(mjsRes.headers.get("content-type"), "text/javascript");
});

test("a hosted root with a peer target has no automatic public activity shortcut", t=>{
  const old=globalThis.HTMLRewriter, links=[];
  t.after(()=>{globalThis.HTMLRewriter=old;});
  globalThis.HTMLRewriter=class {
    on(selector,handler) { handler.element({prepend:text=>links.push(text)}); return this; }
    transform(response){return response;}
  };
  linkStarter(new Request("https://example.org/?peer=alice&offline=&draft=secret"),
    new Response("",{headers:{"content-type":"text/html"}}));
  assert.equal(links.length,3);
  for (const html of links) {
    assert.doesNotMatch(html,/activity|secret/i);
    assert.match(html,/peer=alice&amp;offline=/);
  }
});

test("oracle: cartridge HTML and recovery archive download without executing or being rewritten", async () => {
  for (const [path, name, type] of [
    ["cartridges.download", "ID-Cartridges.html", "application/octet-stream"],
    ["offline-recovery-v1.zip", "ID-offline-recovery-v1.zip", "application/zip"],
  ]) {
    const request = new Request("https://example.org/try/" + path);
    const res = await starterResponse(request, {
      fetch: () => new Response("same bytes", { headers: { "content-type": "text/html" } }),
    });
    assert.equal(res.headers.get("content-disposition"), 'attachment; filename="' + name + '"');
    assert.equal(res.headers.get("content-type"), type);
    assert.equal(await res.text(), "same bytes");
    const missing = await starterResponse(request, { fetch: () => new Response(null, { status: 404 }) });
    assert.equal(missing.headers.has("content-disposition"), false);
  }
});
