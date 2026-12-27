// Shared acceptance surface. Only the Chromium page on this machine
// gets its native replica grants. The CSP restricts the bridge to loopback.
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
export const { chromium } = require("playwright-core");
const dist = new URL("../dist/", import.meta.url);
const manifest = JSON.parse(await readFile(new URL("manifest.json", dist), "utf8"));
const app = await readFile(new URL(manifest["main.js"], dist));
const styles = await readFile(new URL(manifest["styles.css"], dist));
const graph = (await build({ entryPoints: [fileURLToPath(new URL("../../../id-explorer/graph/pack.mjs", import.meta.url))],
  bundle: true, write: false, platform: "browser", format: "iife", globalName: "pack" })).outputFiles[0].contents;

export async function mount({ saved, pm, opening, proof, author }) {
  const unhex = value => Uint8Array.from(value.match(/../g), s => parseInt(s, 16));
  const hostKey = await crypto.subtle.importKey("raw", unhex(opening.host), "Ed25519", false, ["verify"]);
  const controller = new AbortController();
  window.withdraw = () => controller.abort();
  let active;
  const host = {
    enabled: true, author, build: saved.descriptor.editor.build,
    digest: window.pack.digest, descriptor: window.pack.descriptor,
    verifySnapshot(value) {
      return crypto.subtle.verify("Ed25519", hostKey, unhex(proof), new TextEncoder().encode(JSON.stringify(value)));
    },
    current: t => !!active && ["doc", "host", "session", "head"].every(k => active[k] === t[k]),
    async verifyJoin(target) { return host.current(target); },
    async sign({ frame }) {
      return new Uint8Array((await window.signFrame([...frame])).header);
    },
    async verifySigned({ batch, signed }) {
      // Drop one acknowledgement before the author's replica observes it.
      if (window.loseEcho && batch.author === author) {
        window.loseEcho = false;
        window.client.disconnect();
        return false;
      }
      const reply = await window.verifyFrame(batch, [...signed.frame], [...signed.header]);
      return reply.valid;
    },
    async checkpoint() { throw Error("Unexpected checkpoint"); },
    async create() { throw Error("Unexpected create"); },
  };
  window.client = await window.openIdGraph({ saved, pm, opening, host, signal: controller.signal, async connect() {
    const pair = await window.connectReplica();
    active = pair.target;
    return pair;
  } });
  window.original = document.querySelector(".ProseMirror");
  if (!window.original || window.idApp) throw Error("wrong application surface");
}

export async function surface(requests) {
  const http = createServer((req, res) => {
    if (req.url === "/") res.writeHead(200, { "content-type": "text/html",
      "content-security-policy": "default-src 'self'; connect-src ws://127.0.0.1:*; img-src 'none'; style-src 'self' 'unsafe-inline'" })
      .end('<!doctype html><link rel="stylesheet" href="/app.css"><body><main data-id-graph-editor></main>' +
        '<script src="/pack.js"></script><script type="module" src="/app.js"></script>');
    else if (req.url === "/app.js") res.writeHead(200, { "content-type": "text/javascript" }).end(app);
    else if (req.url === "/pack.js") res.writeHead(200, { "content-type": "text/javascript" }).end(graph);
    else if (req.url === "/app.css") res.writeHead(200, { "content-type": "text/css" }).end(styles);
    else {
      if (req.url !== "/favicon.ico") requests.push(req.method);
      res.writeHead(404).end();
    }
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const origin = "http://127.0.0.1:" + http.address().port;
  return { http, origin };
}

export function observe(page, joins, ranges, errors) {
  page.on("pageerror", e => errors.push(e.name));
  page.on("websocket", socket => socket.on("framereceived", ({ payload }) => {
    if (typeof payload !== "string" || !payload) return;
    const msg = JSON.parse(payload);
    if (msg.type === "start") joins.push([msg.start.start, msg.start.end]);
    if (msg.type === "page" && msg.page) {
      for (const update of msg.page.batches) ranges.push(update.batch.sequence);
    }
  }));
}

export const edit = async (page, text) => {
  await page.locator(".ProseMirror").focus();
  await page.keyboard.press("Control+End");
  await page.keyboard.insertText(text);
};
export const wait = (page, sequence, status = "Live") => page.waitForFunction(([sequence, status]) =>
  window.original === document.querySelector(".ProseMirror") &&
  document.querySelector("output").textContent.startsWith(status) &&
  (window.client.read().through?.sequence ?? -1) + 1 === sequence, [sequence, status]);
