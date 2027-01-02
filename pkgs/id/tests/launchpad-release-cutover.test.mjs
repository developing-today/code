// Run with `node --test pkgs/id/tests/launchpad-release-cutover.test.mjs`.
// The gate is the checked-in workflow step. Git ancestry is real, while the
// mutable alias, running image, Worker and catalog are local observations
// supplied by a fixture. No credentials, network or release commands.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

const checkout = new URL("../../../", import.meta.url);
const workflow = readFileSync(new URL(".github/workflows/id-explorer-deploy.yml", checkout), "utf8");
const explorer = fileURLToPath(new URL("pkgs/id-explorer/", checkout));
const inspector = fileURLToPath(new URL("pkgs/id/scripts/verify-explorer-release-pair.py", checkout));
const marker = "\n      - name: Check release order inside the publisher lock\n";
const gateBlock = workflow.split(marker)[1]?.split("\n      - name: ")[0];
assert.ok(gateBlock, "publishing order gate is present");
const gate = gateBlock.split("\n        run: |\n")[1];
assert.ok(gate, "publishing order gate has a shell body");

const shell = [
  'node() { [[ "$1" == --input-type=module && "$2" == -e ]] || return 80; command node "$1" "$2" "$STUB_FETCH $3"; }',
  'gh() {',
  '  [[ "$*" == "api repos/owner/repo/compare/$LIVE...$GITHUB_SHA?per_page=1 --jq .status" ]] || return 81',
  '  if [[ "$COMPARE_RESPONSE" == unavailable ]]; then echo "comparison unavailable" >&2; return 1; fi',
  '  if git -C "$HISTORY" merge-base --is-ancestor "$LIVE" "$GITHUB_SHA"; then echo ahead;',
  '  elif git -C "$HISTORY" merge-base --is-ancestor "$GITHUB_SHA" "$LIVE"; then echo behind;',
  '  else echo diverged; fi',
  '}',
  gate,
].join("\n");

const digest = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
const fixtureEnv = { PATH: process.env.PATH, GIT_CONFIG_NOSYSTEM: "1" };

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "id-release-cutover-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const history = join(root, "history");
  function git(...args) {
    const result = spawnSync("git", ["-C", root, ...args], {
      encoding: "utf8", env: { ...fixtureEnv, HOME: root, GIT_CONFIG_GLOBAL: "/dev/null" },
    });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  }
  git("init", "--quiet", "--initial-branch=main", history);
  function commit(file, body) {
    writeFileSync(join(history, file), body);
    git("-C", history, "add", file);
    git("-C", history, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.test",
        "commit", "--quiet", "-m", body);
    return git("-C", history, "rev-parse", "HEAD");
  }
  const make = revision => ({
    revision, image: digest("isolated image " + revision), catalog: digest("local catalog " + revision),
  });
  const base = make(commit("app", "base"));
  const a = make(commit("app", "first"));
  const b = make(commit("app", "second"));
  const docs = commit("README.md", "docs-only push");
  git("-C", history, "switch", "--quiet", "--create", "side", base.revision);
  const divergent = make(commit("app", "different release history"));
  git("-C", history, "switch", "--quiet", "main");

  const output = join(root, "gate-output");
  const readback = join(root, "readback.json");
  let live = base;
  let alias = base.image;

  function arrive(candidate, { unavailable = false, malformed = false, unordered = false, compareUnavailable = false, manual = false, rollback = false } = {}) {
    // Even a stale build can change a mutable tag before the publisher gate.
    alias = candidate.image;
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", shell], {
      cwd: explorer, encoding: "utf8", env: {
        ...fixtureEnv, HOME: root, HISTORY: history, GITHUB_OUTPUT: output,
        GITHUB_STEP_SUMMARY: join(root, "summary"), GITHUB_EVENT_NAME: manual ? "workflow_dispatch" : "push",
        GITHUB_REF: "refs/heads/main", ALLOW_ROLLBACK: String(rollback),
        GITHUB_REPOSITORY: "owner/repo", GITHUB_SHA: candidate.revision, LIVE: live.revision,
        COMPARE_RESPONSE: compareUnavailable ? "unavailable" : "valid",
        LIVE_RESPONSE: unavailable ? "unavailable" : malformed ? "malformed" : "valid",
        STUB_FETCH: 'globalThis.fetch = async url => { if (url !== "https://id-launchpad.developing-today.workers.dev/version") throw Error("unexpected request"); if (process.env.LIVE_RESPONSE === "unavailable") return new Response(null, {status:503}); return Response.json({version:process.env.LIVE_RESPONSE === "malformed" ? "not-a-sha" : process.env.LIVE}); };',
      },
    });
    if (unavailable || malformed || unordered || compareUnavailable) {
      assert.equal(result.status, 1, result.stderr);
      if (unordered) assert.match(result.stdout, /Cannot establish release order/);
      if (compareUnavailable) assert.match(result.stderr, /comparison unavailable/);
      assert.equal(readFileSync(output, "utf8"), "");
      return "blocked";
    }
    assert.equal(result.status, 0, result.stderr);
    const decision = readFileSync(output, "utf8").trim();
    assert.match(decision, /^publish=(true|false)$/);
    if (decision === "publish=true") live = candidate;
    return decision;
  }

  function check(expected, overrides = {}, status = 0) {
    writeFileSync(readback, JSON.stringify({
      worker_revision: live.revision, image_revision: live.revision,
      image_ref: "local.invalid/explorer@" + live.image,
      catalog_revision: live.revision, catalog_digest: live.catalog,
      mutable_alias_digest: alias, ...overrides,
    }));
    const result = spawnSync("python3", [inspector, expected.revision, expected.image,
      expected.catalog, readback], { encoding: "utf8", env: fixtureEnv });
    assert.equal(result.status, status, result.stderr);
    if (status === 2) {
      assert.equal(result.stdout, "");
      return result.stderr.trim();
    }
    return JSON.parse(result.stdout);
  }
  return { a, b, docs, divergent, arrive, check };
}

test("first release remains eligible after a newer docs-only commit, then advances", t => {
  const { a, b, docs, arrive, check } = fixture(t);
  assert.notEqual(docs, b.revision);
  assert.equal(arrive(a), "publish=true");
  assert.equal(check(a).match, true);
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b).match, true);
});

test("the older late build cannot replace the released image, Worker or catalog", t => {
  const { a, b, arrive, check } = fixture(t);
  assert.equal(arrive(b), "publish=true");
  assert.equal(arrive(a), "publish=false");
  const report = check(b);
  assert.equal(report.match, true);
  assert.equal(report.alias_matches_pinned_image, false);
});

test("a late manual dispatch needs explicit rollback and a proven ancestor, including retries", t => {
  const { a, b, divergent, arrive, check } = fixture(t);
  const manual = { manual: true };
  const approved = { ...manual, rollback: true };
  assert.equal(arrive(b), "publish=true");
  assert.equal(arrive(a, manual), "publish=false");
  assert.equal(arrive(a, { rollback: true }), "publish=false");
  assert.equal(arrive(divergent, { ...approved, unordered: true }), "blocked");
  assert.equal(arrive(a, { ...approved, unavailable: true }), "blocked");
  assert.equal(arrive(a, { ...approved, compareUnavailable: true }), "blocked");
  assert.equal(check(b).match, true);
  assert.equal(arrive(a, approved), "publish=true");
  assert.equal(arrive(a, manual), "publish=true");
  assert.equal(check(a).match, true);
  assert.equal(arrive(b, manual), "publish=true");
  assert.equal(check(b).match, true);
});

test("a mixed image or catalog is not a coherent readback", t => {
  const { a, b, arrive, check } = fixture(t);
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b, { worker_revision: a.revision }, 1).checks.worker_revision, false);
  const staleImage = check(b, { image_ref: "local.invalid/explorer@" + a.image }, 1);
  assert.equal(staleImage.checks.image_digest, false);
  const staleCatalog = check(b, { catalog_revision: a.revision, catalog_digest: a.catalog }, 1);
  assert.equal(staleCatalog.checks.catalog_revision, false);
  assert.equal(staleCatalog.checks.catalog_digest, false);
});

test("the release gate refuses unavailable or malformed live revisions, then recovers", t => {
  const { a, b, arrive, check } = fixture(t);
  assert.equal(arrive(a), "publish=true");
  for (const condition of [{ unavailable: true }, { malformed: true }]) {
    assert.equal(arrive(b, condition), "blocked");
    const prior = check(a);
    assert.equal(prior.match, true);
    assert.equal(prior.alias_matches_pinned_image, false);
  }
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b).match, true);
});

test("the automatic release gate refuses divergent history and allows an exact retry", t => {
  const { b, divergent, arrive, check } = fixture(t);
  assert.equal(arrive(b), "publish=true");
  assert.equal(arrive(divergent, { unordered: true }), "blocked");
  const unchanged = check(b);
  assert.equal(unchanged.match, true);
  assert.equal(unchanged.alias_matches_pinned_image, false);
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b).match, true);
  assert.equal(check(b).alias_matches_pinned_image, true);
});

test("no release decision is written if ancestry comparison is temporarily unavailable", t => {
  const { a, b, arrive, check } = fixture(t);
  assert.equal(arrive(a), "publish=true");
  assert.equal(arrive(b, { compareUnavailable: true }), "blocked");
  const unchanged = check(a);
  assert.equal(unchanged.match, true);
  assert.equal(unchanged.alias_matches_pinned_image, false);
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b).match, true);
});

test("a matching mutable alias cannot stand in for the running image digest", t => {
  const { b, arrive, check } = fixture(t);
  assert.equal(arrive(b), "publish=true");
  assert.equal(check(b).alias_matches_pinned_image, true);
  assert.match(check(b, { image_ref: "local.invalid/explorer:v1" }, 2), /digest-pinned image/);
  assert.match(check(b, { image_ref: undefined }, 2), /incomplete release readback/);
  assert.equal(check(b).match, true);
});
