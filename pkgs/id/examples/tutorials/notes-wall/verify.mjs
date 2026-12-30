#!/usr/bin/env node
// Runtime verifier for the notes-wall App development tutorial.
//
// Drives the *built* artifacts (never mocks):
//   1. stdio/notes-wall-stdio      — roc-stdio terminal binary over stdin/stdout
//   2. web/notes-wall-web.wasm     — roc-web-wasm module via the shipped
//                                    examples/roc-web-wasm/web/runtime.mjs
//   3. program/notes-wall.wasm     — staged into a scratch --apps-dir and served
//                                    by a real `id serve` over HTTP (roc-html),
//                                    Gemini (roc-gemini) and telnet line mode
//                                    (roc-telnet), probed with the dependency-free
//                                    clients in tests/e2e_multiplatform/lib/probes.
//
// Usage: node verify.mjs            (after `bash verify.sh` built the artifacts)
// Env:   ID_BIN=/path/to/id         (default: pkgs/id/target/debug/id)
// Exit code 0 only if every assertion passed; any missing artifact fails.
//
// ABI references verified by this script:
// - `../../roc-stdio/platform.roc` (native 3-callback `roc_init`/`roc_update`/`roc_view` stdio ABI)
// - `../../roc-web-wasm/ABI.md` (`web_*` ABI v1 exercised via `../../roc-web-wasm/web/runtime.mjs`)
// - `../../roc-world/ABI.md` (`plaza_*` ABI v1 for the compiled `program/notes-wall.wasm` target)

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, copyFileSync, rmSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const idRoot = resolve(here, "..", "..", "..");
const { WebWasmApp, parseView } = await import(join(idRoot, "examples/roc-web-wasm/web/runtime.mjs"));
const { httpRequest } = await import(join(idRoot, "tests/e2e_multiplatform/lib/probes/http.mjs"));
const { fetchGemini } = await import(join(idRoot, "tests/e2e_multiplatform/lib/probes/gemini.mjs"));
const { connectTelnet } = await import(join(idRoot, "tests/e2e_multiplatform/lib/probes/telnet.mjs"));

let passed = 0;
const check = (cond, msg) => {
  if (!cond) {
    console.error(`notes-wall verify FAIL: ${msg}`);
    process.exit(1);
  }
  passed += 1;
  console.log(`ok ${passed} - ${msg}`);
};
const requireFile = (p) => {
  if (!existsSync(p)) {
    console.error(`notes-wall verify FAIL: missing artifact ${p} (run bash verify.sh, which builds it)`);
    process.exit(1);
  }
  return p;
};
const hasEsc = (s) => s.includes("\u001b");

// 1. roc-stdio (terminal)
{
  const bin = requireFile(join(here, "stdio", "notes-wall-stdio"));
  const r = spawnSync(bin, [], { input: "add hello from stdio\nadd \u001b[31mred\nexport\n", encoding: "utf8", timeout: 20000 });
  check(r.status === 0, `stdio binary exits 0 (status=${r.status})`);
  check(r.stdout.includes("1. hello from stdio"), "stdio shows the first pinned note");
  check(r.stdout.includes("2. red"), "stdio strips the ESC sequence but keeps the note text");
  check(r.stdout.includes("Other hosts show notes inline only."), "stdio explains inline-only export");
  check(!hasEsc(r.stdout), "stdio output contains zero 0x1B bytes");
}

// 2. roc-web-wasm (browser reference platform, driven headless via runtime.mjs)
let webView;
{
  const bytes = readFileSync(requireFile(join(here, "web", "notes-wall-web.wasm")));
  const app = await WebWasmApp.instantiate(bytes, 0n);
  check(app.abiVersion() === 1, "web module reports web_abi_version 1");
  app.update(1, "add hello from web");
  webView = app.view();
  const parsed = parseView(webView);
  check(parsed.kind === "semantic", `web view is semantic/1 JSON (kind=${parsed.kind})`);
  check(webView.includes("hello from web"), "web view contains the pinned note");
  const recs = app.records();
  check(recs.app_id === "notes-wall" && recs.count === 1, `web records ${JSON.stringify(recs)}`);
  const snap = app.snapshot();
  const fresh = await WebWasmApp.instantiate(bytes, 0n);
  fresh.restore(snap);
  check(JSON.stringify(fresh.records()) === JSON.stringify(recs), "web snapshot/restore round-trips records");
}

// 3. live `id serve`: HTTP (roc-html), Gemini (roc-gemini), telnet line mode (roc-telnet)
const idBin = process.env.ID_BIN ? resolve(process.env.ID_BIN) : join(idRoot, "target", "debug", "id");
requireFile(idBin);
const scratch = mkdtempSync(join(tmpdir(), "notes-wall-verify-"));
let child;
try {
  const appDir = join(scratch, "apps", "notes-wall");
  mkdirSync(join(appDir, "program"), { recursive: true });
  mkdirSync(join(scratch, "data"));
  copyFileSync(join(here, "app.toml"), join(appDir, "app.toml"));
  copyFileSync(requireFile(join(here, "program", "notes-wall.wasm")), join(appDir, "program", "notes-wall.wasm"));

  child = spawn(idBin, [
    "--data-dir", join(scratch, "data"), "serve", "--ephemeral", "--no-relay", "--no-gossip", "--no-mdns",
    "--bind", "127.0.0.1", "--apps-dir", join(scratch, "apps"), "--web", "--port", "0",
    "--html-port", "0", "--gopher-port", "0", "--gemini-port", "0", "--telnet-port", "0", "--telnet-line-mode",
  ], { stdio: ["ignore", "pipe", "pipe"] });

  let log = "";
  const urls = await new Promise((res, rej) => {
    const timer = setTimeout(() => rej(new Error(`id serve did not report platforms in 60s:\n${log}`)), 60000);
    const onData = (d) => {
      log += d.toString();
      const html = log.match(/platform html: (http:\/\/\S+)/);
      const gem = log.match(/platform gemini: gemini:\/\/([\d.]+):(\d+)/);
      const sha = log.match(/platform gemini tls sha256: ([0-9a-f]{64})/);
      const tel = log.match(/platform telnet: telnet:\/\/[\d.]+:(\d+)/);
      if (html && gem && sha && tel) {
        clearTimeout(timer);
        res({ html: html[1], gemHost: gem[1], gemPort: Number(gem[2]), sha: sha[1], telnet: Number(tel[1]) });
      }
    };
    child.stdout.on("data", onData);
    child.stderr.on("data", onData);
    child.on("exit", (code) => rej(new Error(`id serve exited early (${code}):\n${log}`)));
  });
  check(log.includes("platform html:") && log.includes("(1 app(s))"), "id serve registered exactly the staged app");

  // HTTP (roc-html): GET, then POST a command through the same pure update
  const get = await httpRequest(`${urls.html}/native/notes-wall`);
  const getBody = typeof get.body === "string" ? get.body : get.text;
  check(get.status === 200 && getBody.includes("Notes wall") && getBody.includes("(no notes yet)"),
    `HTTP GET /native/notes-wall renders the empty wall (status=${get.status})`);
  const post = await httpRequest(`${urls.html}/native/notes-wall`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ action: "add hello from http" }),
  });
  const postBody = typeof post.body === "string" ? post.body : post.text;
  check(post.status === 200 && postBody.includes("hello from http"), "HTTP POST add renders the new note");

  // Gemini (roc-gemini), TOFU-pinned to the fingerprint id serve printed
  const gem = await fetchGemini({ url: `gemini://${urls.gemHost}:${urls.gemPort}/apps/notes-wall`, expectedSha256: urls.sha, timeoutMs: 10000 });
  const gemBody = gem.body ?? gem.bodyText ?? "";
  check(gem.ok && String(gem.status) === "20", `Gemini /apps/notes-wall answers 20 (status=${gem.status} error=${gem.error ?? ""})`);
  check(gemBody.includes("Notes wall") && gemBody.includes("Pinned notes:"), "Gemini capsule shows the same semantic text");
  check(
    gemBody.includes("Status: READY notes-wall notes=0") && gemBody.includes("/apps/notes-wall/action/export"),
    "Gemini capsule shows READY status and export action link",
  );
  check(!hasEsc(gemBody), "Gemini body contains zero 0x1B bytes");

  // Telnet line mode (roc-telnet terminal)
  const tel = await connectTelnet({ port: urls.telnet, inputs: ["add hello from telnet"], timeoutMs: 10000, settleMs: 800 });
  check(tel.ok !== false, `telnet session connected (error=${tel.error ?? ""})`);
  check(
    tel.text.includes("Status: ADDED notes=1") && tel.text.includes("- hello from telnet"),
    "telnet line mode updates state and renders the lowered pinned note",
  );
  check(!tel.hasAnsiEscape && !hasEsc(tel.text), "telnet line mode output contains zero 0x1B bytes");
} finally {
  if (child && child.exitCode === null) child.kill("SIGTERM");
  rmSync(scratch, { recursive: true, force: true });
}

console.log(`notes-wall verify: ALL ${passed} CHECKS PASSED`);
process.exit(0);
