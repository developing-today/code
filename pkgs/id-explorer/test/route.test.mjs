import { test } from "node:test";
import assert from "node:assert/strict";
import { starterResponse, linkStarter } from "../src/starter.ts";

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
  for (const path of ["/try", "/try/flight", "/try/peers"]) {
    const url = "https://example.org" + path;
    assert.equal((await starterResponse(new Request(url))).headers.get("location"), url + "/");
  }
  const html = new Response("", { headers: { "Content-Type": "text/html" } });
  for (const path of ["/files", "/ws/tags", "/apps/graph"]) {
    assert.equal(linkStarter(new Request("https://example.org" + path), html), html);
  }
});
