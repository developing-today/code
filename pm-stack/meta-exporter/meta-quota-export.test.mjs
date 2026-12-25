// Tests for the pure parsing core of meta-quota-export.mjs.
// Run: node --test pm-stack/meta-exporter/meta-quota-export.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { mkdtemp, readFile, symlink } from "node:fs/promises";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  ExportError,
  NO_SUBSCRIPTION_DETAIL,
  attemptBoundedRestart,
  detectNoSubscription,
  failureDocument,
  parseArgs,
  PAGE_NOT_READY_EXIT,
  probeCdpReadiness,
  restartAllowed,
  parseBillingBanner,
  parsePaygBalance,
  parseSubscriptionQuota,
  selectPaygFrame,
  successDocument,
} from "./meta-quota-export.mjs";

// The live payload captured 2026-10-27 (#1167): 1.02% / 8.83%.
const QUOTA = {
  subscription_quota: {
    tier_id: "27681527378179523",
    tier: "Muse Code High Usage",
    as_of: 1793077399,
    window_weighted_limit: "100000000000",
    window_duration_secs: 18000,
    window_weighted_used: "1023570000",
    window_resets_at: 1793090405,
    weekly_weighted_limit: "300000000000",
    weekly_weighted_used: "26484231500",
    weekly_resets_at: 1793577600,
  },
};

// A not-yet-started short window (#1301): zero usage, no window reset.
const QUOTA_INACTIVE_SHORT = {
  subscription_quota: {
    tier_id: "27681527378179523",
    tier: "Muse Code High Usage",
    as_of: 1793328541,
    window_weighted_limit: "100000000000",
    window_duration_secs: 18000,
    weekly_weighted_limit: "300000000000",
    weekly_resets_at: 1793577600,
    window_weighted_used: "0",
    weekly_weighted_used: "70873201100",
  },
};

test("parseSubscriptionQuota: percentages and resets match the console", () => {
  const parsed = parseSubscriptionQuota(QUOTA);
  assert.equal(parsed.tier, "Muse Code High Usage");
  assert.deepEqual(parsed.windows, [
    { name: "5h", usedPct: 1.02, resetAt: "2026-10-27T08:40:05.000Z" },
    { name: "weekly", usedPct: 8.83, resetAt: "2026-11-02T00:00:00.000Z" },
  ]);
  assert.equal(parsed.consoleAsOf, "2026-10-27T05:03:19.000Z"); // 00:03:19 CDT
});

test("parseSubscriptionQuota: shape drift fails closed", () => {
  assert.throws(() => parseSubscriptionQuota({}), /unparseable|missing/);
  assert.throws(() => parseSubscriptionQuota({ subscription_quota: { window_weighted_used: "1" } }));
  const zeroLimit = structuredClone(QUOTA);
  zeroLimit.subscription_quota.window_weighted_limit = "0";
  // A zero limit is unnameable for its own window only; the healthy
  // sibling still exports (#2490), and a throw comes when no window
  // survives.
  assert.deepEqual(parseSubscriptionQuota(zeroLimit).windows.map((window) => window.name), ["weekly"]);
  zeroLimit.subscription_quota.weekly_weighted_limit = "0";
  assert.throws(() => parseSubscriptionQuota(zeroLimit), /zero limit/);
});

test("parseSubscriptionQuota: a malformed short-window reset does not discard the healthy weekly window", () => {
  const payload = structuredClone(QUOTA);
  payload.subscription_quota.window_resets_at = "not-a-reset";

  assert.deepEqual(parseSubscriptionQuota(payload).windows, [
    { name: "weekly", usedPct: 8.83, resetAt: "2026-11-02T00:00:00.000Z" },
  ]);
});

test("parseSubscriptionQuota: malformed usage or limit drops only its own window", () => {
  for (const [field, survivor] of [
    ["window_weighted_used", "weekly"],
    ["window_weighted_limit", "weekly"],
    ["weekly_weighted_used", "5h"],
    ["weekly_weighted_limit", "5h"],
  ]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota[field] = "drifted";
    assert.deepEqual(parseSubscriptionQuota(payload).windows.map((window) => window.name), [survivor], field);
  }

  for (const prefix of ["window", "weekly"]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota[`${prefix}_weighted_used`] = "drifted";
    payload.subscription_quota[`${prefix}_weighted_limit`] = "drifted";
    const other = prefix === "window" ? "weekly" : "window";
    payload.subscription_quota[`${other}_weighted_used`] = "drifted";
    payload.subscription_quota[`${other}_weighted_limit`] = "drifted";
    assert.throws(() => parseSubscriptionQuota(payload), /not a finite number/);
  }
});

test("parseSubscriptionQuota: a bad duration drops only the short window it names", () => {
  // window_duration_secs names the short window; drift there costs that
  // window alone (#2490) while the weekly window still exports.
  for (const bad of ["0", "abc", "1e2"]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota.window_duration_secs = bad;
    assert.deepEqual(parseSubscriptionQuota(payload).windows.map((window) => window.name), ["weekly"]);
  }
  // With the weekly window unusable too, the duration's own error is preserved.
  const bothBad = structuredClone(QUOTA);
  bothBad.subscription_quota.window_duration_secs = "abc";
  bothBad.subscription_quota.weekly_weighted_used = "abc";
  assert.throws(() => parseSubscriptionQuota(bothBad), /window_duration_secs|weeklyUsed/);
});

// The live payloads after the subscription ended (2026-11-21): an empty
// subscription-quota body and the subscription upsell banner.
const BANNER_UPSELL = {
  kind: "subscription_upsell",
  upsell_title: "Start building with a Muse Code subscription",
  upsell_subtitle: "Build, code and test using high-powered AI agents and more.",
  upsell_cta_label: "View all plans",
};

test("detectNoSubscription: empty quota plus the upsell banner is no-subscription", () => {
  assert.equal(detectNoSubscription({}, BANNER_UPSELL), true);
  assert.match(NO_SUBSCRIPTION_DETAIL, /no active Muse Code subscription/);
});

test("detectNoSubscription: anything else stays on the fail-closed path", () => {
  // Empty quota without the upsell banner is drift, not a lapsed plan.
  assert.equal(detectNoSubscription({}, { kind: "free_partial", remaining_minor_units: 100, currency: "USD" }), false);
  assert.equal(detectNoSubscription({}, null), false);
  // Upsell banner but a quota body with other keys is drift too.
  assert.equal(detectNoSubscription({ quota: {} }, BANNER_UPSELL), false);
  assert.equal(detectNoSubscription(QUOTA, BANNER_UPSELL), false);
  assert.equal(detectNoSubscription([], BANNER_UPSELL), false);
  assert.equal(detectNoSubscription(null, BANNER_UPSELL), false);
  // The quota parser itself still rejects the empty body.
  assert.throws(() => parseSubscriptionQuota({}), /subscription_quota object missing/);
});

test("parseBillingBanner: minor units to USD, currency checked", () => {
  assert.equal(parseBillingBanner({ kind: "free_partial", remaining_minor_units: 14857, currency: "USD" }), 148.57);
  assert.throws(() => parseBillingBanner({ remaining_minor_units: 100, currency: "EUR" }), /currency/);
  assert.throws(() => parseBillingBanner({}));
  // Fractional minor units are shape drift: fail closed, never export a fractional dollar amount (#2510).
  assert.throws(() => parseBillingBanner({ remaining_minor_units: 1050.5, currency: "USD" }), /missing\/invalid/);
  assert.throws(() => parseBillingBanner({ remaining_minor_units: 0.1, currency: "USD" }), /missing\/invalid/);
  assert.equal(parseBillingBanner({ remaining_minor_units: 0, currency: "USD" }), 0);
  // Unsafe integers and negatives reject; MAX_SAFE_INTEGER itself is the
  // representation limit, not a business cap.
  assert.throws(() => parseBillingBanner({ remaining_minor_units: Number.MAX_SAFE_INTEGER + 1, currency: "USD" }), /missing\/invalid/);
  assert.throws(() => parseBillingBanner({ remaining_minor_units: -100, currency: "USD" }), /missing\/invalid/);
});

test("parsePaygBalance: reads the iframe text, absence stays null", () => {
  assert.equal(parsePaygBalance("Pay as you go\nCurrent balance\n$0.00\nYour balance won't increase"), 0);
  assert.equal(parsePaygBalance("Current balance\n$1,234.56"), 1234.56);
  assert.equal(parsePaygBalance("nothing relevant here"), null);
  assert.equal(parsePaygBalance(undefined), null);
});

// #23257: the PAYG iframe is selected only when its team_id proves it
// is the team the quota read used; otherwise the balance stays absent
// rather than becoming another team's balance.
const billingFrame = (team, id = "f1") => ({
  type: "iframe",
  id,
  url: `https://billing.dev.meta.ai/billing?team_id=${team}`,
  webSocketDebuggerUrl: `ws://127.0.0.1:19222/devtools/page/${id}`,
});

test("selectPaygFrame: a single matching iframe is selected", () => {
  const targets = [
    { type: "page", url: "https://dev.meta.ai/?team_id=111", webSocketDebuggerUrl: "ws://x/page" },
    billingFrame("111"),
  ];
  assert.equal(selectPaygFrame(targets, "111")?.id, "f1");
});

test("selectPaygFrame: a non-matching iframe is never selected", () => {
  const targets = [billingFrame("222")];
  assert.equal(selectPaygFrame(targets, "111"), null);
});

test("selectPaygFrame: two matching iframes are ambiguous, not first-wins", () => {
  const targets = [billingFrame("111", "f1"), billingFrame("111", "f2")];
  assert.equal(selectPaygFrame(targets, "111"), null);
});

test("selectPaygFrame: an iframe with no team_id proves nothing", () => {
  const targets = [{ type: "iframe", id: "f1", url: "https://billing.dev.meta.ai/billing", webSocketDebuggerUrl: "ws://x/f1" }];
  assert.equal(selectPaygFrame(targets, "111"), null);
});

test("selectPaygFrame: one matching frame wins among several billing iframes", () => {
  const targets = [billingFrame("222", "f1"), billingFrame("111", "f2"), billingFrame("333", "f3")];
  assert.equal(selectPaygFrame(targets, "111")?.id, "f2");
});

test("selectPaygFrame: non-billing targets and malformed URLs are ignored", () => {
  const targets = [
    { type: "iframe", id: "f0", url: "https://other.example/?team_id=111", webSocketDebuggerUrl: "ws://x/f0" },
    { type: "iframe", id: "f1", url: "https://billing.dev.meta.ai/billing?team_id=111", webSocketDebuggerUrl: "ws://x/f1" },
    { type: "iframe", id: "f2", url: "::::not a url", webSocketDebuggerUrl: "ws://x/f2" },
  ];
  assert.equal(selectPaygFrame(targets, "111")?.id, "f1");
  assert.equal(selectPaygFrame(null, "111"), null);
  assert.equal(selectPaygFrame([], "111"), null);
});

test("documents: success carries the spec fields; failure carries none", () => {
  const ok = successDocument({
    measuredAt: "2026-10-27T05:00:00.000Z",
    parsed: parseSubscriptionQuota(QUOTA),
    freeCreditsUsd: 148.57,
    paygBalanceUsd: 0,
  });
  assert.equal(ok.service, "meta");
  assert.equal(ok.source, "file-export/meta-laptop");
  assert.equal(ok.status, "ok");
  assert.equal(ok.windows.length, 2);

  const bad = failureDocument({ attemptedAt: "2026-10-27T05:00:00.000Z", status: "session-expired", detail: "HTTP 401" });
  assert.equal(bad.measuredAt, null);
  assert.equal("windows" in bad, false);
  assert.equal("freeCreditsUsd" in bad, false);
});

// ---------- Readiness probe fixtures (issue #5487) ----------
// A fixture CDP endpoint: HTTP answers /json/new like a real browser,
// and the websocket either never replies (wedged renderer) or answers
// CDP calls (healthy renderer). The wedge case is the regression: the
// probe must report not-ready instead of hanging or passing.

function wsAccept(key) {
  return createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
}

function wsFrame(text) {
  const payload = Buffer.from(text);
  let header;
  if (payload.length < 126) {
    header = Buffer.from([0x81, payload.length]);
  } else if (payload.length < 65536) {
    header = Buffer.alloc(4);
    header[0] = 0x81; header[1] = 126; header.writeUInt16BE(payload.length, 2);
  } else {
    header = Buffer.alloc(10);
    header[0] = 0x81; header[1] = 127; header.writeBigUInt64BE(BigInt(payload.length), 2);
  }
  return Buffer.concat([header, payload]);
}

function startFixtureCdp({ wedged }) {
  const sockets = new Set();
  const track = (sock) => { sockets.add(sock); sock.on("close", () => sockets.delete(sock)); };
  const server = createServer((req, res) => {
    if (req.url.startsWith("/json/new")) {
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({
        id: "probe-target-1",
        type: "page",
        url: "about:blank",
        webSocketDebuggerUrl: `ws://127.0.0.1:${server.address().port}/ws`,
      }));
    } else if (req.url.startsWith("/json/close")) {
      res.end("Target is closing");
    } else if (req.url.startsWith("/json/list")) {
      res.setHeader("content-type", "application/json");
      res.end("[]");
    } else {
      res.statusCode = 404;
      res.end("nope");
    }
  });
  server.on("connection", track);
  server.on("upgrade", (req, socket) => {
    track(socket);
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
      `Sec-WebSocket-Accept: ${wsAccept(req.headers["sec-websocket-key"])}\r\n\r\n`,
    );
    if (wedged) return; // accept the socket, never reply — the wedge
    let buf = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      buf = Buffer.concat([buf, chunk]);
      for (;;) {
        if (buf.length < 2) return;
        const masked = (buf[1] & 0x80) !== 0;
        let len = buf[1] & 0x7f;
        let off = 2;
        if (len === 126) { if (buf.length < 4) return; len = buf.readUInt16BE(2); off = 4; }
        else if (len === 127) { if (buf.length < 10) return; len = Number(buf.readBigUInt64BE(2)); off = 10; }
        const maskOff = off;
        if (masked) off += 4;
        if (buf.length < off + len) return;
        let payload = buf.subarray(off, off + len);
        if (masked) {
          const mask = buf.subarray(maskOff, maskOff + 4);
          payload = Buffer.from(payload.map((b, i) => b ^ mask[i % 4]));
        }
        buf = buf.subarray(off + len);
        let msg;
        try { msg = JSON.parse(payload.toString()); } catch { continue; }
        if (!msg.id) continue;
        const result = msg.method === "Runtime.evaluate" ? { result: { value: 1 } } : {};
        socket.write(wsFrame(JSON.stringify({ id: msg.id, result })));
      }
    });
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      resolve({
        base: `http://127.0.0.1:${server.address().port}`,
        close: () => new Promise((r) => { for (const sock of sockets) sock.destroy(); server.close(r); }),
      });
    });
  });
}

test("probeCdpReadiness: a CDP that answers /json/new but never replies to navigate/evaluate is wedged", async () => {
  const fx = await startFixtureCdp({ wedged: true });
  try {
    const r = await probeCdpReadiness({ cdpBase: fx.base, timeoutMs: 2000 });
    assert.equal(r.ok, false);
    assert.match(r.detail, /never replied|wedged/);
  } finally {
    await fx.close();
  }
});

test("probeCdpReadiness: a healthy renderer passes", async () => {
  const fx = await startFixtureCdp({ wedged: false });
  try {
    const r = await probeCdpReadiness({ cdpBase: fx.base, timeoutMs: 4000 });
    assert.deepEqual(r, { ok: true });
  } finally {
    await fx.close();
  }
});

test("restartAllowed: at most once per 15 minutes", () => {
  const now = Date.parse("2026-11-05T12:00:00.000Z");
  assert.equal(restartAllowed(null, now), true);
  assert.equal(restartAllowed("2026-11-05T11:50:00.000Z", now), false);
  assert.equal(restartAllowed("2026-11-05T11:45:00.000Z", now), true);
  assert.equal(restartAllowed("not-a-date", now), true);
});

test("attemptBoundedRestart: restarts once, then the persisted bound skips", async () => {
  const outDir = await mkdtemp(join(tmpdir(), "meta-exporter-restart-"));
  let calls = 0;
  const restart = async () => { calls += 1; };
  const first = await attemptBoundedRestart({ outDir, now: new Date("2026-11-05T12:00:00.000Z"), restart });
  assert.equal(first.result, "restarted");
  assert.equal(calls, 1);
  const state = JSON.parse(await readFile(join(outDir, ".helium-restart.json"), "utf8"));
  assert.equal(state.lastRestartAt, "2026-11-05T12:00:00.000Z");
  const second = await attemptBoundedRestart({ outDir, now: new Date("2026-11-05T12:05:00.000Z"), restart });
  assert.equal(second.result, "skipped-cooldown");
  assert.equal(calls, 1);
});

test("attemptBoundedRestart: a failed restart still persists the cooldown bound", async () => {
  const outDir = await mkdtemp(join(tmpdir(), "meta-exporter-restart-fail-"));
  let calls = 0;
  const restart = async () => { calls += 1; throw new Error("restart boom"); };
  const first = await attemptBoundedRestart({ outDir, now: new Date("2026-11-05T12:00:00.000Z"), restart });
  assert.equal(first.result, "restart-failed");
  assert.equal(calls, 1);
  const state = JSON.parse(await readFile(join(outDir, ".helium-restart.json"), "utf8"));
  assert.equal(state.lastRestartAt, "2026-11-05T12:00:00.000Z");
  const second = await attemptBoundedRestart({ outDir, now: new Date("2026-11-05T12:05:00.000Z"), restart });
  assert.equal(second.result, "skipped-cooldown");
  assert.equal(calls, 1);
});

test("documents: page-not-ready is a distinct status/exit and recovery is recorded", () => {
  assert.notEqual(PAGE_NOT_READY_EXIT, 5);
  const recovery = { action: "restart", unit: "helium-cdp.service", at: "2026-11-05T12:00:00.000Z", result: "restarted" };
  const bad = failureDocument({ attemptedAt: "2026-11-05T12:00:00.000Z", status: "page-not-ready", detail: "wedged", recovery });
  assert.equal(bad.status, "page-not-ready");
  assert.deepEqual(bad.recovery, recovery);
  assert.equal("windows" in bad, false);
  const plain = failureDocument({ attemptedAt: "2026-11-05T12:00:00.000Z", status: "session-expired", detail: "HTTP 401" });
  assert.equal("recovery" in plain, false);
});

// ---------- Entry-point guard (issue #6343) ----------
// Regression: the re-homed exporter guarded main() with the raw-path
// comparison `import.meta.url === pathToFileURL(process.argv[1]).href`,
// so any symlinked invocation silently skipped main() and exited 0 —
// the #2350 bug, restored by the #6333 re-home. The guard now resolves
// symlinks on both sides (realpathSync, mirroring
// cloudflare-quota-export.mjs). Oracle: a run
// against an unreachable CDP port must produce the cdp-unavailable
// failure document with exit 4, identically for direct and symlinked
// invocation; a silent exit 0 is the counterexample.

const execFileAsync = promisify(execFile);
const EXPORTER_PATH = fileURLToPath(new URL("./meta-quota-export.mjs", import.meta.url));

async function runExporter(entryPath, outDir) {
  try {
    const { stdout, stderr } = await execFileAsync(
      process.execPath,
      [entryPath, "--cdp-port", "1", "--out-dir", outDir],
      { timeout: 30000 },
    );
    return { code: 0, stdout, stderr };
  } catch (err) {
    return { code: err.code, stdout: err.stdout ?? "", stderr: err.stderr ?? "" };
  }
}

async function assertCdpUnavailableRun(entryPath, label) {
  const base = await mkdtemp(join(tmpdir(), `meta-exporter-entry-${label}-`));
  const outDir = join(base, "out");
  const r = await runExporter(entryPath, outDir);
  assert.equal(r.code, 4, `${label} invocation must exit 4, got ${r.code} (stderr: ${r.stderr})`);
  assert.match(r.stderr, /cdp-unavailable/);
  const latest = JSON.parse(await readFile(join(outDir, "latest.json"), "utf8"));
  assert.equal(latest.status, "cdp-unavailable");
  const history = await readFile(join(outDir, "history.jsonl"), "utf8");
  assert.equal(JSON.parse(history.trim()).status, "cdp-unavailable");
}

test("entry-point guard: direct invocation runs main (cdp-unavailable, exit 4)", async () => {
  await assertCdpUnavailableRun(EXPORTER_PATH, "direct");
});

test("entry-point guard: symlinked invocation runs main, matching direct (#6343)", async () => {
  const base = await mkdtemp(join(tmpdir(), "meta-exporter-entry-link-"));
  const linkPath = join(base, "meta-quota-export-link.mjs");
  await symlink(EXPORTER_PATH, linkPath);
  await assertCdpUnavailableRun(linkPath, "symlink");
});
test("a /json/list answer that is not an array is cdp-unavailable, not a crash (#7983 item 9)", async () => {
  for (const answer of ["{}", "null", '"x"']) {
    const server = createServer((req, res) => {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(answer);
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    try {
      const base = await mkdtemp(join(tmpdir(), "meta-exporter-list-shape-"));
      const outDir = join(base, "out");
      let r;
      try {
        const { stdout, stderr } = await execFileAsync(
          process.execPath,
          [EXPORTER_PATH, "--cdp-port", String(server.address().port), "--out-dir", outDir],
          { timeout: 30000 },
        );
        r = { code: 0, stdout, stderr };
      } catch (err) {
        r = { code: err.code, stdout: err.stdout ?? "", stderr: err.stderr ?? "" };
      }
      assert.equal(r.code, 4, `answer ${answer} must exit 4, got ${r.code} (stderr: ${r.stderr})`);
      const latest = JSON.parse(await readFile(join(outDir, "latest.json"), "utf8"));
      assert.equal(latest.status, "cdp-unavailable");
      assert.match(latest.detail, /expected a JSON array of targets/);
    } finally {
      await new Promise((resolve) => server.close(resolve));
    }
  }
});

// #2789: num() used to be a bare Number() coercion, so drifted
// spellings became real measurements ("" -> 0% window, "0x10" -> 16,
// "1e2" -> 100). Only plain decimal spellings are accepted now.
test("parseSubscriptionQuota: non-decimal numeric spellings fail closed", () => {
  // Each spelling costs its own window only (#2490) — the healthy
  // sibling still exports — and every window drifted throws.
  for (const bad of ["", "   ", "0x10", "0b101", "0o17", "1e2", "1E2", "abc", "12,000", " 123", "123 ", "1023570000n"]) {
    for (const field of ["window_weighted_used", "window_weighted_limit", "window_duration_secs"]) {
      const payload = structuredClone(QUOTA);
      payload.subscription_quota[field] = bad;
      assert.deepEqual(parseSubscriptionQuota(payload).windows.map((window) => window.name), ["weekly"], `${field}=${JSON.stringify(bad)}`);
    }
  }
  // The same spellings are rejected on the weekly fields too: only the
  // short window survives.
  for (const bad of ["", "0x10", "1e2"]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota.weekly_weighted_used = bad;
    assert.deepEqual(parseSubscriptionQuota(payload).windows.map((window) => window.name), ["5h"]);
  }
  // Both windows drifted: the export fails closed with the offending field named.
  const bothBad = structuredClone(QUOTA);
  bothBad.subscription_quota.window_weighted_used = "0x10";
  bothBad.subscription_quota.weekly_weighted_used = "1e2";
  assert.throws(() => parseSubscriptionQuota(bothBad), /windowUsed|weeklyUsed/);
});

test("parseSubscriptionQuota: empty-string reset on a used window drops only that window", () => {
  for (const bad of ["", "   "]) {
    const shortUsed = structuredClone(QUOTA);
    shortUsed.subscription_quota.window_resets_at = bad;
    assert.deepEqual(parseSubscriptionQuota(shortUsed).windows.map((window) => window.name), ["weekly"]);
    const weeklyUsed = structuredClone(QUOTA);
    weeklyUsed.subscription_quota.weekly_resets_at = bad;
    assert.deepEqual(parseSubscriptionQuota(weeklyUsed).windows.map((window) => window.name), ["5h"]);
  }
});

test("parseSubscriptionQuota: invalid resets on both windows still fail closed", () => {
  const payload = structuredClone(QUOTA);
  payload.subscription_quota.window_resets_at = "not-a-reset";
  payload.subscription_quota.weekly_resets_at = "also-not-a-reset";
  assert.throws(() => parseSubscriptionQuota(payload), /windowReset/);
});

test("parseSubscriptionQuota: empty-string reset on a zero-usage window is tolerated like absent", () => {
  const payload = structuredClone(QUOTA_INACTIVE_SHORT);
  payload.subscription_quota.window_resets_at = "";
  assert.equal(parseSubscriptionQuota(payload).windows[0].resetAt, null);
});

test("parseSubscriptionQuota: decimal spellings still parse, including fractions", () => {
  const frac = structuredClone(QUOTA);
  frac.subscription_quota.window_weighted_used = "1023570000.5";
  assert.equal(parseSubscriptionQuota(frac).windows[0].usedPct, 1.02);
});

test("parseSubscriptionQuota: empty as_of stays null; non-decimal as_of fails closed", () => {
  const empty = structuredClone(QUOTA);
  empty.subscription_quota.as_of = "";
  assert.equal(parseSubscriptionQuota(empty).consoleAsOf, null);
  const blank = structuredClone(QUOTA);
  delete blank.subscription_quota.as_of;
  assert.equal(parseSubscriptionQuota(blank).consoleAsOf, null);
  for (const bad of ["0x10", "1e2", "soon"]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota.as_of = bad;
    assert.throws(() => parseSubscriptionQuota(payload), /unparseable|finite/);
  }
});

test("parseSubscriptionQuota: invalid reset epochs drop only their window; invalid as_of still fails", () => {
  const firstAllowed = 1_577_836_800; // 2020-01-01T00:00:00Z
  const lastAllowed = 4_102_444_800; // 2100-01-01T00:00:00Z
  const resetCases = [
    ["window_resets_at", "weekly"],
    ["weekly_resets_at", "5h"],
  ];
  for (const [field, remainingWindow] of resetCases) {
    for (const value of [firstAllowed - 1, lastAllowed + 1, 0, 1_793_090_405_000, 1e300]) {
      const payload = structuredClone(QUOTA);
      payload.subscription_quota[field] = value;
      assert.deepEqual(parseSubscriptionQuota(payload).windows.map((window) => window.name), [remainingWindow]);
    }
  }
  for (const value of [firstAllowed - 1, lastAllowed + 1, 0, 1_793_000_000_000, 1e300]) {
    const payload = structuredClone(QUOTA);
    payload.subscription_quota.as_of = value;
    assert.throws(
      () => parseSubscriptionQuota(payload),
      (error) => error instanceof ExportError && error.status === "unparseable" && error.exitCode === 6,
      `as_of=${value} should fail as unparseable`,
    );
  }
});

test("parseSubscriptionQuota: epoch window endpoints are inclusive", () => {
  const endpoints = [
    [1_577_836_800, "2020-01-01T00:00:00.000Z"],
    [4_102_444_800, "2100-01-01T00:00:00.000Z"],
  ];
  for (const [epoch, expected] of endpoints) {
    for (const field of ["window_resets_at", "weekly_resets_at"]) {
      const payload = structuredClone(QUOTA);
      payload.subscription_quota[field] = epoch;
      const parsed = parseSubscriptionQuota(payload);
      assert.equal(parsed.windows[field === "window_resets_at" ? 0 : 1].resetAt, expected);
    }
    const payload = structuredClone(QUOTA);
    payload.subscription_quota.as_of = epoch;
    assert.equal(parseSubscriptionQuota(payload).consoleAsOf, expected);
  }
});

// Strict argv validation (#3469): a value flag followed by another flag
// (or by nothing) is a usage error naming the flag, raised before any
// directory creation or CDP call; no token is consumed twice; --cdp-port
// is a decimal integer in 1-65535; the control still parses.
function expectUsage(argv, flag) {
  assert.throws(
    () => parseArgs(argv),
    (error) => {
      assert.ok(error instanceof ExportError, `expected ExportError, got ${error}`);
      assert.equal(error.status, "usage");
      assert.equal(error.exitCode, 2);
      assert.match(error.message, new RegExp(flag.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
      return true;
    },
    `parseArgs(${JSON.stringify(argv)}) should be a usage error naming ${flag}`,
  );
}

test("parseArgs: the control invocation parses, defaults intact", () => {
  const full = parseArgs(["--out-dir", "out", "--cdp-port", "19222", "--team-id", "team1"]);
  assert.deepEqual(full, { outDir: "out", cdpPort: 19222, teamId: "team1" });
  const def = parseArgs([]);
  assert.equal(def.cdpPort, 19222);
  assert.match(def.outDir, /meta-quota-export$/);
});

test("parseArgs: flag-as-value is a usage error naming the flag (#3469)", () => {
  // The exact probe from the issue: --cdp-port must not double as the
  // out-dir value and the port flag.
  expectUsage(["--out-dir", "--cdp-port", "19222"], "--out-dir");
  expectUsage(["--cdp-port", "--team-id", "x"], "--cdp-port");
  expectUsage(["--team-id", "--out-dir", "out"], "--team-id");
});

test("parseArgs: a trailing flag with no value is a usage error, not a silent fallback (#3469)", () => {
  expectUsage(["--out-dir"], "--out-dir");
  expectUsage(["--out-dir", "out", "--cdp-port"], "--cdp-port");
  expectUsage(["--team-id"], "--team-id");
});

test("parseArgs: no token is consumed twice (#3469)", () => {
  // Old opt() returned "--cdp-port" as the out-dir AND 19222 as the port.
  // Now the single-pass parse refuses outright instead of splitting the
  // token stream two ways.
  expectUsage(["--out-dir", "--cdp-port", "19222"], "--out-dir");
});

test("parseArgs: a repeated value flag is a usage error naming the flag (#16724)", () => {
  // A duplicated flag used to silently retarget the run to the last value:
  // --cdp-port 19222 --cdp-port 9222 probed the second port with no signal
  // the first was ever passed. Now it is a usage error, raised by parseArgs
  // before any directory creation or CDP call.
  expectUsage(["--out-dir", "a", "--out-dir", "b"], "--out-dir");
  expectUsage(["--cdp-port", "19222", "--cdp-port", "9222"], "--cdp-port");
  expectUsage(["--team-id", "one", "--team-id", "two"], "--team-id");
});

test("parseArgs: --cdp-port must be a decimal integer in 1-65535 (#3469)", () => {
  for (const bad of ["banana", "", "0", "-1", "65536", "99999", "0x10", "1e2", "12.5", " 19222", "19222 "]) {
    expectUsage(["--cdp-port", bad], "--cdp-port");
  }
  assert.equal(parseArgs(["--cdp-port", "1"]).cdpPort, 1);
  assert.equal(parseArgs(["--cdp-port", "65535"]).cdpPort, 65535);
});

test("parseArgs: unknown flags and bare positionals are usage errors (#3469)", () => {
  expectUsage(["--bogus", "x"], "--bogus");
  expectUsage(["--out-dir=out"], "--out-dir=out");
  expectUsage(["out"], "out");
});

// Property-based coverage for parseArgs (#3469, Codex P1 on PR #9009).
// Oracle: the declared argv grammar — a stream is zero or more
// (value-flag, value) pairs; a value is a non-empty token not starting
// with "--"; --cdp-port values must be decimal integers in 1-65535;
// each flag appears at most once (a repeat is a usage error, #16724).
// Streams are generated from
// that grammar (valid) or by injecting exactly one grammar violation
// (malformed), so the expected outcome is known by construction,
// independent of the parser under test. Deterministic seeded RNG:
// failures reproduce exactly.
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test("parseArgs property: generated valid streams parse, no token consumed twice (#3469)", () => {
  const rand = mulberry32(0x3469a);
  const flags = ["--out-dir", "--cdp-port", "--team-id"];
  const plainValues = ["out", "a/b", "x", "-single", "team-1", "19222", "o u t"];
  const defaults = parseArgs([]);
  for (let iter = 0; iter < 250; iter++) {
    const pairs = [];
    const shuffled = [...flags].sort(() => rand() - 0.5);
    const n = Math.floor(rand() * (flags.length + 1));
    for (let k = 0; k < n; k++) {
      const flag = shuffled[k];
      const value = flag === "--cdp-port" ? String(1 + Math.floor(rand() * 65535)) : plainValues[Math.floor(rand() * plainValues.length)];
      pairs.push([flag, value]);
    }
    const argv = pairs.flat();
    const parsed = parseArgs(argv);
    const last = (flag) => pairs.filter(([f]) => f === flag).at(-1)?.[1];
    assert.equal(parsed.outDir, last("--out-dir") ?? defaults.outDir, JSON.stringify(argv));
    assert.equal(parsed.cdpPort, last("--cdp-port") === undefined ? defaults.cdpPort : Number(last("--cdp-port")), JSON.stringify(argv));
    assert.equal(parsed.teamId, last("--team-id") ?? defaults.teamId, JSON.stringify(argv));
    // No-token-twice invariant: no parsed value is itself a flag token.
    for (const v of [parsed.outDir, parsed.teamId]) assert.ok(!String(v).startsWith("--"), JSON.stringify(argv));
    assert.ok(Number.isInteger(parsed.cdpPort) && parsed.cdpPort >= 1 && parsed.cdpPort <= 65535, JSON.stringify(argv));
  }
});

test("parseArgs property: generated malformed streams are usage errors naming the offending flag (#3469)", () => {
  const rand = mulberry32(0x3469b);
  const flags = ["--out-dir", "--cdp-port", "--team-id"];
  const badPorts = ["banana", "0", "65536", "99999", "12.5", "1e2", "-1", "0x10", " 80", "80 "];
  for (let iter = 0; iter < 250; iter++) {
    const kind = Math.floor(rand() * 5);
    const flag = flags[Math.floor(rand() * flags.length)];
    if (kind === 0) {
      // Flag token in a value slot: that flag must be named.
      const other = flags[Math.floor(rand() * flags.length)];
      expectUsage([flag, other, "x"], flag);
    } else if (kind === 1) {
      // Trailing flag with no value.
      expectUsage(["--out-dir", "out", flag], flag);
    } else if (kind === 2) {
      // Unknown flag at a pair boundary.
      const bogus = "--bogus-" + Math.floor(rand() * 1000);
      expectUsage(["--out-dir", "out", bogus, "x"], bogus);
    } else if (kind === 3) {
      // Out-of-grammar --cdp-port value.
      expectUsage(["--cdp-port", badPorts[Math.floor(rand() * badPorts.length)]], "--cdp-port");
    } else {
      // A repeated value flag is a usage error naming the flag (#16724).
      expectUsage([flag, "x", flag, "y"], flag);
    }
  }
});

// #8220: the home-resolution contract (#5762). The default --out-dir needs
// HOME; an unset or empty HOME is a usage error (nothing written), never the
// passwd fallback, and an explicit --out-dir needs no HOME.
function withHome(value, fn) {
  const saved = process.env.HOME;
  if (value === undefined) delete process.env.HOME;
  else process.env.HOME = value;
  try {
    return fn();
  } finally {
    if (saved === undefined) delete process.env.HOME;
    else process.env.HOME = saved;
  }
}

for (const value of [undefined, "", "  "]) {
  test(`#8220: HOME ${value === undefined ? "unset" : JSON.stringify(value)} with no --out-dir is a usage error`, () => {
    assert.throws(
      () => withHome(value, () => parseArgs([])),
      (error) =>
        error instanceof ExportError &&
        error.status === "usage" &&
        error.exitCode === 2 &&
        error.message.includes(value === undefined ? "HOME is unset" : "HOME is empty") &&
        error.message.includes("set HOME or pass --out-dir"),
    );
  });
}

test("#8220: an explicit --out-dir needs no HOME, and a set HOME keeps the default path", () => {
  assert.equal(withHome(undefined, () => parseArgs(["--out-dir", "out"])).outDir, "out");
  assert.equal(withHome("/home/probe", () => parseArgs([])).outDir, join("/home/probe", "atlas", "meta-quota-export"));
});
