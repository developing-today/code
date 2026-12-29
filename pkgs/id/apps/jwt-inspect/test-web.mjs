// Run with Node after web/build.sh. Expected views come from Node's own
// base64url, JSON.parse and JSON.stringify, and Date for the calendar.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/jwt-inspect-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const b64 = text => Buffer.from(text).toString("base64url");
const pretty = text => JSON.stringify(JSON.parse(text), null, 2).split("\n");
const day = s => new Date(s * 1000).toISOString().slice(0, 10);
const clock = s => new Date(s * 1000).toISOString().slice(11, 19);
const unit = (n, name) => (n === 1 ? "1 " + name : n + " " + name + "s");
function span(a, b) {
  const gap = Math.abs(a - b);
  if (gap >= 86400) return unit(Math.floor(gap / 86400), "day");
  if (gap >= 3600) return unit(Math.floor(gap / 3600), "hour");
  if (gap >= 60) return unit(Math.floor(gap / 60), "minute");
  return unit(gap, "second");
}
const MEANING = { iss: "issuer", sub: "subject", aud: "audience", exp: "expiry", nbf: "not before", iat: "issued at", jti: "token ID" };
function claim(key, value, now) {
  const label = key + " (" + MEANING[key] + ")";
  if (!["exp", "nbf", "iat"].includes(key)) return label + ": " + (typeof value === "string" ? value : JSON.stringify(value));
  const at = "at " + clock(value) + " UTC";
  if (key === "exp") return label + ": " + (now >= value ? "expired " + day(value) + ", " + span(value, now) + " ago; " + at : "expires " + day(value) + ", not yet expired; " + at + ", in " + span(value, now));
  if (key === "nbf") return label + ": " + (now >= value ? "valid from " + day(value) + ", already valid; " + at : "valid from " + day(value) + ", not yet valid; " + at + ", in " + span(value, now));
  return label + ": " + (value > now ? "issued " + day(value) + ", which is after now; " + at : "issued " + day(value) + ", " + span(value, now) + " ago; " + at);
}
function expected(header, payload, sigBytes, now) {
  const claims = Object.keys(MEANING).filter(k => k in payload).map(k => claim(k, payload[k], now));
  const sig = sigBytes === 0 ? "Signature: none" : "Signature: " + sigBytes + " bytes, NOT verified";
  return ["Header", ...pretty(JSON.stringify(header)), "Payload", ...pretty(JSON.stringify(payload)), "Claims", ...claims, sig];
}
let checked = 0;
function check(now, header, payload, sigBytes) {
  const token = b64(JSON.stringify(header)) + "." + b64(JSON.stringify(payload)) + "." + Buffer.alloc(sigBytes, 7).toString("base64url");
  app.update(1, "now " + now);
  app.update(1, "decode " + token);
  const records = app.records();
  assert.equal(records.ok, true, token + ": " + records.message);
  assert.deepEqual(records.lines, expected(header, payload, sigBytes, now), token);
  const saved = app.snapshot();
  app.update(1, "reset");
  app.restore(saved);
  assert.deepEqual(app.records().lines, records.lines);
  assert.equal(app.records().message, records.message);
  checked++;
}
// The issue's worked example.
app.update(1, "example");
assert.ok(app.records().lines.includes("exp (expiry): expires 2030-01-01, not yet expired; at 00:00:00 UTC, in 1113 days"));
check(1797292800, { alg: "HS256", typ: "JWT" }, { sub: "1234567890", name: "John Doe", iat: 1516239022, exp: 1893456000 }, 32);
// Times on both sides of now, every gap unit, and nested claims.
const now = 1797292800;
for (const delta of [-86400 * 400, -86401, -3600, -61, -1, 0, 1, 59, 60, 3599, 3600, 86399, 86400, 86400 * 3000]) {
  check(now, { alg: "RS256", kid: "k1" }, { iss: "https://issuer.example", aud: ["a", "b"], exp: now + delta, nbf: now + delta, iat: now - delta + 5, jti: "x\"y", ctx: { roles: ["admin"], n: [] } }, 256);
}
for (let t = 0; t < 253402300800; t += 7777777777) check(t, { alg: "ES256" }, { exp: t, iat: Math.max(0, t - 1000) }, 64);
check(now, { alg: "none" }, { sub: "café ☕" }, 0);
// A bad payload names its first bad character and keeps the view.
app.update(1, "example");
const before = app.records().lines;
const head = b64('{"alg":"HS256"}');
app.update(1, "decode " + head + ".eyJzdWIi!iIxIn0.sig");
assert.equal(app.records().ok, false);
assert.equal(app.records().message, "ERROR: The payload (part 2) is not base64url: it cannot contain '!' at position 9 (character " + (head.length + 10) + " of the token).");
assert.deepEqual(app.records().lines, before);
// Arcade challenge: lab oracle locked (ERROR), hint debt, recorded quit.
app.update(1, "reset");
app.update(1, "challenge");
let game = app.records().challenge;
assert.equal(game.on, true);
assert.equal(game.round, 1);
assert.equal(game.goal, 400);
assert.equal(game.buttons, "[hint] [quit] [help] [reset]");
assert.equal(game.grade, "F");
assert.equal(game.relief, false);
app.update(1, "DECODE " + b64('{"alg":"none"}') + ".e30.");
assert.equal(app.records().ok, false);
assert.ok(app.records().message.startsWith("ERROR: Lab is locked"));
app.update(1, "hint");
assert.equal(app.records().challenge.debt, 25);
app.update(1, "quit");
game = app.records().challenge;
assert.equal(game.on, false);
assert.equal(game.quits, 1);
assert.equal(game.debt, 25);
const savedGame = app.snapshot();
app.update(1, "reset");
app.restore(savedGame);
assert.deepEqual(app.records().challenge, game);
console.log("Verified", checked, "tokens against Node's base64url, JSON.stringify and Date");
