import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { matchesGlob } from "node:path";
import { tmpdir } from "node:os";
import { test } from "node:test";
import { compareReleaseCensus, parseArgs, runCensus } from "../release-census.mjs";

const workflow = readFileSync(
  new URL("../../../.github/workflows/id-explorer-deploy.yml", import.meta.url),
  "utf8",
);
const publicWorker = readFileSync(
  new URL("../src/public.ts", import.meta.url),
  "utf8",
);

const publisher = workflow.split("\n  publish:\n")[1].split("\n  deploy:\n")[0];
const stepShell = name => publisher.split("\n      - name: ")
  .find(step => step.startsWith(name + "\n")).split("\n        run: |\n")[1];

test("oracle: validation branches can build without publishing images or releasing Launchpad", () => {
  for (const job of ["image", "publish"]) {
    const definition = workflow.split("\n  " + job + ":\n")[1].split("\n    steps:")[0];
    assert.deepEqual(
      definition.split("\n").filter(line => line.startsWith("    if:")),
      ["    if: github.event_name != 'workflow_dispatch' || github.ref == 'refs/heads/main'"],
      job,
    );
  }
  assert.ok(workflow.includes("needs.publish.outputs.released == 'true'"));
  assert.ok(!workflow.includes("npm install --no-save --no-audit --no-fund playwright-core@"));
});

test("oracle: public browser shards and asset assembly use the standard Nix cache", () => {
  for (const name of ["browser-modules", "apps"]) {
    const job = workflow.split("\n  " + name + ":\n")[1].split(/\n  [a-z-]+:\n/)[0];
    const installers = job.split("\n      - ").filter(step => step.includes("DeterminateSystems/nix-installer-action@"));
    assert.equal(installers.length, 1, name);
    assert.match(installers[0], /^          determinate: false$/m, name);
    assert.doesNotMatch(installers[0], /^ +flakehub: true/m, name);
  }
});

test("oracle: the staged browser gate fails on absent assets, skipped cases or runner failure", t => {
  const apps = workflow.split("\n  apps:\n")[1].split("\n  publish:\n")[0];
  const stage = apps.indexOf("ID_BROWSER_SHARDS=1 bash build-starter.sh");
  const gate = apps.indexOf("bash test/staged-release.sh");
  const journeys = apps.indexOf("\n            node test/public-browser.mjs\n");
  const realms = apps.indexOf("\n            node test/realms-browser.mjs\n");
  assert.ok(stage >= 0 && gate > stage && journeys > gate && realms > journeys && realms < apps.indexOf("name: id-browser-apps"));
  assert.equal(apps.match(/node test\/realms-browser\.mjs/g)?.length, 1, "one full Realms browser run per release");

  const dir = mkdtempSync(tmpdir() + "/release-gate-");
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const script = readFileSync(new URL("./staged-release.sh", import.meta.url), "utf8");
  const write = (name, body = "fixture") => {
    mkdirSync(dir + "/" + name.slice(0, name.lastIndexOf("/")), { recursive: true });
    writeFileSync(dir + "/" + name, body, { mode: 0o755 });
  };
  write("test/staged-release.sh", script);
  write("bin/node", `#!/usr/bin/env bash
set -eu
[[ -s "$LIVE_WASM" && -s "$ID_OWNED_PLAYER/catalog.json" && -s "$ID_BROTLI_WASM" ]]
printf '%s\\n' "$@" > executed.list
echo "# tests $TESTS"
echo "# skipped $SKIPS"
echo "# todo 0"
exit "$STATUS"
`);
  let total = 1;
  const attempt = (skips, status = 0, ...args) => spawnSync("bash", ["test/staged-release.sh", ...args], {
    cwd: dir,
    env: { ...process.env, PATH: dir + "/bin:" + process.env.PATH, CHROME_BIN: dir + "/bin/node",
      TESTS: String(total), SKIPS: String(skips), STATUS: String(status) },
  });
  const run = (...args) => attempt(...args).status;
  for (const invalid of ["--unknown", "stray", "--flag=value"]) {
    const failure = attempt(0, 0, invalid);
    assert.equal(failure.status, 2);
    assert.ok(failure.stderr.toString().includes(invalid));
    assert.doesNotMatch(failure.stderr.toString(), /Missing or empty release test input/);
  }
  write("built/try/player/catalog.json");
  write("built/try/live/driftline.wasm");
  write("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
  for (const id of ["checklist", "connect-four", "launchpad"]) write("built/try/player/apps/" + id + "-web.wasm");
  assert.equal(run(0), 1);
  write("built/try/player/apps/reversi-web.wasm");
  assert.equal(run(0), 1, "CHIP-8 must use the staged Roc build");
  write("built/try/player/apps/chip8-web.wasm");
  total = 0;
  assert.equal(run(0), 1, "an empty suite cannot pass");
  total = "1 incomplete";
  assert.equal(run(0), 1, "reject a malformed count even with zero skips");
  total = 1;
  assert.equal(run(1), 1);
  assert.equal(run(0, 7), 7);
  assert.equal(run(0), 0);
  const files = readFileSync(dir + "/executed.list", "utf8").trim().split("\n");
  for (const file of [
    "platforms/test/system-console.test.mjs", "platforms/test/vm-replay.test.mjs",
    "platforms/test/issue-32083-browser.test.mjs", "platforms/e2e/tier4/01-browser-chip8-player.test.mjs",
    "test/mail-panel-browser.mjs",
  ]) assert.equal(files.filter(name => name === file).length, 1, file);
});

test("oracle: only pending push builds coalesce, active builds and explicit releases are independent", () => {
  const top = workflow.split("\njobs:\n")[0];
  assert.ok(top.includes("group: id-launchpad-build-${{ github.event_name == 'push' && 'main' || github.run_id }}"));
  assert.match(top, /\nconcurrency:\n  group: [^\n]+\n  cancel-in-progress: false\n/);
  assert.doesNotMatch(top, /\n  queue: max/);
});

test("oracle: a stalled shard checkout cannot consume the browser compiler budget", () => {
  const shards = workflow.split("\n  browser-modules:\n")[1].split("\n  apps:\n")[0];
  assert.match(shards, /\n    timeout-minutes: 120\n/);
  const checkout = shards.split("\n      - uses: actions\/checkout@")[1].split("\n      - ")[0];
  assert.match(checkout, /^[0-9a-f]{40}[^\n]*\n        timeout-minutes: 5(?:\n|$)/);
  assert.doesNotMatch(checkout, /continue-on-error/);
  const compile = shards.split("\n      - name: Compile browser modules\n")[1].split("\n      - ")[0];
  assert.doesNotMatch(compile, /timeout-minutes/);
});

test("oracle: the release candidate measures payments alone and gates on every Node test exactly once", t => {
  const candidate = workflow.split("\n  candidate:\n")[1].split("\n  image:\n")[0];
  const step = candidate.split("      - name: Check source before compiling the catalog\n")[1]
    .split("\n        run: |\n")[1].split("\n      - name: ")[0];
  const dir = mkdtempSync(tmpdir() + "/release-tests-");
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const payment = "test/payment-fuzz.test.mjs";
  const others = ["test/alpha.test.mjs", "test/payment-fuzz-extra.test.mjs", "test/with spaces.test.mjs",
    "super/payment-fuzz.test.mjs", "../id/peer-explorer/view.test.ts",
    "platforms/diagnostics-panel.test.mjs", "platforms/e2e/live/test_live_deployment_e2e_cli.test.mjs"];
  const cwd = dir + "/explorer";
  for (const file of [payment, ...others, "test/helper.mjs"]) {
    const path = cwd + "/" + file;
    mkdirSync(path.slice(0, path.lastIndexOf("/")), { recursive: true });
    writeFileSync(path, "");
  }
  // Record argument boundaries without running the repository's build or tests.
  const shell = [
    'python3() { :; }',
    'bash() { :; }',
    'node() {',
    '  if [[ $1 == --check ]]; then return 0; fi',
    '  printf "%s\\n" "$@" "END"',
    '  [[ $3 != "$FAIL" ]]',
    '}',
    step,
  ].join("\n");
  const flags = ["--experimental-transform-types", "--test"];
  for (const fail of ["", payment, others[0]]) {
    const result = spawnSync("bash", ["-c", shell], {
      cwd, encoding: "utf8", env: { PATH: process.env.PATH, LC_ALL: "C", FAIL: fail },
    });
    assert.equal(result.status, fail ? 1 : 0, result.stderr);
    assert.deepEqual(result.stdout.trimEnd().split("\n"), [...flags, payment, "END", ...flags, ...others, "END"]);
  }
});

test("oracle: build output, ancestry check, publish and census stay in the same order", () => {
  const build = workflow.split("\n  apps:\n")[1].split("\n  publish:\n")[0];
  assert.match(build, /name: id-browser-apps\n          path: pkgs\/id-explorer\/built/);
  assert.doesNotMatch(build, /concurrency:|wrangler\.launchpad/);
  assert.match(publisher, /needs: apps/);
  assert.match(publisher, /concurrency:\n      group: id-launchpad-public-publisher\n      cancel-in-progress: false\n      queue: max/);
  assert.match(publisher, /name: id-browser-apps\n          path: pkgs\/id-explorer\/built/);
  assert.match(publisher, /id: order\n        if: env\.CLOUDFLARE_ACCOUNT_ID != ''/);
  assert.ok(publisher.indexOf("id: order") < publisher.indexOf("id: launchpad"));
  assert.match(workflow, /needs: \[image, apps, publish\]\n    if: .*needs\.publish\.outputs\.released == 'true'/);
});

test("oracle: the publisher refuses any missing or empty game and peer asset", () => {
  const dir = mkdtempSync(tmpdir() + "/launchpad-assets-");
  try {
    const shell = 'python3() { [[ "$*" == "catalog.py --write" ]]; }\n' +
      stepShell("Require the tested Launchpad assets");
    const paths = ["player/catalog.json", "realms/realm.wasm", "garden/rules.wasm",
      "sprites/index.html", "sprites/studio.mjs", "sprites/studio.css",
      "sprites/sdk.mjs", "sprites/url-reader.mjs", "sprites/picker.css", "sprites/kenney/catalog.json",
      "sprites/pilot.mjs", "sprites/account.mjs", "sprites/assets/catalog.json",
      "sprites/assets/tiny-town/town.png", "player/apps/sprite-studio-web.wasm",
      ...["worker.mjs", "relays.mjs", "web.mjs", "web.wasm"].map(file => "player/club/iroh-" + file)];
    const run = () => spawnSync("bash", ["-c", shell], {cwd: dir}).status;
    for (const path of paths) {
      const file = dir + "/built/try/" + path;
      mkdirSync(file.slice(0, file.lastIndexOf("/")), { recursive: true });
      writeFileSync(file, "fixture");
    }
    assert.equal(run(), 0);
    for (const path of paths) {
      const file = dir + "/built/try/" + path;
      writeFileSync(file, "");
      assert.equal(run(), 1, path);
      rmSync(file);
      assert.equal(run(), 1, path);
      writeFileSync(file, "fixture");
    }
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});

test("oracle: stale publication requires an explicit manual main rollback to a verified ancestor", () => {
  assert.match(workflow, /allow_rollback:\n        description: [^\n]+\n        type: boolean\n        required: false\n        default: false/);
  assert.ok(publisher.includes("ALLOW_ROLLBACK: ${{ github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.allow_rollback }}"));
  const dir = mkdtempSync(tmpdir() + "/launchpad-order-");
  // Run the workflow's actual gate and version reader, with no network or credentials.
  const shell = [
    'node() {',
    '  [[ "$1" == --input-type=module && "$2" == -e ]] || return 80',
    '  command node "$1" "$2" "$STUB_FETCH $3"',
    '}',
    'gh() {',
    '  [[ "$*" == "api repos/owner/repo/compare/$LIVE...$GITHUB_SHA?per_page=1 --jq .status" ]] || return 81',
    '  [[ "$RELATION" != unavailable ]] || return 82',
    '  echo "$RELATION"',
    '}',
    stepShell("Check release order inside the publisher lock"),
  ].join("\n");
  const output = dir + "/out";
  function decide(live, candidate, relation, event = "push", rollback = "", ref = "refs/heads/main") {
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", shell], {
      cwd: new URL("..", import.meta.url),
      encoding: "utf8",
      env: {
        PATH: process.env.PATH, GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: dir + "/summary",
        GITHUB_EVENT_NAME: event, GITHUB_REPOSITORY: "owner/repo", GITHUB_SHA: candidate,
        LIVE: live, RELATION: relation, ALLOW_ROLLBACK: rollback, GITHUB_REF: ref,
        STUB_FETCH: 'globalThis.fetch = async url => { if (url !== "https://id-launchpad.developing-today.workers.dev/version" || process.env.LIVE === "offline") throw Error("unavailable"); return Response.json({version:process.env.LIVE}); };',
      },
    });
    const decision = readFileSync(output, "utf8").trim();
    if (result.status !== 0) {
      assert.equal(decision, "");
      return "blocked";
    }
    return decision;
  }
  try {
    const [base, a, b] = ["0", "a", "b"].map(c => c.repeat(40));
    // A later unrelated push to main must not disqualify either candidate.
    assert.equal(decide(base, a, "ahead"), "publish=true");
    assert.equal(decide(a, b, "ahead"), "publish=true");
    assert.equal(decide(base, b, "ahead"), "publish=true");
    assert.equal(decide(b, a, "behind"), "publish=false");
    assert.equal(decide(b, b, "unavailable"), "publish=true");
    for (const relation of ["unavailable", "diverged", "", "unexpected"])
      assert.equal(decide(b, a, relation), "blocked");
    for (const invalid of ["offline", "", "abc", a + "/bad"])
      assert.equal(decide(invalid, b, "ahead"), "blocked");
    assert.equal(decide(b, a, "ahead", "pull_request"), "blocked");
    for (const event of ["push", "release", "workflow_dispatch"]) {
      assert.equal(decide(a, b, "ahead", event), "publish=true");
      assert.equal(decide(a, a, "unavailable", event), "publish=true");
      for (const flag of ["", "false", "TRUE", "1"]) assert.equal(decide(b, a, "behind", event, flag), "publish=false");
      assert.equal(decide(b, a, "behind", event, "true"), event === "workflow_dispatch" ? "publish=true" : "publish=false");
    }
    for (const flag of ["false", "true"]) {
      assert.equal(decide(b, a, "behind", "workflow_dispatch", flag, "refs/heads/feature"), "blocked");
      assert.equal(decide(b, "bad", "ahead", "workflow_dispatch", flag), "blocked");
      for (const live of ["offline", "bad"]) assert.equal(decide(live, a, "behind", "workflow_dispatch", flag), "blocked");
      for (const relation of ["unavailable", "diverged", "identical", ""])
        assert.equal(decide(b, a, relation, "workflow_dispatch", flag), "blocked");
    }
  } finally {
    rmSync(dir, {recursive:true, force:true});
  }
});

test("oracle: a late Worker deploy waits on the same non-replacing queue and rechecks the live release", t => {
  const deploy = workflow.split("\n  deploy:\n")[1].split("\n  android:\n")[0];
  for (const job of [publisher, deploy]) {
    assert.match(job, /concurrency:\n      group: id-launchpad-public-publisher\n      cancel-in-progress: false\n      queue: max/);
  }
  const marker = "      - name: Check the live Launchpad before releasing the Worker\n";
  const step = deploy.split(marker)[1].split("\n      - name: ")[0];
  assert.match(step, /id: current/);
  assert.ok(deploy.indexOf(marker) < deploy.indexOf("      - name: Release the Worker"));
  assert.match(deploy, /- name: Release the Worker\n        if: steps\.current\.outputs\.publish == 'true'/);
  const shell = [
    'node() { [[ "$1" == --input-type=module && "$2" == -e ]] || return 80; command node "$1" "$2" "$STUB_FETCH $3"; }',
    step.split("\n        run: |\n")[1],
  ].join("\n");
  const dir = mkdtempSync(tmpdir() + "/launchpad-worker-order-");
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const sha = "a".repeat(40);
  for (const [live, expected] of [[sha, "publish=true"], ["b".repeat(40), "publish=false"], ["offline", ""], ["bad", ""]]) {
    const output = dir + "/out";
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", shell], {
      cwd: new URL("..", import.meta.url), encoding: "utf8",
      env: {
        PATH: process.env.PATH, GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: dir + "/summary",
        GITHUB_SHA: sha, LIVE: live, GITHUB_EVENT_NAME: "workflow_dispatch", ALLOW_ROLLBACK: "true",
        STUB_FETCH: 'globalThis.fetch = async url => { if (url !== "https://id-launchpad.developing-today.workers.dev/version" || process.env.LIVE === "offline") throw Error("unavailable"); return Response.json({version:process.env.LIVE}); };',
      },
    });
    assert.equal(result.status === 0, !!expected, result.stderr);
    assert.equal(readFileSync(output, "utf8").trim(), expected);
  }
});

function launchpadReleaseStep() {
  const name = "      - name: Enable the community store and private package storage\n";
  const start = workflow.indexOf(name);
  assert.notEqual(start, -1, "the automatic launchpad release step exists");
  const end = workflow.indexOf("\n      - name:", start + name.length);
  return workflow.slice(start, end === -1 ? undefined : end);
}

test("oracle: Launchpad /version reports the complete source commit SHA", () => {
  const releaseStep = launchpadReleaseStep();

  assert.match(
    releaseStep,
    /--var "VERSION:\$\{GITHUB_SHA\}"/,
  );
  assert.doesNotMatch(releaseStep, /VERSION:\$\{GITHUB_SHA:0:12\}/);
  assert.match(
    publicWorker,
    /if \(url\.pathname === "\/version"\)[\s\S]{0,200}Response\.json\(\s*\{\s*version:\s*env\.VERSION/,
  );
});

test("oracle: automatic Launchpad versions expose the full source SHA to the drift census", () => {
  const releaseStep = launchpadReleaseStep();

  assert.match(
    releaseStep,
    /tag="git-\$\(printf '%s' "\$GITHUB_SHA" \| cut -c1-12\)"/,
  );
  assert.match(
    releaseStep,
    /deploy -c wrangler\.launchpad\.jsonc \\\n\s+--tag "\$tag" \\\n\s+--message "GitHub Actions release \$\{GITHUB_SHA\}"/,
  );
});

test("oracle: only a successful public publish triggers the census, in the very next step", () => {
  const steps = publisher.split("\n      - name: ");
  const publish = steps.findIndex((step) => step.includes("deploy -c wrangler.launchpad.jsonc"));
  assert.ok(publish > 0, "the serialized job publishes Launchpad");
  assert.match(steps[publish], /^        id: launchpad$/m);
  assert.match(steps[publish], /^        if: steps\.order\.outputs\.publish == 'true'$/m);
  const verify = steps[publish + 1];
  assert.match(verify, /^        if: steps\.launchpad\.outcome == 'success'$/m);
  assert.match(verify, /^        working-directory: pkgs\/id-explorer$/m);
  assert.match(verify, /node release-census\.mjs/);
  assert.equal(workflow.match(/node release-census\.mjs/g)?.length, 1, "no later Explorer recheck");
});

test("oracle: the publish check tolerates propagation but preserves persistent drift and CLI failures", () => {
  // Exercise the actual workflow shell with scripted return codes, no network or delays.
  const step = workflow.split("\n      - name: ").find((part) => part.includes("node release-census.mjs"));
  const script = step.split("\n        run: |\n")[1].split(/\n  [^ ]/)[0];
  const harness = [
    'codes=("$@")',
    'sleep() { echo "wait $1"; }',
    'node() {',
    '  echo "$*"',
    '  local status="${codes[0]}"',
    '  codes=("${codes[@]:1}")',
    '  return "$status"',
    '}',
    script,
  ].join("\n");
  const sha = "a".repeat(40);
  const command = [
    "release-census.mjs", "--candidate-sha", sha, "--roster", "src/packaged.json",
    "--bundled-catalog", "built/try/player/catalog.json",
    "--version-url", "https://id-launchpad.developing-today.workers.dev/version",
    "--catalog-url", "https://id-launchpad.developing-today.workers.dev/try/player/catalog.json",
    "--fail-on-drift",
  ].join(" ");
  const delays = [2, 5, 10, 20, 30, 30, 30];
  const trace = [command, ...delays.flatMap(delay => ["wait " + delay, command])];
  for (const codes of [
    [0], [3, 0], [1, 3, 0], [3, 3, 3, 0], [3, 1, 3, 3, 3, 3, 3, 0],
    Array(8).fill(3), Array(8).fill(1), [2], [3, 127], [3, 3, 3, 2],
  ]) {
    const result = spawnSync("bash", ["-c", harness, "--", ...codes.map(String)], {
      encoding: "utf8", timeout: 3000, env: { PATH: process.env.PATH, GITHUB_SHA: sha },
    });
    assert.equal(result.status, codes.at(-1), `exit sequence ${codes}: ${result.stderr}`);
    assert.deepEqual(result.stdout.trim().split("\n"), trace.slice(0, codes.length * 2 - 1));
  }
});

test("oracle: a release census matches stable app IDs and exposes a stale revision", () => {
  const report = compareReleaseCensus({
    candidateSha: "a".repeat(40),
    deployedSha: "b".repeat(40),
    roster: [
      { id: "unit-price", platforms: ["Web", "roc-stdio"] },
      { id: "web-preview", platforms: ["Web"], preview: true },
      { id: "native-only", platforms: ["roc-stdio"] },
      { id: "service-endpoint", platforms: ["Web"], service: true },
    ],
    bundled: [
      { id: "unit-price" },
      { id: "web-preview" },
    ],
    deployed: [
      { id: "unit-price" },
      { id: "unexpected-app" },
    ],
  });

  assert.deepEqual(report, {
    candidateSha: "a".repeat(40),
    deployedSha: "b".repeat(40),
    staleRelease: true,
    sourceTotalCount: 4,
    sourceWebCount: 2,
    bundledWebCount: 2,
    deployedWebCount: 2,
    serviceIds: ["service-endpoint"],
    nativeOnlyIds: ["native-only"],
    previewIds: ["web-preview"],
    previewDisclosure: "preview ids are explicitly flagged in the source roster",
    duplicateIds: { source: [], bundled: [], deployed: [] },
    sourceMissingFromBundle: [],
    bundleExtra: [],
    deployedMissingFromBundle: ["web-preview"],
    deployedExtra: ["unexpected-app"],
    idSetsClean: true,
    aliasCollisions: { source: [], bundled: [], deployed: [] },
    aliasMappingsClean: true,
  });
});

test("operator census arguments reject unaccounted, duplicate, and empty values", () => {
  assert.throws(() => parseArgs(["--candidate-sha", "a".repeat(40), "--typo"]), /unrecognised argument/);
  assert.throws(() => parseArgs(["--candidate-sha", "a".repeat(40), "--candidate-sha", "b".repeat(40)]), /more than once/);
  assert.throws(() => parseArgs(["--candidate-sha"]), /requires a value/);
  assert.throws(() => parseArgs([]), /--candidate-sha/);
  assert.throws(() => parseArgs(["--candidate-sha=" + "a".repeat(40)]), /unrecognised argument/);
  assert.throws(() => parseArgs(["--help", "--candidate-sha", "a".repeat(40)]), /unrecognised argument/);
  const valid = [
    "--candidate-sha", "a".repeat(40),
    "--roster", "roster.json",
    "--bundled-catalog", "catalog.json",
    "--version-url", "https://launchpad.example/version",
    "--catalog-url", "https://launchpad.example/catalog.json",
  ];
  assert.equal(parseArgs(valid).failOnDrift, false);
  assert.equal(parseArgs([...valid, "--fail-on-drift"]).failOnDrift, true);
  assert.throws(() => parseArgs([...valid, "--fail-on-drift", "--fail-on-drift"]), /more than once/);
});

test("census reads candidate files and joins them to bounded read-only endpoint results", async () => {
  const dir = mkdtempSync(`${tmpdir()}/launchpad-census-`);
  try {
    const candidateSha = "c".repeat(40);
    writeFileSync(`${dir}/roster.json`, JSON.stringify([
      { id: "unit-price", service: false, platforms: ["Web"] },
      { id: "catalog-api", service: true, platforms: ["Web"] },
    ]));
    writeFileSync(`${dir}/bundle.json`, JSON.stringify([{ id: "unit-price" }]));
    const calls = [];
    const report = await runCensus({
      candidateSha,
      rosterPath: "roster.json",
      bundledCatalogPath: "bundle.json",
      versionUrl: "https://launchpad.example/version",
      catalogUrl: "https://launchpad.example/catalog.json",
    }, {
      cwd: dir,
      fetchJsonImpl: async (url) => {
        calls.push(url);
        return url.endsWith("/version")
          ? { value: { version: candidateSha }, access: "default" }
          : { value: [{ id: "unit-price" }], access: "browser-user-agent-fallback" };
      },
    });

    assert.deepEqual(calls, [
      "https://launchpad.example/version",
      "https://launchpad.example/catalog.json",
    ]);
    assert.equal(report.staleRelease, false);
    assert.equal(report.sourceTotalCount, 2);
    assert.equal(report.serviceIds[0], "catalog-api");
    assert.equal(report.deployedWebCount, 1);
    assert.equal(report.retrieval.catalog, "browser-user-agent-fallback");
    // A parsed-only adapter cannot attest which bytes it read.
    assert.equal(report.deployedCatalogSha256, null);
    assert.equal(report.catalogBytesMatch, false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("oracle: the release command checks exact catalog bytes even when revision and app IDs agree", t => {
  const dir = mkdtempSync(tmpdir() + "/launchpad-bytes-");
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const sha = "a".repeat(40);
  const slot = { id: "core-graph", title: "Graph 🖼", sourceCommit: sha, wasmSha256: "b".repeat(64) };
  const bundle = JSON.stringify([slot]);
  const digest = text => createHash("sha256").update(text).digest("hex");
  writeFileSync(dir + "/roster.json", JSON.stringify([{ id: slot.id, platforms: ["Web"] }]));
  writeFileSync(dir + "/bundle.json", bundle);
  // Exercise the actual fetch reader, fallback and exit status, never a live Worker.
  writeFileSync(dir + "/fetch.mjs", `
    globalThis.fetch = async (url, options) => {
      if (options.method !== "GET" || options.cache !== "no-store") throw Error("expected a fresh read");
      if (url === "https://launchpad.example/version") return Response.json({ version: process.env.REVISION });
      if (url !== "https://launchpad.example/catalog.json") throw Error("unexpected URL");
      if (!options.headers["user-agent"]) return new Response(null, { status: 429 });
      return new Response(process.env.CATALOG);
    };
  `);
  for (const [catalog, enforce, exit] of [
    [bundle, true, 0],
    [JSON.stringify([{ ...slot, wasmSha256: "c".repeat(64) }]), true, 3],
    [JSON.stringify([{ ...slot, sourceCommit: "d".repeat(40) }]), true, 3],
    [bundle + "\n", true, 3],
    [bundle + "\n", false, 0],
  ]) {
    const result = spawnSync(process.execPath, [
      "--import", dir + "/fetch.mjs", "release-census.mjs", "--candidate-sha", sha,
      "--roster", dir + "/roster.json", "--bundled-catalog", dir + "/bundle.json",
      "--version-url", "https://launchpad.example/version", "--catalog-url", "https://launchpad.example/catalog.json",
      ...(enforce ? ["--fail-on-drift"] : []),
    ], { cwd: new URL("..", import.meta.url), encoding: "utf8", env: { REVISION: sha, CATALOG: catalog } });
    assert.equal(result.status, exit, result.stderr);
    const report = JSON.parse(result.stdout);
    assert.equal(report.bundledCatalogSha256, digest(bundle));
    assert.equal(report.deployedCatalogSha256, digest(catalog));
    assert.equal(report.catalogBytesMatch, bundle === catalog);
    assert.equal(report.retrieval.catalog, "browser-user-agent-fallback");
  }
});

test("oracle: compiler pins and shared web inputs trigger the release before any shard runs", () => {
  const paths = workflow.split("\n    paths:\n")[1].split("\npermissions:")[0];
  const patterns = [...paths.matchAll(/^      - "([^"]+)"/gm)].map(m => m[1]);
  // The last matching pattern wins for each path. A single included file
  // in a mixed push must still enqueue the full release.
  const included = source => patterns.reduce((selected, pattern) => {
    const exclude = pattern.startsWith("!");
    const glob = exclude ? pattern.slice(1) : pattern;
    return matchesGlob(source, glob) ? !exclude : selected;
  }, false);
  for (const source of [
    "pkgs/id/packages/id-chomper-maze/package.roc",
    "pkgs/id/packages/id-replay-overlay/package.roc",
    "pkgs/id/packages/id-roguelike/package.roc",
    "pkgs/id/examples/bloom-commons/build.sh",
    "pkgs/id/examples/roc-toolchain.sh",
    "pkgs/id/examples/wasm-size-budget.sh",
    "pkgs/id/examples/wasm-size-budgets.txt",
    "pkgs/id/scripts/build-midway.sh",
    "pkgs/id/scripts/roc_kit_build.py",
    "pkgs/id/nix/roc-version",
    "pkgs/id/nix/roc.nix",
    "pkgs/id/flake.lock",
    "pkgs/id/android/launchpad/release-plan.sh",
    "pkgs/id/android/launchpad/test_verify_offline.py",
    "pkgs/id/packages/id-color/Contrast.roc",
    "pkgs/id/apps/asteroids/game/Game.roc",
    "pkgs/id/apps/asteroids/app.toml",
    "pkgs/id/apps/asteroids/web/build.sh",
    "pkgs/id/examples/roc-web-wasm/test/playthroughs.mjs",
    "pkgs/id/scripts/test_roc_kit_web.mjs",
    "pkgs/id-explorer/test/catalog-runtime.mjs",
    "pkgs/id-explorer/test/browser_shards_test.py",
    "pkgs/id-explorer/test/unit-price-browser.mjs",
    "pkgs/id-explorer/services/notes/README.md",
    "pkgs/id-explorer/community/guide.md",
    "pkgs/id-explorer/player/player.mjs",
    "pkgs/id-explorer/super/wardrobe.mjs",
    "pkgs/id-explorer/src/public.ts",
    ".github/workflows/id-explorer-deploy.yml",
  ]) assert.ok(included(source), source);

  const nonShipping = [
    "pkgs/id/apps/light-trails/README.md",
    "pkgs/id/packages/id-color/README.md",
    "pkgs/id-explorer/README.md",
    "pkgs/id-explorer/docs/score-adapters.md",
    "pkgs/id-explorer/player/club/peers.md",
    "pkgs/id-explorer/super/rally.md",
    "pkgs/id-explorer/test/super-e2e/README.md",
    "pkgs/id-explorer/player/run-trail.test.mjs",
    "pkgs/id-explorer/super/rally.test.mjs",
    "pkgs/id-explorer/test/progress.test.mjs",
    "pkgs/id-explorer/test/super-e2e/tier1/m4_arcade_backroom.test.mjs",
  ];
  for (const path of nonShipping) assert.equal(included(path), false, path);
  assert.ok([...nonShipping, "pkgs/id-explorer/super/rally.mjs"].some(included));

  const candidate = workflow.split("\n  candidate:\n")[1].split("\n  image:\n")[0];
  assert.match(candidate, /python3 test\/browser_shards_test\.py/);
  for (const job of ["image","browser-modules"])
    assert.ok(workflow.includes("\n  "+job+":\n    needs: candidate\n"),job);
  assert.match(workflow, /ID_BROWSER_SHARDS=1 bash build-starter\.sh/);
});

test("oracle: deploy provenance pack builds before Launchpad publish and live D1 check runs after census", () => {
  const steps = publisher.split("\n      - name: ");
  const assets = steps.findIndex((step) => step.startsWith("Require the tested Launchpad assets\n"));
  const buildProv = steps.findIndex((step) => step.includes("scripts/build-deploy-provenance.mjs"));
  const publish = steps.findIndex((step) => step.includes("deploy -c wrangler.launchpad.jsonc"));
  const census = steps.findIndex((step) => step.includes("node release-census.mjs"));
  const recordProv = steps.findIndex((step) => step.startsWith("Record Launchpad deploy commit provenance\n"));

  assert.ok(assets > 0, "assets check step exists");
  assert.ok(buildProv > assets && buildProv < publish, "build-deploy-provenance.mjs runs after built/ assets and before id: launchpad");
  assert.equal(census, publish + 1, "release-census.mjs remains immediately at steps[publish + 1]");
  assert.equal(workflow.match(/node release-census\.mjs/g)?.length, 1, "node release-census.mjs appears exactly once");
  assert.ok(recordProv > census, "post-deploy provenance verification runs after release-census.mjs");

  const buildStep = steps[buildProv];
  assert.match(buildStep, /^        if: steps\.order\.outputs\.publish == 'true'$/m);
  assert.match(buildStep, /^        working-directory: pkgs\/id-explorer$/m);
  assert.match(buildStep, /--commit "\$GITHUB_SHA"/);
  assert.match(buildStep, /--out-pack built\/try\/provenance\/deploy\.pack/);
  assert.match(buildStep, /--out-json built\/try\/provenance\/deploy\.json/);
  assert.match(buildStep, /--dt-repo-url /);
  assert.match(buildStep, /--deployed-at /);

  const recordStep = steps[recordProv];
  assert.match(recordStep, /^        if: steps\.launchpad\.outcome == 'success'$/m);
  assert.match(recordStep, /^        working-directory: pkgs\/id-explorer$/m);
  assert.match(recordStep, /https:\/\/id-launchpad\.developing-today\.workers\.dev\/try\/provenance\/deploy/);
  assert.match(recordStep, /data\.persisted !== true/);
  assert.match(recordStep, /data\.commitSha !== sha/);
  assert.match(recordStep, /python3 catalog\.py --provenance-json --dt-repo-url "\$DT_REPO_URL"/);
});

test("oracle: post-deploy provenance step retries edge propagation, writes live D1 receipt, and fails closed", (t) => {
  const dir = mkdtempSync(tmpdir() + "/launchpad-provenance-");
  t.after(() => rmSync(dir, { recursive: true, force: true }));

  const sha = "a".repeat(40);
  const dtRepoUrl = "https://git.security.cab/developing-today/code.git";
  const validPayload = {
    ok: true,
    persisted: true,
    commitSha: sha,
    ids: {
      repoId: "content/raw-blake3-256." + "1".repeat(64),
      githubRepoId: "content/raw-blake3-256." + "2".repeat(64),
      dtRepoId: "content/raw-blake3-256." + "3".repeat(64),
      commitId: "content/raw-blake3-256." + "4".repeat(64),
      deployId: "content/raw-blake3-256." + "5".repeat(64),
      spdxIds: {
        "Apache-2.0": "content/raw-blake3-256." + "6".repeat(64),
        MIT: "content/raw-blake3-256." + "7".repeat(64),
      },
      licenseFileIds: [
        {
          filename: "LICENSE-APACHE-2.0",
          id: "content/raw-blake3-256." + "8".repeat(64),
          hash: "content/raw-blake3-256." + "9".repeat(64),
          spdxIds: ["Apache-2.0"],
        },
        {
          filename: "LICENSE-MIT",
          id: "content/raw-blake3-256." + "a".repeat(64),
          hash: "content/raw-blake3-256." + "b".repeat(64),
          spdxIds: ["MIT"],
        },
      ],
    },
  };

  const stepScript = stepShell("Record Launchpad deploy commit provenance");
  const runCase = (responses) => {
    const summaryFile = dir + "/summary.md";
    const catalogMarker = dir + "/catalog.txt";
    writeFileSync(summaryFile, "");
    rmSync(catalogMarker, { force: true });
    const stub = `
      const __responses = JSON.parse(process.env.STUB_RESPONSES);
      let __idx = 0;
      globalThis.setTimeout = (fn) => { fn(); return 0; };
      globalThis.fetch = async (url, init) => {
        if (url !== "https://id-launchpad.developing-today.workers.dev/try/provenance/deploy") {
          throw new Error("unexpected url: " + url);
        }
        if (init?.method !== "GET" || init?.cache !== "no-store") {
          throw new Error("expected fresh GET fetch");
        }
        const next = __responses[Math.min(__idx, __responses.length - 1)];
        __idx += 1;
        return new Response(typeof next.body === "string" ? next.body : JSON.stringify(next.body), {
          status: next.status,
          headers: { "content-type": "application/json" },
        });
      };
    `;
    const shell = [
      'node() {',
      '  [[ "$1" == --input-type=module && "$2" == -e ]] || return 80',
      '  command node "$1" "$2" "$STUB_ENV $3"',
      '}',
      'python3() {',
      '  echo "$*" > "$CATALOG_MARKER"',
      '  echo "{}"',
      '}',
      stepScript,
    ].join("\n");
    const result = spawnSync("bash", ["-c", shell], {
      cwd: dir,
      encoding: "utf8",
      env: {
        PATH: process.env.PATH,
        GITHUB_SHA: sha,
        DT_REPO_URL: dtRepoUrl,
        GITHUB_STEP_SUMMARY: summaryFile,
        CATALOG_MARKER: catalogMarker,
        STUB_ENV: stub,
        STUB_RESPONSES: JSON.stringify(responses),
      },
    });
    return {
      status: result.status,
      stdout: result.stdout,
      stderr: result.stderr,
      summary: readFileSync(summaryFile, "utf8"),
      catalogArgs: (() => {
        try { return readFileSync(catalogMarker, "utf8").trim(); } catch { return ""; }
      })(),
    };
  };

  // Retries transient 503 and stale commitSha, then succeeds on attempt 3.
  const okRes = runCase([
    { status: 503, body: { ok: false, error: "propagating" } },
    { status: 200, body: { ...validPayload, commitSha: "b".repeat(40) } },
    { status: 200, body: validPayload },
  ]);
  assert.equal(okRes.status, 0, okRes.stderr);
  const receipt = JSON.parse(okRes.stdout);
  assert.equal(receipt.ok, true);
  assert.equal(receipt.persisted, true);
  assert.equal(receipt.commitSha, sha);
  assert.equal(receipt.ids.deployId, validPayload.ids.deployId);
  assert.equal(receipt.ids.commitId, validPayload.ids.commitId);
  assert.equal(receipt.ids.repoId, validPayload.ids.repoId);
  assert.equal(receipt.ids.githubRepoId, validPayload.ids.githubRepoId);
  assert.equal(receipt.ids.dtRepoId, validPayload.ids.dtRepoId);
  assert.match(okRes.summary, /Launchpad Deploy Provenance \(Live D1 Verified\)/);
  assert.ok(okRes.summary.includes(sha));
  assert.ok(okRes.summary.includes(validPayload.ids.deployId));
  assert.ok(okRes.summary.includes(validPayload.ids.commitId));
  assert.ok(okRes.summary.includes(validPayload.ids.repoId));
  assert.ok(okRes.summary.includes(validPayload.ids.githubRepoId));
  assert.ok(okRes.summary.includes(validPayload.ids.dtRepoId));
  assert.ok(okRes.summary.includes("Apache-2.0"));
  assert.ok(okRes.summary.includes("LICENSE-MIT"));
  assert.equal(okRes.catalogArgs, `catalog.py --provenance-json --dt-repo-url ${dtRepoUrl}`);

  // Fail-closed cases: non-200, persisted !== true, ok !== true, commit mismatch, missing IDs, <2 spdx/license files.
  const failCases = [
    [{ status: 404, body: { ok: false, persisted: false } }],
    [{ status: 200, body: { ...validPayload, persisted: false } }],
    [{ status: 200, body: { ...validPayload, ok: false } }],
    [{ status: 200, body: { ...validPayload, commitSha: "f".repeat(40) } }],
    [{ status: 200, body: { ...validPayload, ids: { ...validPayload.ids, deployId: "" } } }],
    [{ status: 200, body: { ...validPayload, ids: { ...validPayload.ids, spdxIds: { MIT: "only-one" } } } }],
    [{ status: 200, body: { ...validPayload, ids: { ...validPayload.ids, licenseFileIds: [validPayload.ids.licenseFileIds[0]] } } }],
  ];
  for (const responses of failCases) {
    const res = runCase(responses);
    assert.equal(res.status, 1, `expected fail-closed exit 1 for ${JSON.stringify(responses)}`);
    assert.equal(res.summary, "", "failed check must not write verified receipt to summary");
    assert.equal(res.catalogArgs, "", "failed check must abort before downstream steps");
  }
});


test("oracle: the same browser suite gates staged bytes then the exact deployed SHA inside the publisher lock", () => {
  const apps = workflow.split("\n  apps:\n")[1].split("\n  publish:\n")[0];
  const staged = apps.indexOf("\n            node test/live-launchpad-staged.mjs\n");
  assert.ok(staged > apps.indexOf("bash test/staged-release.sh") && staged < apps.indexOf("name: id-browser-apps"));
  const steps = publisher.split("\n      - name: ");
  const live = steps.findIndex(s => s.includes("id: live\n"));
  assert.ok(live > steps.findIndex(s => s.includes("node release-census.mjs")));
  assert.match(steps[live], /^        if: steps\.launchpad\.outcome == 'success'$/m);
  assert.match(steps[live], /env -i PATH=.*HOME=.*CHROME_BIN=/);
  assert.match(steps[live], /node platforms\/e2e\/live\/live_deployment_e2e\.mjs/);
  assert.ok(steps[live].includes('--expected-sha "$GITHUB_SHA" --json "$RUNNER_TEMP/launchpad-live.json"'));
  assert.doesNotMatch(steps[live], /continue-on-error|\|\| true/);
  assert.match(steps[live + 1], /!cancelled\(\).*steps\.launchpad\.outcome == 'success'/);
  assert.match(steps[live + 1], /actions\/upload-artifact@[a-f0-9]{40}/);
  assert.match(steps[live + 1], /if-no-files-found: error/);
  assert.ok(publisher.includes("steps.launchpad.outcome == 'success' && steps.live.outcome == 'success'"));
});
