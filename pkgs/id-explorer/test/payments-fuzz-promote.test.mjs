import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync,
  symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { generate } from "./payment-fuzz/generate.mjs";
import { generateIntegrated } from "./payment-fuzz/integrated-cases.mjs";
import { measuredCase } from "./payment-fuzz/signed-cases.mjs";
import { failureId, identity, link, promote, readCorpus } from "./payment-fuzz/promote.mjs";

const first = "1".repeat(40), second = "2".repeat(40);
const jsonl = rows => rows.map(row => JSON.stringify(row) + "\n").join("");
const filename = backend => "payment-failures-17-" + backend + ".jsonl";
function failure(seed = 0, backend = "model", commit = first) {
  const sample = backend === "integrated" ? generateIntegrated(seed) : generate(seed);
  return { ...sample, backend, status: "unresolved", observed: { missing: true }, fixes: [], commit };
}
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "fuzz-publish-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const dir = join(root, "untrusted");
  mkdirSync(dir);
  const corpusPath = join(root, "corpus.jsonl");
  const initial = jsonl(readCorpus().filter(row => row.status === "fixture"));
  writeFileSync(corpusPath, initial);
  const env = { RUNNER_TEMP: root, GITHUB_EVENT_NAME: "push", GITHUB_REPOSITORY: "developing-today/code",
    GITHUB_REF: "refs/heads/main", GITHUB_SHA: second, PAYMENT_FUZZ_COMMIT: first };
  const read = () => readFileSync(corpusPath, "utf8");
  const put = (rows, backend = "model") => writeFileSync(join(dir, filename(backend)), jsonl(rows));
  const publish = (at = first) => promote(dir, at, { corpusPath, env });
  return { root, env, dir, corpusPath, initial, put, publish, read };
}

test("#32587 exact unresolved identity across commits, immutable observations and renewed failure history", t => {
  const { root, put, read, publish, initial, env, corpusPath } = fixture(t);
  const a = failure(), same = { ...a, expected: Object.fromEntries(Object.entries(a.expected).reverse()) };
  assert.equal(identity(a), identity(same));
  const id = failureId(a);
  put([a, same]);
  assert.deepEqual(publish(), { added: [id], duplicates: 1 });
  const before = read();
  assert.ok(before.startsWith(initial));
  env.PAYMENT_FUZZ_COMMIT = second;
  put([{ ...a, commit: second }]);
  assert.deepEqual(publish(second), { added: [], duplicates: 1 });
  assert.equal(read(), before);
  link(id, 34000, { corpusPath });
  link(id, 34000, { corpusPath });
  assert.deepEqual(link(id, 34001, { corpusPath, fixed: true }), { id, status: "fixed", fixes: [34000, 34001] });
  link(id, 34002, { corpusPath });
  assert.deepEqual(readCorpus(read()).at(-1), { ...a, id, status: "fixed", fixes: [34000, 34001, 34002] });
  const repeated = failureId({ ...a, commit: second });
  assert.notEqual(repeated, id);
  assert.deepEqual(publish(second), { added: [repeated], duplicates: 0 });
  assert.equal(readCorpus(read()).at(-2).status, "fixed");
  assert.equal(readCorpus(read()).at(-1).status, "unresolved");
  assert.ok(read().startsWith(initial));
  assert.deepEqual(readdirSync(root).sort(), ["corpus.jsonl", "untrusted"]);
});

test("#32587 all synthetic backends admit trusted generated cases, fixture replay and distinct outputs", t => {
  const { put, initial, publish, read, dir } = fixture(t);
  for (const name of ["report.json", "payment-report-1-ledger.json"]) writeFileSync(join(dir, name), "not a case");
  const candidates = [];
  for (const backend of ["model", "ledger", "integrated"]) {
    const rows = Array.from({ length: 12 }, (_, seed) => {
      const sample = failure(seed, backend);
      sample.observed = structuredClone(sample.expected);
      if (backend === "integrated") sample.observed.frozen = !sample.observed.frozen;
      else sample.observed.balances["base:a"] = "-1";
      return sample;
    });
    if (backend === "model") {
      const shared = readCorpus(initial).find(row => !row.backend);
      rows.push({ ...shared, backend, status: "unresolved", commit: first, observed: { threw: "LedgerError" }, fixes: [] });
      rows.push(failure());
    }
    put(rows, backend);
    candidates.push(...rows);
  }
  const result = publish();
  assert.deepEqual(result.added.sort(), candidates.map(failureId).sort());
  assert.equal(result.duplicates, 0);
  assert.equal(readCorpus(read()).length, readCorpus(initial).length + candidates.length);
});

test("#32587 tampering, forged replay, extra fields and command payloads reject the entire artifact", t => {
  const { put, publish, read, initial, dir } = fixture(t);
  const a = failure();
  const attacks = [
    { ...a, commit: second }, { ...a, backend: "ledger" }, { ...a, seed: 97 },
    { ...a, input: { ...a.input, extra: "hidden" } }, { ...a, observed: a.expected },
    { ...a, observed: { threw: "Error: credentials" } }, { ...a, observed: { missing: true, token: "secret" } },
    { ...a, observed: { ...a.expected, journal: [["submit", "$(malicious)"]] } },
    { ...a, observed: { ...a.expected, balances: { "unknown:user": "3" } } },
    { ...a, status: "fixed", fixes: [2] }, { ...a, id: failureId(a) }, { ...a, fixes: [2] },
    { ...a, kind: "[bad]" }, { ...a, ignored: "\n::error::payload" },
  ];
  for (const row of attacks) {
    put([failure(1), row]);
    assert.throws(publish);
    assert.equal(read(), initial);
  }
  for (const data of ["not-json", "", jsonl([a]).replace('{"version"', '{"version":2,"version"'),
    jsonl([a]).replace('{"version"', '{"__proto__":{},"version"'), "x".repeat(131073)]) {
    writeFileSync(join(dir, filename("model")), data);
    assert.throws(publish);
    assert.equal(read(), initial);
  }
  const integrated = failure(1, "integrated");
  integrated.input.actor = "unrecognized";
  put([a]);
  put([integrated], "integrated");
  assert.throws(publish);
  assert.equal(read(), initial);
});

test("#32587 corrupt prior records and unsafe fix references cannot overwrite the permanent corpus", t => {
  const { corpusPath, put, publish, read } = fixture(t);
  const a = failure();
  put([a]);
  const { added: [id] } = publish();
  const prior = read();
  for (const pr of [0, -1, "1", 1.5, Number.MAX_SAFE_INTEGER + 1]) assert.throws(() => link(id, pr, { corpusPath }));
  assert.throws(() => link("0".repeat(64), 1, { corpusPath }));
  assert.equal(read(), prior);
  const invalid = prior.replace('{"missing":true}', '{"threw":"Error"}');
  assert.notEqual(invalid, prior);
  writeFileSync(corpusPath, invalid);
  assert.throws(publish, /invalid payment corpus/);
  assert.throws(() => link(id, 7, { corpusPath, fixed: true }));
  assert.equal(read(), invalid);
});

test("#32587 no automatic WIP publication, no symlinks or files outside the extracted run", t => {
  const { env, dir, root, corpusPath, put, publish, read, initial } = fixture(t);
  put([failure()]);
  for (const change of [{ PAYMENT_FUZZ_SIGNIFICANT_WIP: first }, { GITHUB_EVENT_NAME: "pull_request" }, { GITHUB_REF: "refs/heads/wip" },
    { GITHUB_REPOSITORY: "other/code" }, { PAYMENT_FUZZ_COMMIT: second }, { GITHUB_EVENT_NAME: "workflow_dispatch" },
    { GITHUB_EVENT_NAME: "workflow_dispatch", PAYMENT_FUZZ_SIGNIFICANT_WIP: second }])
    assert.throws(() => promote(dir, first, { env: { ...env, ...change }, corpusPath }));
  assert.throws(() => promote(root, first, { env, corpusPath }));
  symlinkSync(corpusPath, join(dir, filename("ledger")));
  assert.throws(publish);
  rmSync(join(dir, filename("ledger")));
  const alias = join(root, "alias");
  symlinkSync(dir, alias);
  assert.throws(() => promote(alias, first, { env, corpusPath }));
  assert.equal(read(), initial);
  env.GITHUB_EVENT_NAME = "workflow_dispatch";
  env.PAYMENT_FUZZ_SIGNIFICANT_WIP = first;
  assert.equal(publish().added.length, 1);
});

test("#32587 manual verification of main records only the exact main SHA unless explicitly opted in", t => {
  const { env, put, publish } = fixture(t);
  env.GITHUB_EVENT_NAME = "workflow_dispatch";
  env.PAYMENT_FUZZ_SIGNIFICANT_WIP = "";
  put([failure()]);
  assert.throws(() => publish());
  env.GITHUB_SHA = first;
  assert.equal(publish().added.length, 1);
});

test("#32587 publisher CLI writes only its trusted corpus and returns safe machine-readable IDs", t => {
  const { root, dir, env, put, read } = fixture(t);
  for (const module of ["promote.mjs", "generate.mjs", "integrated-cases.mjs", "signed-cases.mjs"])
    copyFileSync(new URL("./payment-fuzz/" + module, import.meta.url), join(root, module));
  const run = (...args) => spawnSync(process.execPath, [join(root, "promote.mjs"), ...args],
    { shell: false, encoding: "utf8", env });
  const sample = failure();
  put([sample]);
  const promoted = run(dir, first), id = failureId(sample);
  assert.equal(promoted.status, 0, promoted.stderr);
  assert.deepEqual(JSON.parse(promoted.stdout), { added: [id], duplicates: 0 });
  assert.notEqual(run("--link", id, "17;exit").status, 0);
  assert.notEqual(run("--link", id, "17", "--unknown").status, 0);
  const linked = run("--link", id, "17", "--fixed");
  assert.equal(linked.status, 0, linked.stderr);
  assert.deepEqual(JSON.parse(linked.stdout), { id, status: "fixed", fixes: [17] });
  assert.equal(readCorpus(read()).at(-1).id, id);
});

test("#32971 trusted promotion recomputes signed inputs and rejects altered or free-form evidence", t => {
  const { put, publish, read } = fixture(t);
  const sample = measuredCase(2051);
  const observed = structuredClone(sample.expected);
  observed.signed.balances[3] = "0";
  const row = { ...sample, backend: "integrated", commit: first, status: "unresolved", fixes: [], observed };
  const forged = structuredClone(row);
  forged.input.signed.amount = "100000";
  put([forged], "integrated");
  assert.throws(() => publish());
  const privateText = structuredClone(row);
  privateText.observed.signed.journal.push("private value");
  put([privateText], "integrated");
  assert.throws(() => publish());
  put([row], "integrated");
  assert.deepEqual(publish(), { added: [failureId(row)], duplicates: 0 });
  assert.deepEqual(readCorpus(read()).at(-1).observed, observed);
});
