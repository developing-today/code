import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runVoiceLinePipeline } from "../src/rpc.js";
import { runPipeline } from "../src/http.js";
import { FakeD1 } from "./fake-d1.mjs";

const voice = "voice-line-ledger";
const text = (value) => ({ type: "text", value });
const exec = (sql, args = []) => ({ type: "execute", stmt: { sql, args } });

// Oracle: exact-string capability model. Even binding lookup must not happen
// for rejected names, whether the payload would read, write, or batch SQL.
test("only the canonical voice name reaches a binding (oracle: exact-string model)", async () => {
  const manifest = readFileSync(new URL("../wrangler.jsonc", import.meta.url), "utf8");
  const existing = [...manifest.matchAll(/"database_name":\s*"([^"]+)"/g)].map((m) => m[1]);
  assert.ok(existing.includes(voice));
  const names = [
    ...existing.filter((name) => name !== voice),
    undefined, null, false, true, 0, 1, {}, [], [voice], new String(voice),
    "", "VOICE-LINE-LEDGER", "voice_line_ledger", "DB_VOICE_LINE_LEDGER",
    " voice-line-ledger", "voice-line-ledger ", "\tvoice-line-ledger", "voice-line-ledger\n",
    "voice-line-ledger\0", "voice-line-ledger/", "voice-line-ledger-other",
  ];
  // Generated aliases: each individual case change, deletion, separator
  // replacement, and ASCII suffix must also be denied, not normalized.
  for (let i = 0; i < voice.length; i++) {
    names.push(voice.slice(0, i) + voice.slice(i + 1));
    if (voice[i] !== "-") names.push(voice.slice(0, i) + voice[i].toUpperCase() + voice.slice(i + 1));
    else names.push(voice.slice(0, i) + "_" + voice.slice(i + 1));
  }
  for (let code = 0; code < 128; code++) names.push(voice + String.fromCharCode(code));
  let bindingReads = 0;
  let prepares = 0;
  let batches = 0;
  const trap = {
    prepare() { prepares++; throw new Error("SQL must not be prepared"); },
    batch() { batches++; throw new Error("SQL must not be batched"); },
  };
  const env = new Proxy({}, { get() { bindingReads++; return trap; } });
  const bodies = [
    { requests: [exec("SELECT 1")] },
    { requests: [exec("INSERT INTO sessions VALUES ('denied')")] },
    { requests: [exec("BEGIN"), exec("DELETE FROM sessions"), exec("COMMIT")] },
  ];
  for (const name of names) {
    for (const body of bodies) {
      await assert.rejects(runVoiceLinePipeline(env, name, body), /voice-line-ledger only/);
    }
  }
  assert.deepEqual({ bindingReads, prepares, batches }, { bindingReads: 0, prepares: 0, batches: 0 });
});

test("voice schema, write and read roundtrip (oracle: typed Hrana rows over SQLite)", async (t) => {
  const db = new FakeD1();
  t.after(() => db.db.close());
  const env = { DB_VOICE_LINE_LEDGER: db };
  const out = await runVoiceLinePipeline(env, voice, { requests: [
    exec("CREATE TABLE IF NOT EXISTS status_snapshots (kind TEXT NOT NULL, payload TEXT NOT NULL, at TEXT NOT NULL)"),
    exec("INSERT INTO status_snapshots (kind, payload, at) VALUES (?, ?, ?)", [text("queue_state"), text('{"queued":3}'), text("2026-12-06T00:00:00Z")]),
    exec("SELECT payload, at FROM status_snapshots WHERE kind = ? ORDER BY at DESC LIMIT 1", [text("queue_state")]),
    { type: "close" },
  ] });
  assert.deepEqual(out.results.map((r) => r.type), ["ok", "ok", "ok", "ok"]);
  assert.equal(out.results[1].response.result.affected_row_count, 1);
  assert.deepEqual(out.results[2].response.result.rows, [[text('{"queued":3}'), text("2026-12-06T00:00:00Z")]]);
  assert.deepEqual(out.results[3], { type: "ok", response: { type: "close" } });
});

test("missing voice binding fails closed (oracle: rejection without fallback)", async () => {
  const other = { prepare() { assert.fail("must not use another database"); }, batch() { assert.fail("must not use another database"); } };
  await assert.rejects(runVoiceLinePipeline({ DB_FLEET_QUEUE: other }, voice, { requests: [exec("SELECT 1")] }), /unknown database voice-line-ledger/);
});

test("SQL failures remain visible (oracle: Hrana error envelope)", async (t) => {
  const db = new FakeD1();
  t.after(() => db.db.close());
  const out = await runVoiceLinePipeline({ DB_VOICE_LINE_LEDGER: db }, voice, { requests: [exec("SELECT * FROM missing_table")] });
  assert.equal(out.results[0].type, "error");
  assert.equal(out.results[0].error.code, "SQLITE_ERROR");
  assert.match(out.results[0].error.message, /missing_table/);
});

test("general Gateway pipeline retains other-database support (oracle: existing typed result)", async (t) => {
  const db = new FakeD1();
  t.after(() => db.db.close());
  const out = await runPipeline({ DB_FLEET_QUEUE: db }, "fleet-queue", { requests: [exec("SELECT 7 AS n")] });
  assert.deepEqual(out.results[0].response.result.rows, [[{ type: "integer", value: "7" }]]);
});
