import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";
import { miniflareBrowserArgs } from "./miniflare-browser.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

test("browser trust is scoped to the HTTPS loopback fixture", async () => {
  for (const endpoint of ["http://127.0.0.1:1234", "https://127.0.0.1", "https://example.invalid:1234"]) {
    await assert.rejects(miniflareBrowserArgs(endpoint), /HTTPS loopback/);
  }
  const options = {
    host: "127.0.0.1", port: 0, https: true, cf: {},
    workers: [{ script: "addEventListener('fetch', event => event.respondWith(new Response('ok')))" }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  try {
    const endpoint = await mf.ready;
    const args = await miniflareBrowserArgs(endpoint);
    assert.equal(args.length, 3);
    assert.equal(args[0], "--no-proxy-server");
    assert.equal(args[1], "--host-resolver-rules=MAP id.test 127.0.0.1:" + endpoint.port + ", MAP * ~NOTFOUND");
    assert.match(args[2], /^--ignore-certificate-errors-spki-list=[A-Za-z0-9+/]{43}=$/);
    assert.deepEqual(await miniflareBrowserArgs(endpoint), args);
  } finally {
    await mf.dispose();
  }
});
