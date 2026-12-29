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
    "super/payment-fuzz.test.mjs", "../id/peer-explorer/view.test.ts"];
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

test("oracle: in either completion order only descendants replace a live automatic release", () => {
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
  function decide(live, candidate, relation, event = "push") {
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", shell], {
      cwd: new URL("..", import.meta.url),
      encoding: "utf8",
      env: {
        PATH: process.env.PATH, GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: dir + "/summary",
        GITHUB_EVENT_NAME: event, GITHUB_REPOSITORY: "owner/repo", GITHUB_SHA: candidate,
        LIVE: live, RELATION: relation,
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
    assert.equal(decide("offline", a, "unavailable", "workflow_dispatch"), "publish=true");
  } finally {
    rmSync(dir, {recursive:true, force:true});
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
